//! Bounded reuse of complete immutable snapshots, and [`IncrementalParser`], which reparses
//! an edited document while rebasing the subtrees the edit cannot have changed.
//! Caller revisions cover grammar/options, profile and all externally observed parser state.
//! Values must have independent `Clone` semantics (or share only immutable data).
use crate::source::{validate_edits, Edit, Snapshot};
use crate::{Diagnostics, FailureMemoKey, MatchCursorPolicy, Memoization, Node, ParseContext};
use crate::{Expr, ParseDiagnostic, ParseOptions, SharedGrammar, Span, Tree, Visit};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revisions {
    pub grammar: String,
    pub profile: String,
    pub state: String,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub entries: usize,
    pub source_utf16_units: usize,
    pub hits: u64,
    pub misses: u64,
}
struct Entry<T> {
    snapshot: Snapshot,
    revisions: Revisions,
    value: T,
    units: usize,
}
pub struct SnapshotParseCache<T> {
    entries: VecDeque<Entry<T>>,
    max_entries: usize,
    max_source_utf16_units: usize,
    stats: Stats,
}
impl<T: Clone> SnapshotParseCache<T> {
    pub fn new(max_entries: usize, max_source_utf16_units: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries,
            max_source_utf16_units,
            stats: Stats::default(),
        }
    }
    pub fn get(&mut self, snapshot: &Snapshot, revisions: &Revisions) -> Option<T> {
        let Some(index) = self
            .entries
            .iter()
            .position(|e| e.snapshot == *snapshot && e.revisions == *revisions)
        else {
            self.stats.misses = self.stats.misses.saturating_add(1);
            return None;
        };
        let result = self.entries[index].value.clone();
        let entry = self.entries.remove(index).unwrap();
        self.entries.push_back(entry);
        self.stats.hits = self.stats.hits.saturating_add(1);
        Some(result)
    }
    pub fn put(&mut self, snapshot: &Snapshot, revisions: &Revisions, value: &T) {
        let units = snapshot.text.encode_utf16().count();
        if self.max_entries == 0 || units > self.max_source_utf16_units {
            return;
        }
        // Clone all caller data before eviction; a failed computation never reaches this path.
        let entry = Entry {
            snapshot: snapshot.clone(),
            revisions: revisions.clone(),
            value: value.clone(),
            units,
        };
        if let Some(index) = self
            .entries
            .iter()
            .position(|e| e.snapshot == *snapshot && e.revisions == *revisions)
        {
            self.stats.source_utf16_units -= self.entries.remove(index).unwrap().units;
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || self.stats.source_utf16_units > self.max_source_utf16_units - units)
        {
            self.stats.source_utf16_units -= self.entries.pop_front().unwrap().units;
        }
        self.entries.push_back(entry);
        self.stats.source_utf16_units += units;
    }
    pub fn get_or_try_compute<E>(
        &mut self,
        snapshot: &Snapshot,
        revisions: &Revisions,
        compute: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        if let Some(value) = self.get(snapshot, revisions) {
            return Ok(value);
        }
        let value = compute()?;
        self.put(snapshot, revisions, &value);
        Ok(value)
    }
    pub fn invalidate(&mut self, uri: &str) {
        self.entries.retain(|entry| {
            if entry.snapshot.uri != uri {
                return true;
            }
            self.stats.source_utf16_units -= entry.units;
            false
        });
    }
    pub fn invalidate_all(&mut self) {
        self.entries.clear();
        self.stats.source_utf16_units = 0;
    }
    pub fn clear(&mut self) {
        self.invalidate_all();
        self.stats = Stats::default();
    }
    pub fn stats(&self) -> Stats {
        Stats {
            entries: self.entries.len(),
            ..self.stats
        }
    }
}

