//! Bounded opt-in trace of committed parser terminals. No synthetic CST nodes.
use crate::{
    token::{ParseMode, TokenKind, TokenSource},
    Expr, ParseContext, Span, Tree,
};

/// Hard ceilings apply even when a caller asks for a larger budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub leaves: usize,
    pub source_bytes: usize,
}
const HARD_LEAVES: usize = 65_536;
const HARD_SOURCE_BYTES: usize = 4 * 1024 * 1024;
impl Default for Limits {
    fn default() -> Self {
        Self {
            leaves: HARD_LEAVES,
            source_bytes: HARD_SOURCE_BYTES,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaf {
    pub label: &'static str,
    pub kind: TokenKind,
    pub source: TokenSource,
    /// Actual cursor positions after this recognition, in original source code points.
    pub consumed: usize,
    pub matched: usize,
}
impl Leaf {
    pub fn span(&self) -> Span {
        match &self.source {
            TokenSource::Input(span) | TokenSource::Projected { span, .. } => *span,
            TokenSource::Generated { anchor, .. } => Span {
                start: *anchor,
                end: *anchor,
            },
        }
    }
    /// The UTF-8 length this leaf was counted with against the byte budget.
    fn source_len(&self, byte_offsets: &[usize]) -> usize {
        match &self.source {
            TokenSource::Input(span) => byte_offsets[span.end] - byte_offsets[span.start],
            TokenSource::Generated { text, .. } => text.len(),
            TokenSource::Projected { text, .. } => text.len(),
        }
    }
    pub fn text<'a>(&'a self, source: &'a str) -> Option<&'a str> {
        match &self.source {
            TokenSource::Generated { text, .. } => Some(text),
            TokenSource::Projected { text, .. } => Some(text),
            TokenSource::Input(span) => {
                let start = source
                    .char_indices()
                    .nth(span.start)
                    .map(|x| x.0)
                    .or_else(|| (span.start == source.chars().count()).then_some(source.len()))?;
                let end = source
                    .char_indices()
                    .nth(span.end)
                    .map(|x| x.0)
                    .or_else(|| (span.end == source.chars().count()).then_some(source.len()))?;
                source.get(start..end)
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Limit,
    Unsupported(&'static str),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "token trace {self:?}")
    }
}
impl std::error::Error for Error {}
// Retained counts are bounded by the hard ceilings, so u32 counters leave room for
// the collector scope without enlarging every checkpoint or token store (#866).
const _: () = assert!(HARD_LEAVES <= u32::MAX as usize);
const _: () = assert!(HARD_SOURCE_BYTES <= u32::MAX as usize);
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Mark>() == 40);
    assert!(std::mem::size_of::<Trace>() == 96);
};
/// Which leaf kinds the active Classic collectors can still retain (#866).
///
/// A collector keeps only direct children of its own kind, and its node has that
/// kind. Wrappers between collectors pass nodes through unchanged, so a leaf of
/// another kind is removed when the collectors complete; it is not counted at all.
/// Rollback and collector completion return to the enclosing scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    retains: Retains,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Retains {
    Any,
    /// A callback of a non-Classic grammar (#1076). Its caller is a consumed collector that
    /// drops input-backed tokens of another kind from the CST, so from the trace too. A
    /// callback's own generated or projected tokens stay, as they do in that CST.
    Native,
    Only(TokenKind),
    /// Two nested collectors of different kinds: no leaf below can survive both.
    Nothing,
}
impl Scope {
    pub(crate) const OPEN: Self = Self {
        retains: Retains::Any,
    };
    fn enter(self, expression: &Expr, kind: TokenKind) -> Self {
        // Each of these collects with the kind below and runs collect_classic_trace.
        let kind = match expression {
            Expr::MatchOnly(_) => TokenKind::MatchOnly,
            Expr::InvertMatch(_)
            | Expr::Rule(_)
            | Expr::Capture(_, _)
            | Expr::TextValue(_)
            | Expr::ValueBoundary(_)
            | Expr::CaptureBoundary(_, _)
            | Expr::InputCaptureBoundary(_, _) => kind,
            _ if crate::classic_collector_label(expression).is_some() => kind,
            _ => return self,
        };
        let retains = match self.retains {
            Retains::Any => Retains::Only(kind),
            Retains::Native if kind == TokenKind::Consumed => Retains::Only(kind),
            Retains::Only(only) if only == kind => self.retains,
            _ => Retains::Nothing,
        };
        Self { retains }
    }
    fn enter_native(self, expression: &Expr) -> Self {
        match (self.retains, expression) {
            (Retains::Any, Expr::Custom(_) | Expr::CustomWith { .. }) => Self {
                retains: Retains::Native,
            },
            _ => self,
        }
    }
    fn hides(self, kind: TokenKind, source: &TokenSource) -> bool {
        match self.retains {
            Retains::Any => false,
            Retains::Native => {
                kind != TokenKind::Consumed && matches!(source, TokenSource::Input(_))
            }
            Retains::Only(only) => only != kind,
            Retains::Nothing => true,
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Trace {
    limits: Limits,
    leaves: Vec<Leaf>,
    nodes: Vec<Option<usize>>,
    bytes: u32,
    scope: Scope,
    error: Option<Error>,
    editor: bool,
}
impl Trace {
    pub(crate) fn new(limits: Limits, editor: bool) -> Self {
        let hard = Limits::default();
        Self {
            limits: Limits {
                leaves: limits.leaves.min(hard.leaves),
                source_bytes: limits.source_bytes.min(hard.source_bytes),
            },
            leaves: vec![],
            nodes: vec![],
            bytes: 0,
            scope: Scope::OPEN,
            error: None,
            editor,
        }
    }
    fn result(&self) -> Result<&[Leaf], Error> {
        self.error.clone().map_or(Ok(&self.leaves), Err)
    }
}
pub(crate) struct Mark {
    leaves: u32,
    bytes: u32,
    scope: Scope,
    error: Option<Error>,
}
impl Mark {
    pub(crate) fn of(trace: Option<&Trace>) -> Self {
        trace.map_or(
            Self {
                leaves: 0,
                bytes: 0,
                scope: Scope::OPEN,
                error: None,
            },
            |t| Self {
                leaves: t.leaves.len() as u32,
                bytes: t.bytes,
                scope: t.scope,
                error: t.error.clone(),
            },
        )
    }
    /// The checkpoint of an expression entry. Only an enabled trace enters the expression's
    /// collector scope (Classic) or callback scope (a grammar without a token mode); the mark
    /// keeps the enclosing one.
    pub(crate) fn enter(
        trace: Option<&mut Trace>,
        expression: Option<&Expr>,
        mode: Option<ParseMode>,
        in_grammar: bool,
    ) -> Self {
        match trace {
            None => Self::of(None),
            Some(t) => {
                let mark = Self::of(Some(t));
                match (expression, mode) {
                    (Some(expression), Some(mode)) => {
                        t.scope = t.scope.enter(expression, mode.kind);
                    }
                    (Some(expression), None) if in_grammar => {
                        t.scope = t.scope.enter_native(expression);
                    }
                    _ => {}
                }
                mark
            }
        }
    }
    pub(crate) fn restore(self, trace: Option<&mut Trace>) {
        if let Some(t) = trace {
            t.leaves.truncate(self.leaves as usize);
            t.nodes.truncate(self.leaves as usize);
            t.bytes = self.bytes;
            t.scope = self.scope;
            t.error = self.error;
        }
    }
}
impl Tree {
    pub fn token_trace(&self) -> Option<Result<&[Leaf], Error>> {
        self.tokens.trace.as_ref().map(Trace::result)
    }
}
impl ParseContext<'_> {
    pub(crate) fn retained_tokens(&self) -> crate::token::Store {
        let mut store = (*self.tokens).clone();
        store.trace = self.token_trace.clone();
        store
    }
    /// A custom parser explicitly promises that every committed recognition is
    /// represented by traced Expr/TokenExpr calls. Raw cursor changes must not be
    /// hidden. This declaration applies only to the current custom callback;
    /// nested custom callbacks must independently declare the same contract.
    pub fn declare_complete_token_trace(&mut self) -> bool {
        if self.token_trace.is_none() {
            return false;
        }
        if let Some(contract) = self.trace_custom_contracts.last_mut() {
            *contract = true;
            true
        } else {
            false
        }
    }
    pub fn token_trace(&self) -> Option<Result<&[Leaf], Error>> {
        self.token_trace.as_ref().map(Trace::result)
    }
    pub(crate) fn record_trace(
        &mut self,
        label: &'static str,
        kind: TokenKind,
        source: &TokenSource,
    ) {
        self.record_trace_leaf(label, kind, source, None);
    }
    fn record_trace_leaf(
        &mut self,
        label: &'static str,
        kind: TokenKind,
        source: &TokenSource,
        node: Option<usize>,
    ) {
        if self.token_trace.is_none() {
            return;
        }
        let bytes = match &source {
            TokenSource::Input(span) => self.text(*span).map_or(0, str::len),
            TokenSource::Generated { text, .. } => text.len(),
            TokenSource::Projected { text, .. } => text.len(),
        };
        let consumed = self.position();
        let matched = self.matched_position();
        let trace = self.token_trace.as_mut().unwrap();
        if trace.error.is_some() {
            return;
        }
        if trace.leaves.len() >= trace.limits.leaves
            || bytes
                > trace
                    .limits
                    .source_bytes
                    .saturating_sub(trace.bytes as usize)
        {
            trace.error = Some(Error::Limit);
            return;
        }
        // Within the 4 MiB hard ceiling checked above.
        trace.bytes += bytes as u32;
        trace.nodes.push(node);
        trace.leaves.push(Leaf {
            label,
            kind,
            source: source.clone(),
            consumed,
            matched,
        });
    }
    pub(crate) fn record_trace_node(
        &mut self,
        label: &'static str,
        kind: TokenKind,
        source: &TokenSource,
        node: usize,
    ) {
        match &self.token_trace {
            None => {}
            // The active collectors remove this node, so its leaf never takes budget
            // and generated text is not copied (#866).
            Some(trace) if trace.scope.hides(kind, source) => {}
            Some(_) => self.record_trace_leaf(label, kind, source, Some(node)),
        }
    }
    pub(crate) fn rename_trace_node(&mut self, node: usize, label: &'static str) {
        if let Some(trace) = self.token_trace.as_mut() {
            if trace.nodes.last() == Some(&Some(node)) {
                if let Some(leaf) = trace.leaves.last_mut() {
                    leaf.label = label;
                }
            }
        }
    }
    pub(crate) fn collect_classic_trace(&mut self, mark: &Mark, roots: &[usize]) {
        let Some(trace) = self.token_trace.as_mut() else {
            return;
        };
        trace.scope = mark.scope;
        let start = mark.leaves as usize;
        let mut retained = std::collections::BTreeSet::new();
        let mut pending = roots.to_vec();
        while let Some(node) = pending.pop() {
            if retained.insert(node) {
                pending.extend(&self.nodes[node].children);
            }
        }
        let trace = self.token_trace.as_mut().unwrap();
        let mut removed = 0;
        // Visit only this collector's suffix, never every earlier committed leaf.
        let leaves = trace.leaves.split_off(start);
        let nodes = trace.nodes.split_off(start);
        for (leaf, node) in leaves.into_iter().zip(nodes) {
            if node.is_none_or(|node| retained.contains(&node)) {
                trace.leaves.push(leaf);
                trace.nodes.push(node);
            } else {
                removed += leaf.source_len(&self.byte_offsets);
            }
        }
        // Removed leaves were counted in bytes, which stays within the hard ceiling.
        trace.bytes -= removed as u32;
    }
    /// A Java collector that kept none of its children is itself a leaf where it ended, e.g. an
    /// Optional that matched a virtual token or a lookahead (#1135). Inner collectors get here
    /// first, so an outer one already has its leaf. A group or rule has the name of the Java
    /// base class: the generated class name is not known here.
    #[inline(never)]
    pub(crate) fn trace_empty_collector(
        &mut self,
        expression: &Expr,
        fragment: &crate::Fragment,
        start: usize,
        mark: &Mark,
    ) {
        // An editor trace leaves terminals out without an error: no leaf does not mean empty.
        if self
            .token_trace
            .as_ref()
            .is_none_or(|trace| trace.editor || trace.leaves.len() > mark.leaves as usize)
        {
            return;
        }
        let label = match expression {
            Expr::Capture(_, _) => "__CaptureSite",
            Expr::TextValue(_)
            | Expr::ValueBoundary(_)
            | Expr::CaptureBoundary(_, _)
            | Expr::InputCaptureBoundary(_, _) => "CaptureBoundaryParser",
            Expr::Sequence(_)
            | Expr::Choice(_)
            | Expr::PredictiveChoice { .. }
            | Expr::LongestChoice(_)
            | Expr::UniqueLongestChoice(_)
            | Expr::JavaOptional(_)
            | Expr::JavaRepeat { .. }
            | Expr::JavaTerminatedRepeat { .. } => match crate::classic_collector_label(expression)
            {
                Some("Occurs") | None => "Repeat",
                Some(label) => label,
            },
            _ => return,
        };
        // The collection of a group or rule includes the whitespace it skipped.
        let source = match fragment.source.as_deref() {
            Some(source) if source.classic && source.span.start != source.span.end => {
                Self::token_source(source)
            }
            _ => {
                let at = if self.whitespace && matches!(expression, Expr::Sequence(_)) {
                    self.code_point(start)
                } else {
                    self.position()
                };
                TokenSource::Input(Span { start: at, end: at })
            }
        };
        self.record_trace(label, TokenKind::Consumed, &source);
    }
    pub(crate) fn trace_empty(&mut self, label: &'static str) {
        if self.token_trace.is_some() {
            self.record_trace(
                label,
                TokenKind::Consumed,
                &TokenSource::Input(Span {
                    start: self.position(),
                    end: self.position(),
                }),
            );
        }
    }
    pub(crate) fn trace_atom(&mut self, label: &'static str, start: usize) {
        if self.token_trace.is_none() {
            return;
        }
        let matched = self.matched_position;
        // Atomic subrecognitions commit at their own source end. The outer atom's
        // existing cursor publication and diagnostic behavior are left unchanged.
        self.matched_position = self.position;
        self.record_trace(
            label,
            TokenKind::Consumed,
            &TokenSource::Input(Span {
                start: self.code_point(start),
                end: self.position(),
            }),
        );
        self.matched_position = matched;
    }
    pub(crate) fn unsupported_trace(&mut self, label: &'static str) {
        if let Some(trace) = self.token_trace.as_mut() {
            if trace.editor {
                // The terminal stays out of the trace; later ones are still recorded.
            } else if trace.error.is_none() {
                trace.error = Some(Error::Unsupported(label));
            }
        }
    }
    pub(crate) fn trace_expression(&mut self, expression: &Expr, start: usize) {
        if self.token_trace.is_none() {
            return;
        }
        let (label, kind, begin, end) = match expression {
            Expr::Replay(super::matched_tokens::MATCHED_WORD) => {
                ("WordParser", TokenKind::Consumed, start, self.position)
            }
            Expr::Replay(_) => ("ReplayParser", TokenKind::Consumed, start, self.position),
            Expr::Literal(_) => ("WordParser", TokenKind::Consumed, start, self.position),
            Expr::CaseInsensitive(_) => (
                "UnicodeIgnoreCaseWordParser",
                TokenKind::Consumed,
                start,
                self.position,
            ),
            Expr::Grapheme => ("GraphemeParser", TokenKind::Consumed, start, self.position),
            Expr::Any => (
                "WildCardCharacterParser",
                TokenKind::Consumed,
                start,
                self.position,
            ),
            Expr::CharRange(_, _) | Expr::Except(_) => (
                "SingleCharacterParser",
                TokenKind::Consumed,
                start,
                self.position,
            ),
            // Coloring tells a grammar literal from a declared token; the Java trace does not.
            Expr::JavaLiteral(_) if self.token_trace.as_ref().is_some_and(|t| t.editor) => {
                ("LiteralParser", TokenKind::Consumed, start, self.position)
            }
            // Java's Lexing.LiteralParser("") is a LexicalTokenParser that adds a zero-width token.
            Expr::Lexical(_, _) | Expr::JavaLiteral(_) | Expr::JavaEmptyLiteral => (
                "LexicalTokenParser",
                TokenKind::Consumed,
                start,
                self.position,
            ),
            // Java's Indentation markers are atomic terminals of their own class (#1113).
            Expr::Indentation(marker) => (
                match marker {
                    crate::Indentation::Indent => "IndentParser",
                    crate::Indentation::Dedent => "DedentParser",
                    crate::Indentation::Newline => "NewlineParser",
                    crate::Indentation::AutomaticSemicolon => "AutomaticSemicolonParser",
                },
                TokenKind::Consumed,
                start,
                self.position,
            ),
            Expr::Eof => (
                "EndOfSourceParser",
                TokenKind::Consumed,
                start,
                self.position,
            ),
            Expr::JavaLookahead { .. } | Expr::Lookahead { .. } | Expr::JavaNot(_) => return,
            Expr::Number | Expr::Identifier | Expr::Quoted(_) => return,
            Expr::CodeStart
            | Expr::CodeEnd
            | Expr::LongCodeBlock
            | Expr::JavaUntil(_)
            | Expr::Until(_)
            | Expr::JavaEmpty
            | Expr::Backreference(_) => {
                self.unsupported_trace("compound terminal internal leaves");
                return;
            }
            // Custom parsers can opt into the explicit TokenExpr API; empty trace is not invented.
            Expr::Custom(_) | Expr::CustomWith { .. } => return,
            Expr::Recovery { .. } => {
                self.unsupported_trace("recovery");
                return;
            }
            _ => return,
        };
        self.record_trace(
            label,
            kind,
            &TokenSource::Input(Span {
                start: self.code_point(begin),
                end: self.code_point(end),
            }),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ParseOptions;

    #[test]
    fn editor_trace_skips_unsupported_terminals_and_labels_lexical_literals() {
        let rules = vec![crate::Rule {
            name: "Root",
            expression: Expr::Sequence(vec![
                Expr::JavaUntil("b"),
                Expr::JavaLiteral("b"),
                Expr::Literal("c"),
            ]),
        }];
        let trace = |options| {
            let tree = crate::parse_with_options(&rules, 0, false, "abc", options).unwrap();
            tree.token_trace().unwrap().map(|leaves| {
                leaves
                    .iter()
                    .map(|leaf| leaf.label)
                    .filter(|label| label.ends_with("Parser"))
                    .collect::<Vec<_>>()
            })
        };
        let limits = Limits::default();
        assert!(matches!(
            trace(ParseOptions::default().with_token_trace(limits)),
            Err(Error::Unsupported(_))
        ));
        assert_eq!(
            trace(ParseOptions::default().with_editor_token_trace(limits)),
            Ok(vec!["LiteralParser", "WordParser"])
        );
    }

    /// #1135: a Java collector that kept no child is a leaf; only an editor trace skips terminals,
    /// so there the collector of a skipped terminal is not one.
    #[test]
    fn emptied_collectors_are_leaves_unless_the_editor_trace_skipped_their_terminals() {
        let lookahead = Expr::JavaLookahead {
            pattern: "a",
            positive: true,
        };
        let trace = |expression, options| {
            let rules = vec![crate::Rule {
                name: "Root",
                expression: Expr::Sequence(vec![expression, Expr::Literal("a")]),
            }];
            let tree = crate::parse_with_options(&rules, 0, false, "a", options).unwrap();
            let leaves = tree.token_trace().unwrap().unwrap();
            leaves
                .iter()
                .map(|leaf| (leaf.label, leaf.span().start, leaf.span().end))
                .collect::<Vec<_>>()
        };
        let complete = ParseOptions::default().with_token_trace(Limits::default());
        let editor = ParseOptions::default().with_editor_token_trace(Limits::default());
        let word = ("WordParser", 0, 1);
        for (expression, label) in [
            (lookahead.clone().optional_java(), "Optional"),
            (lookahead.clone().repeat_java(0, None), "ZeroOrMore"),
            (lookahead.clone().repeat_java(1, None), "OneOrMore"),
            (lookahead.clone().repeat_java(1, Some(2)), "Repeat"),
            // The absent body keeps its leaf, with the Java class of its bounds.
            (Expr::Literal("b").repeat_java(0, Some(2)), "Repeat"),
            (Expr::Literal("b").repeat_java(0, None), "ZeroOrMore"),
            // The innermost collector is the leaf.
            (
                Expr::Sequence(vec![lookahead.clone()]).optional_java(),
                "Chain",
            ),
        ] {
            assert_eq!(trace(expression, complete), vec![(label, 0, 0), word]);
        }
        // No collector of its own: the sequence already has another leaf.
        assert_eq!(trace(lookahead.clone(), complete), vec![word]);
        assert_eq!(
            trace(
                Expr::Sequence(vec![Expr::JavaEmpty]).optional_java(),
                editor
            ),
            vec![word]
        );
    }
}