/// Caller-managed chunk memo, matching Java's legacy IncrementalParseCache.
/// Reuse is valid only for independently parsed chunks with unchanged grammar/state and
/// caller-corrected source coordinates. This does not splice/rebase CSTs across edits.
#[derive(Clone)]
pub struct CachedChunk<T> {
    pub text: String,
    pub token: Option<T>,
    pub start_line: usize,
}
pub struct IncrementalParseCache<T> {
    cache: SnapshotParseCache<CachedChunk<T>>,
}
impl<T: Clone> Default for IncrementalParseCache<T> {
    fn default() -> Self {
        Self::new(1024, 1_048_576)
    }
}
impl<T: Clone> IncrementalParseCache<T> {
    pub fn new(max_entries: usize, max_source_utf16_units: usize) -> Self {
        Self {
            cache: SnapshotParseCache::new(max_entries, max_source_utf16_units),
        }
    }
    fn key(text: &str) -> Snapshot {
        Snapshot {
            uri: "chunk".into(),
            version: 0,
            text: text.into(),
        }
    }
    fn revisions() -> Revisions {
        Revisions {
            grammar: String::new(),
            profile: String::new(),
            state: String::new(),
        }
    }
    pub fn get_cached(&mut self, text: &str) -> Option<T> {
        self.cache
            .get(&Self::key(text), &Self::revisions())
            .and_then(|chunk| chunk.token)
    }
    pub fn put(&mut self, text: &str, token: Option<T>, start_line: usize) {
        self.cache.put(
            &Self::key(text),
            &Self::revisions(),
            &CachedChunk {
                text: text.into(),
                token,
                start_line,
            },
        );
    }
    pub fn is_cached(&self, text: &str) -> bool {
        self.cache
            .entries
            .iter()
            .any(|entry| entry.snapshot.text == text)
    }
    pub fn stats(&self) -> Stats {
        self.cache.stats()
    }
    pub fn clear(&mut self) {
        self.cache.clear();
    }
    pub fn size(&self) -> usize {
        self.cache.stats().entries
    }
    pub fn split_into_chunks(source: &str, delimiters: &[&str]) -> Vec<String> {
        if source.is_empty() {
            return vec![];
        }
        let mut chunks = vec![];
        let mut current = String::new();
        let mut quote = None;
        let mut chars = source.chars();
        while let Some(ch) = chars.next() {
            current.push(ch);
            if let Some(end) = quote {
                if ch == '\\' {
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                } else if ch == end {
                    quote = None;
                }
            } else if ch == '\'' || ch == '"' {
                quote = Some(ch);
            } else if ch.len_utf16() == 1
                && delimiters
                    .iter()
                    .any(|d| d.chars().count() == 1 && d.starts_with(ch))
            {
                chunks.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            chunks.push(current);
        }
        chunks
    }
}

/// Whole-snapshot memoization is conservative for custom callbacks, even when they
/// permit diagnostic retries. Revision-aware hosts may explicitly opt in separately.
pub fn grammar_is_snapshot_cacheable(rules: &[crate::Rule]) -> bool {
    use crate::Expr;
    let mut pending: Vec<&Expr> = rules.iter().map(|rule| &rule.expression).collect();
    while let Some(expression) = pending.pop() {
        match expression {
            Expr::Sequence(children)
            | Expr::NonOrdered(children)
            | Expr::Choice(children)
            | Expr::LongestChoice(children)
            | Expr::UniqueLongestChoice(children) => pending.extend(children),
            Expr::PredictiveChoice { alternatives, .. } => pending.extend(alternatives),
            Expr::Capture(_, child)
            | Expr::MetadataCapture(_, child)
            | Expr::TextValue(child)
            | Expr::ValueBoundary(child)
            | Expr::Optional(child)
            | Expr::JavaOptional(child)
            | Expr::Repeat { child, .. }
            | Expr::JavaRepeat { child, .. }
            | Expr::Lookahead { child, .. }
            | Expr::JavaNot(child)
            | Expr::RuleEffects { child, .. }
            | Expr::CaptureEquality { child, .. }
            | Expr::NamePredicate { child, .. }
            | Expr::SemanticPredicate { child, .. }
            | Expr::NameResolutionScope { child, .. }
            | Expr::SemanticPredicateScope { child, .. }
            | Expr::Recovery { child, .. }
            | Expr::TriviaScope { child, .. }
            | Expr::LexicalTriviaScope { child, .. }
            | Expr::LexicalContextScope { child, .. } => pending.push(child),
            Expr::Lexical(_, _)
            | Expr::Literal(_)
            | Expr::JavaLiteral(_)
            | Expr::CaseInsensitive(_)
            | Expr::Number
            | Expr::Identifier
            | Expr::Grapheme
            | Expr::CodeStart
            | Expr::CodeEnd
            | Expr::LongCodeBlock
            | Expr::Quoted(_)
            | Expr::Rule(_)
            | Expr::Any
            | Expr::Eof
            | Expr::Empty
            | Expr::CharRange(_, _)
            | Expr::Except(_)
            | Expr::Until(_)
            | Expr::JavaLookahead { .. }
            | Expr::JavaEmpty
            | Expr::JavaEmptyWord
            | Expr::JavaEmptyLiteral
            | Expr::JavaUntil(_)
            | Expr::Error(_)
            | Expr::Backreference(_) => {}
            // Custom callbacks and newly added expression kinds require an explicit
            // cache-safety review; adding a variant must never enable stale reuse.
            _ => return false,
        }
    }
    true
}

/// Code points a rule may examine past the furthest cursor it reached: the next character of
/// a terminal that failed there. A longer literal widens it for the whole grammar.
pub const EXAMINED_MARGIN: usize = 8;
const MAX_RETAINED_SUBTREES: usize = 65_536;

/// How [`IncrementalParser`] obtained a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// First parse of the document, or the first one after an invalidation.
    Initial,
    /// Subtrees outside the edits' dependency ranges were eligible for reuse.
    Incremental,
    /// The dependency range of some rule cannot be bounded, so every parse is a full one.
    UnknownDependency,
    /// The edited document does not parse; the diagnostic comes from a full parse.
    Failure,
}
impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Incremental => "incremental",
            Self::UnknownDependency => "unknown-dependency",
            Self::Failure => "failure",
        }
    }
}

/// The complete result for the current text: the CST, or the diagnostic of a full parse.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub result: Result<Tree, ParseDiagnostic>,
    pub mode: Mode,
    /// Outermost reused subtrees at their positions in the current text, in source order.
    pub reused: Vec<Span>,
    /// Maximal ranges of the current text that were parsed again.
    pub reparsed: Vec<Span>,
    /// Retained subtrees dropped because an edit touched the range they depend on.
    pub invalidated: usize,
}

/// Reparses one document across edits, rebasing and splicing subtrees of the named unit rules.
///
/// A unit's subtree is reused only when no edit touches the text its parse examined, which
/// includes lookahead and abandoned alternatives. [`Outcome::result`] therefore equals
/// a full parse of the current text. A grammar whose rules reach a custom parser, parser state
/// or a terminal with an unbounded scan is always parsed in full ([`Mode::UnknownDependency`]).
pub struct IncrementalParser {
    grammar: SharedGrammar,
    root: usize,
    whitespace: bool,
    supported: bool,
    document: Option<String>,
    reuse: Option<Box<Reuse>>,
}
impl IncrementalParser {
    /// `units` names the rules whose subtrees may be reused, usually the repeated ones.
    pub fn new(
        grammar: &SharedGrammar,
        root: usize,
        whitespace: bool,
        units: &[&str],
    ) -> Result<Self, String> {
        if root >= grammar.len() {
            return Err("invalid root rule".into());
        }
        let mut selected = vec![false; grammar.len()];
        for unit in units {
            let Some(id) = grammar.iter().position(|rule| rule.name == *unit) else {
                return Err(format!("unknown unit rule: {unit}"));
            };
            selected[id] = true;
        }
        let margin = dependency_margin(grammar, root);
        Ok(Self {
            grammar: Arc::clone(grammar),
            root,
            whitespace,
            supported: margin.is_some(),
            document: None,
            reuse: Some(Box::new(Reuse::new(
                selected,
                margin.unwrap_or(EXAMINED_MARGIN),
            ))),
        })
    }
    /// The text the next edits apply to, whether or not it parsed.
    pub fn document(&self) -> Option<&str> {
        self.document.as_deref()
    }
    /// Forgets every subtree, for example after a change of state the parse depends on.
    pub fn invalidate(&mut self) {
        self.reuse_mut().retained.clear();
    }
    /// Replaces the document; the edit is the part between the common prefix and suffix.
    pub fn parse(&mut self, text: &str) -> Outcome {
        let edit = self
            .document
            .as_deref()
            .and_then(|old| difference(old, text));
        let invalidated = edit.map_or(0, |edit| self.reuse_mut().edited(&edit));
        self.reparse(text.to_owned(), invalidated)
    }
    /// Applies non-overlapping edits, all in code points of the current document. Invalid
    /// edits leave the document and the retained subtrees unchanged.
    pub fn edit(&mut self, edits: &[Edit]) -> Result<Outcome, &'static str> {
        let document = self.document.as_deref().ok_or("no document")?;
        validate_edits(edits)?;
        let offsets: Vec<usize> = document
            .char_indices()
            .map(|(byte, _)| byte)
            .chain([document.len()])
            .collect();
        if edits.iter().any(|edit| edit.span.end >= offsets.len()) {
            return Err("outside snapshot");
        }
        let mut ordered: Vec<&Edit> = edits.iter().collect();
        ordered.sort_by_key(|edit| std::cmp::Reverse(edit.span.start));
        let mut text = document.to_owned();
        let mut invalidated = 0;
        for edit in ordered {
            text.replace_range(
                offsets[edit.span.start]..offsets[edit.span.end],
                &edit.replacement,
            );
            invalidated += self.reuse_mut().edited(&Change {
                start: edit.span.start,
                end: edit.span.end,
                length: edit.replacement.chars().count(),
            });
        }
        Ok(self.reparse(text, invalidated))
    }

    fn reuse_mut(&mut self) -> &mut Reuse {
        self.reuse.as_deref_mut().expect("restored after a parse")
    }

    fn reparse(&mut self, text: String, invalidated: usize) -> Outcome {
        let length = text.chars().count();
        let initial = self.reuse_mut().retained.is_empty() && invalidated == 0;
        let spliced = if self.supported {
            self.splice(&text)
        } else {
            None
        };
        let (result, mode, reused) = match spliced {
            Some((tree, reused)) if initial => (Ok(tree), Mode::Initial, reused),
            Some((tree, reused)) => (Ok(tree), Mode::Incremental, reused),
            None => {
                let result =
                    crate::parse_detailed_shared(&self.grammar, self.root, self.whitespace, &text);
                let mode = match (&result, self.supported) {
                    (_, false) => Mode::UnknownDependency,
                    (Err(_), true) => Mode::Failure,
                    // A resource limit that only the spliced pass met.
                    (Ok(_), true) => Mode::Initial,
                };
                (result, mode, vec![])
            }
        };
        self.document = Some(text);
        Outcome {
            result,
            mode,
            reparsed: complement(&reused, length),
            reused,
            invalidated,
        }
    }

    /// Parses with the retained subtrees. `None` leaves the diagnostic to a full parse.
    fn splice(&mut self, text: &str) -> Option<(Tree, Vec<Span>)> {
        // Failures need no names here, and memo hits would hide what a rule examined.
        let options = ParseOptions {
            memoization: Memoization::Off,
            diagnostics: Diagnostics::DetailedOnFailure,
            ..ParseOptions::default()
        };
        let mut context = ParseContext::with_options(text, options);
        // A FIRST test looks past trivia without moving the cursor.
        context.first_sets = None;
        context.rules = Arc::clone(&self.grammar);
        context.whitespace = self.whitespace;
        context.track_owned_source = crate::shared_grammar_needs_owned_source(&self.grammar);
        context.grammar_frontier = true;
        self.reuse_mut().begin();
        context.reuse = self.reuse.take();
        let root = context
            .rule(self.root, 0)
            .filter(|_| context.position == text.len() && context.resource_failure.is_none());
        self.reuse = context.reuse.take();
        let root = root?;
        let reused = self.reuse_mut().accepted(&context.nodes);
        let recoveries = context.selected_recoveries(root);
        let tokens = context.retained_tokens();
        let tree = Tree {
            source: text.to_owned(),
            nodes: context.nodes,
            root,
            byte_offsets: context.byte_offsets,
            scopes: context.scopes,
            recoveries,
            tokens,
        };
        Some((tree, reused))
    }
}

struct Change {
    start: usize,
    end: usize,
    length: usize,
}

/// The smallest single change between two texts, in code points.
fn difference(old: &str, new: &str) -> Option<Change> {
    if old == new {
        return None;
    }
    let old: Vec<char> = old.chars().collect();
    let new: Vec<char> = new.chars().collect();
    let limit = old.len().min(new.len());
    let start = (0..limit).take_while(|&at| old[at] == new[at]).count();
    let tail = (0..limit - start)
        .take_while(|&at| old[old.len() - 1 - at] == new[new.len() - 1 - at])
        .count();
    Some(Change {
        start,
        end: old.len() - tail,
        length: new.len() - tail - start,
    })
}

/// Sorted, merged ranges that no other range contains.
fn outermost(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
    let mut result: Vec<Span> = vec![];
    for span in spans {
        if result.last().is_none_or(|last| span.end > last.end) {
            result.push(span);
        }
    }
    result
}
fn complement(spans: &[Span], length: usize) -> Vec<Span> {
    let mut result = vec![];
    let mut start = 0;
    for span in spans.iter().copied().chain([Span {
        start: length,
        end: length,
    }]) {
        if start < span.start {
            result.push(Span {
                start,
                end: span.start,
            });
        }
        start = start.max(span.end);
    }
    result
}

/// How far past the cursor any terminal reachable from `root` may look, or `None` if some
/// expression can read farther, keep parser state, or spend a budget shared with its context.
fn dependency_margin(grammar: &[crate::Rule], root: usize) -> Option<usize> {
    if !crate::memo_success_safe_rules(grammar)[root] {
        return None;
    }
    let mut margin = EXAMINED_MARGIN;
    let mut seen = vec![false; grammar.len()];
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        // An undefined reference fails without reading.
        if id >= grammar.len() || std::mem::replace(&mut seen[id], true) {
            continue;
        }
        let mut references = vec![];
        let bounded = crate::all_expressions(&grammar[id].expression, &mut |expression| {
            match expression {
                Expr::Literal(text)
                | Expr::JavaLiteral(text)
                | Expr::CaseInsensitive(text)
                | Expr::JavaUntil(text)
                | Expr::JavaLookahead { pattern: text, .. } => {
                    margin = margin.max(text.chars().count());
                }
                // Scans to the end of the input without moving the cursor, or reads tables
                // built from the whole input.
                Expr::Until(_)
                | Expr::Grapheme
                | Expr::CodeStart
                | Expr::CodeEnd
                | Expr::LongCodeBlock
                | Expr::Lexical(_, _)
                | Expr::LexicalTriviaScope { .. }
                | Expr::LexicalContextScope { .. }
                // A layout marker reads the enclosing levels and the preceding line break.
                | Expr::Indentation(_)
                | Expr::IndentationScope(_) => return Visit::Leaf(false),
                // A predictor looks past trivia.
                Expr::PredictiveChoice { .. } => return Visit::Leaf(false),
                // The attempt limit counts the trials of every enclosing rule.
                Expr::LongestChoice(_) | Expr::UniqueLongestChoice(_) => return Visit::Leaf(false),
                // Classic token modes have a cursor of their own.
                Expr::MatchOnly(_)
                | Expr::InvertMatch(_)
                | Expr::StopInvert(_)
                | Expr::StopConsume(_) => return Visit::Leaf(false),
                _ => {}
            }
            crate::memo_safety_visit(expression, &mut references, true)
        });
        if !bounded {
            return None;
        }
        pending.extend(references);
    }
    Some(margin)
}

/// What must hold, besides the text, for a subtree to be the one a parse would build here.
#[derive(Clone, Copy)]
struct Retention {
    key: FailureMemoKey,
    /// Nesting at the start: from here or above, no resource limit stops the rule.
    depth: usize,
    expression_depth: usize,
}

#[derive(Clone)]
struct Retained {
    retention: Retention,
    policy: MatchCursorPolicy,
    start: usize,
    end: usize,
    /// Exclusive end of the furthest cursor, before the margin.
    reached: usize,
    /// Postorder; edges are relative to the first node, spans to `start`.
    nodes: Arc<[Node]>,
    captures: Arc<[(&'static str, Span)]>,
    /// Built or reused by the latest parse.
    live: bool,
    /// Built by the latest parse, so using it again there saves no work of an earlier one.
    fresh: bool,
}

/// The retained subtrees of one document, and the state of the parse that uses them.
pub(crate) struct Reuse {
    units: Vec<bool>,
    margin: usize,
    retained: HashMap<(usize, usize), Retained>,
    // The furthest cursor (bytes) of the innermost unit being parsed.
    reached: usize,
    /// Spliced subtrees by rule, including those of abandoned alternatives.
    hits: Vec<(usize, Span)>,
}
impl Reuse {
    fn new(units: Vec<bool>, margin: usize) -> Self {
        Self {
            units,
            margin,
            retained: HashMap::new(),
            reached: 0,
            hits: vec![],
        }
    }
    pub(crate) fn observe(&mut self, position: usize) {
        self.reached = self.reached.max(position);
    }
    fn begin(&mut self) {
        self.reached = 0;
        self.hits.clear();
        for entry in self.retained.values_mut() {
            entry.live = false;
            entry.fresh = false;
        }
    }
    /// Keeps what an accepted parse built or reused, with everything nested in a reused subtree,
    /// and returns the outermost reused ones.
    fn accepted(&mut self, nodes: &[Node]) -> Vec<Span> {
        let built: HashSet<_> = nodes
            .iter()
            .map(|node| (node.rule, node.span.start, node.span.end))
            .collect();
        let hits = std::mem::take(&mut self.hits).into_iter();
        let reused = outermost(
            hits.filter(|&(rule, span)| built.contains(&(rule, span.start, span.end)))
                .map(|(_, span)| span)
                .collect(),
        );
        self.retained.retain(|_, entry| {
            let at = reused.partition_point(|span| span.start <= entry.start);
            entry.live || at > 0 && entry.end <= reused[at - 1].end
        });
        reused
    }
    /// Drops the subtrees that depend on the changed range and moves the ones after it.
    fn edited(&mut self, change: &Change) -> usize {
        let before = self.retained.len();
        let margin = self.margin;
        let mut kept = HashMap::with_capacity(before);
        for ((rule, _), mut entry) in std::mem::take(&mut self.retained) {
            if entry.start >= change.end {
                let moved = |at: usize| at - change.end + change.start + change.length;
                entry.start = moved(entry.start);
                entry.end = moved(entry.end);
                entry.reached = moved(entry.reached);
            } else if entry.reached + margin > change.start {
                continue;
            }
            kept.insert((rule, entry.start), entry);
        }
        self.retained = kept;
        before - self.retained.len()
    }
}

impl ParseContext<'_> {
    fn retention(&self, id: usize, depth: usize) -> Option<Retention> {
        if self.token_mode.is_some()
            || self.lexing.is_some()
            || self.lexical_trivia.is_some()
            || self.lexical_context.is_some()
            || !self.names_state.frames.is_empty()
            || self.matched_position != self.position
        {
            return None;
        }
        let key = FailureMemoKey::new(id, 0, 0, self.whitespace, 0)
            .with_match_policy(self.match_cursor_policy)
            .with_owned_source(self.track_owned_source)
            .with_line_comments(self.line_comments)
            .with_grammar_frontier(self.grammar_frontier);
        Some(Retention {
            key,
            depth,
            expression_depth: self.expression_depth,
        })
    }

    /// Splices the retained subtree of a unit rule, or parses the rule and retains it.
    #[inline(never)]
    pub(crate) fn reusable_rule(&mut self, id: usize, depth: usize) -> Option<usize> {
        let unit = self.reuse.as_ref().is_some_and(|reuse| reuse.units[id]);
        let Some(retention) = unit.then(|| self.retention(id, depth)).flatten() else {
            return self.execute_rule(id, depth);
        };
        let start = self.code_point(self.position);
        if let Some(entry) = self.reuse.as_mut().and_then(|reuse| {
            let entry = reuse.retained.get_mut(&(id, start))?;
            let usable = entry.retention.key == retention.key
                && retention.depth <= entry.retention.depth
                && retention.expression_depth <= entry.retention.expression_depth;
            usable.then(|| {
                entry.live = true;
                entry.clone()
            })
        }) {
            return Some(self.splice(id, &entry));
        }
        let entered = self.position;
        let count = self.nodes.len();
        let mark = self.captures.checkpoint();
        let outer = self
            .reuse
            .as_mut()
            .map_or(0, |reuse| std::mem::replace(&mut reuse.reached, entered));
        let result = self.execute_rule(id, depth);
        let position = self.position.max(self.matched_position);
        let mut reached = entered;
        if let Some(reuse) = &mut self.reuse {
            reuse.observe(position);
            reached = reuse.reached;
            reuse.observe(outer);
        }
        if let Some(root) = result {
            self.retain(retention, entered, reached, count, root, mark);
        }
        self.captures.commit_checkpoint();
        result
    }

    fn retain(
        &mut self,
        retention: Retention,
        entered: usize,
        reached: usize,
        count: usize,
        root: usize,
        mark: usize,
    ) {
        // Only the plain arena is rebased: no Classic token, shared call or returned source.
        // Postorder puts the rule node last; a foreign edge would make the copy invalid.
        let plain = root + 1 == self.nodes.len()
            && self.matched_position == self.position
            && self.resource_failure.is_none()
            && self.rule_result_source.is_none()
            && self.tokens.values.range(count..).next().is_none()
            && self.tokens.ids.range(count..).next().is_none()
            && self.tokens.calls.range(count..).next().is_none()
            && self.nodes[count..].iter().all(|node| {
                node.children
                    .iter()
                    .chain(node.captures.iter().flat_map(|capture| &capture.nodes))
                    .all(|&child| child >= count)
            });
        if !plain {
            return;
        }
        let start = self.code_point(entered);
        let relative = |span: Span| Span {
            start: span.start - start,
            end: span.end - start,
        };
        let nodes = self.nodes[count..]
            .iter()
            .map(|node| map_node(node, |child| child - count, relative))
            .collect();
        let mut counts = HashMap::new();
        let mut captures = vec![];
        for &name in self.captures.journal[mark..].iter().rev() {
            let used = counts.entry(name).or_insert(0);
            *used += 1;
            let spans = &self.captures.values[name];
            captures.push((name, relative(spans[spans.len() - *used])));
        }
        captures.reverse();
        let end = self.code_point(self.position);
        let reached = self.code_point(reached);
        let policy = self.match_cursor_policy;
        let reuse = self
            .reuse
            .as_mut()
            .expect("retained during a reusing parse");
        let id = (retention.key.rule, start);
        // At the bound the first subtrees win; the rest are simply parsed again.
        if reuse.retained.len() >= MAX_RETAINED_SUBTREES && !reuse.retained.contains_key(&id) {
            return;
        }
        reuse.retained.insert(
            id,
            Retained {
                retention,
                policy,
                start,
                end,
                reached,
                nodes,
                captures: captures.into(),
                live: true,
                fresh: true,
            },
        );
    }

    fn splice(&mut self, id: usize, entry: &Retained) -> usize {
        let count = self.nodes.len();
        let absolute = |span: Span| Span {
            start: span.start + entry.start,
            end: span.end + entry.start,
        };
        let nodes = entry.nodes.iter();
        self.nodes
            .extend(nodes.map(|node| map_node(node, |child| child + count, absolute)));
        for &(name, span) in entry.captures.iter() {
            self.captures.push(name, absolute(span));
        }
        self.position = self.byte_offsets[entry.end];
        self.matched_position = self.position;
        self.match_cursor_policy = entry.policy;
        self.rule_result_source = None;
        let reached = self.byte_offsets[entry.reached];
        if let Some(reuse) = &mut self.reuse {
            // The enclosing unit depends on everything this one examined.
            reuse.observe(reached);
            if !entry.fresh {
                let span = Span {
                    start: entry.start,
                    end: entry.end,
                };
                reuse.hits.push((id, span));
            }
        }
        self.nodes.len() - 1
    }
}

fn map_node(node: &Node, edge: impl Fn(usize) -> usize, span: impl Fn(Span) -> Span) -> Node {
    Node {
        rule: node.rule,
        span: span(node.span),
        children: node.children.iter().map(|&child| edge(child)).collect(),
        captures: node
            .captures
            .iter()
            .map(|capture| crate::Capture {
                name: capture.name,
                span: span(capture.span),
                nodes: capture.nodes.iter().map(|&child| edge(child)).collect(),
            })
            .collect(),
    }
}
