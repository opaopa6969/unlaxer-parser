//! General context-free analysis of a UBNF grammar: every derivation, as a packed parse forest.
//!
//! This is a separate, explicitly selected analysis. Generated parsers keep their PEG meaning.
//! Choices are unordered here, repetitions are not greedy, and left recursion is allowed. Tokens
//! stay deterministic. Constructs whose acceptance depends on parse state are rejected by name.
//! See `docs/parse-forest.md`; Java's `org.unlaxer.dsl.tooling.ParseForest` prints the same JSON.
use crate::portability::quote;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use unlaxer_runtime::lexical::{LexicalExpression as Program, Op as ProgramOp};
use unlaxer_ubnf::lexical::{LexicalExpression as Syntax, Op};
use unlaxer_ubnf::*;

/// Derivation counts stop here, so that both languages print the same number.
pub const DERIVATION_CAP: u64 = 1_000_000_000;
const REPEAT_CAP: u32 = 64;

/// Work and output bounds. Exceeding one is an explicit result, never a partial forest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub steps: usize,
    pub nodes: usize,
    pub alternatives: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            steps: 1_000_000,
            nodes: 10_000,
            alternatives: 20_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Accepted(Forest),
    /// Code point just after the farthest token that matched.
    Rejected {
        furthest: usize,
    },
    Unsupported(String),
    InvalidGrammar,
    /// Which bound was exceeded: `steps`, `nodes` or `alternatives`.
    Limit(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forest {
    /// More than one only when input tokens may consume what trailing trivia would.
    pub roots: Vec<usize>,
    pub nodes: Vec<Node>,
    /// `None` when a rule derives itself without consuming input: infinitely many trees.
    pub derivations: Option<u64>,
}

impl Forest {
    pub fn ambiguous(&self) -> bool {
        self.derivations != Some(1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: &'static str,
    /// The rule, or the rule that owns an anonymous group or repetition.
    pub rule: String,
    /// The `@mapping` class.
    pub type_name: Option<String>,
    /// Code points. `start` is where the node was tried, so it precedes leading trivia.
    pub start: usize,
    pub end: usize,
    pub alternatives: Vec<Alternative>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    /// Which alternative of the rule, group or repetition.
    pub choice: usize,
    pub children: Vec<Child>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    pub capture: Option<String>,
    pub value: ChildValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildValue {
    Node(usize),
    Literal {
        text: String,
        start: usize,
        end: usize,
    },
    Token {
        name: String,
        start: usize,
        end: usize,
    },
}

/// Analyses `input` from `entry`, or from the only `@root` rule.
pub fn parse(file: &UbnfFile, entry: Option<&str>, input: &str, limits: Limits) -> Outcome {
    let grammar = match lower(file, entry) {
        Ok(grammar) => grammar,
        Err(outcome) => return outcome,
    };
    let mut chart = Chart::new(&grammar, input);
    if !chart.run(limits.steps) {
        return Outcome::Limit("steps");
    }
    chart.forest(limits)
}

// ---- Grammar lowering ----

struct Grammar {
    trivia: Vec<Trivia>,
    symbols: Vec<Nonterminal>,
    entry: usize,
}

#[derive(Clone)]
enum Trivia {
    None,
    Java,
    Named(Program),
}

struct Nonterminal {
    kind: &'static str,
    rule: String,
    type_name: Option<String>,
    trivia: usize,
    productions: Vec<Production>,
}

#[derive(Default)]
struct Production {
    parts: Vec<Part>,
    /// Parts from here on must consume input, so an empty iteration is not a second derivation.
    consuming_from: Option<usize>,
}

#[derive(Clone)]
struct Part {
    capture: Option<String>,
    symbol: Symbol,
}

#[derive(Clone)]
enum Symbol {
    Literal(String),
    Token(String, Matcher),
    Nonterminal(usize),
}

#[derive(Clone)]
enum Matcher {
    Any,
    Eof,
    Empty,
    Range(char, char),
    Except(String),
    Lexical(Program),
}

type Lowered<T> = Result<T, Outcome>;

fn unsupported<T>(subject: impl Into<String>) -> Lowered<T> {
    Err(Outcome::Unsupported(subject.into()))
}

struct Lowering<'a> {
    grammar: &'a GrammarDecl,
    lexical: HashMap<String, Syntax>,
    rules: HashMap<&'a str, usize>,
    trivia: Vec<Trivia>,
    symbols: Vec<Nonterminal>,
}

fn lower(file: &UbnfFile, entry: Option<&str>) -> Lowered<Grammar> {
    let [grammar] = file.grammars.as_slice() else {
        return unsupported("multiple grammars");
    };
    let lexical = crate::lexical::compile_syntax(grammar).map_err(|_| Outcome::InvalidGrammar)?;
    let mut style = None;
    for setting in &grammar.settings {
        match (setting.key.as_str(), &setting.value) {
            ("package" | "ubnf" | "feature" | "memoSafeToken", _) => {}
            ("whitespace", SettingValue::String(value)) if style.is_none() => style = Some(value),
            (key, _) => return unsupported(format!("setting {key}")),
        }
    }
    let mut names = HashSet::new();
    for token in &grammar.tokens {
        if !names.insert(token.name.as_str()) {
            return unsupported(format!("duplicate {}", token.name));
        }
    }
    let mut this = Lowering {
        grammar,
        lexical,
        rules: HashMap::new(),
        trivia: vec![],
        symbols: vec![],
    };
    let global = match style {
        Some(style) => this.style(style)?,
        None => Trivia::None,
    };
    let mut root = None;
    for (index, rule) in grammar.rules.iter().enumerate() {
        if !names.insert(&rule.name) {
            return unsupported(format!("duplicate {}", rule.name));
        }
        this.rules.insert(&rule.name, index);
        let mut trivia = global.clone();
        let mut type_name = None;
        for annotation in &rule.annotations {
            match &annotation.kind {
                AnnotationKind::Root if root.is_some() => return unsupported("root"),
                AnnotationKind::Root => root = Some(index),
                AnnotationKind::Mapping { class_name, .. } => type_name = Some(class_name.clone()),
                AnnotationKind::Whitespace { style } => {
                    trivia = this.style(style.as_deref().unwrap_or("javaStyle"))?;
                }
                other => {
                    if let Some(name) = restricting(other) {
                        return unsupported(format!("@{name} in {}", rule.name));
                    }
                }
            }
        }
        this.trivia.push(trivia);
        this.symbols.push(Nonterminal {
            kind: "rule",
            rule: rule.name.clone(),
            type_name,
            trivia: index,
            productions: vec![],
        });
    }
    let entry = match entry {
        Some(name) => this.rules.get(name).copied(),
        None => root,
    };
    let Some(entry) = entry else {
        return unsupported("root");
    };
    for (index, rule) in grammar.rules.iter().enumerate() {
        this.symbols[index].productions = this.productions(&rule.body, index)?;
    }
    Ok(Grammar {
        trivia: this.trivia,
        symbols: this.symbols,
        entry,
    })
}

/// Annotations that make a generated parser accept less than its context-free grammar.
fn restricting(annotation: &AnnotationKind) -> Option<&'static str> {
    Some(match annotation {
        AnnotationKind::Interleave { .. } => "interleave",
        AnnotationKind::LexicalContext { .. } => "lexicalContext",
        AnnotationKind::Backref { .. } => "backref",
        AnnotationKind::LongestChoice => "longestChoice",
        AnnotationKind::UniqueLongestChoice => "uniqueLongestChoice",
        AnnotationKind::Predicate { .. } => "predicate",
        AnnotationKind::NamePredicate { .. } => "namePredicate",
        _ => return None,
    })
}

impl Lowering<'_> {
    fn style(&self, style: &str) -> Lowered<Trivia> {
        let style = style.trim();
        if style.eq_ignore_ascii_case("javaStyle") {
            return Ok(Trivia::Java);
        }
        if style.eq_ignore_ascii_case("none") {
            return Ok(Trivia::None);
        }
        match self.lexical.get(style) {
            Some(program) => Ok(Trivia::Named(self.program(style, program)?)),
            None => unsupported(format!("whitespace {style}")),
        }
    }

    fn productions(&mut self, body: &RuleBody, owner: usize) -> Lowered<Vec<Production>> {
        let mut result = vec![];
        for sequence in &body.alternatives {
            let mut parts = vec![];
            for element in &sequence.elements {
                parts.push(self.part(element, owner)?);
            }
            result.push(Production {
                parts,
                consuming_from: None,
            });
        }
        Ok(result)
    }

    fn part(&mut self, element: &AnnotatedElement, owner: usize) -> Lowered<Part> {
        if element.typeof_constraint.is_some() {
            return self.reject("@typeof", owner);
        }
        Ok(Part {
            capture: element.capture.clone(),
            symbol: self.atom(&element.element.kind, owner)?,
        })
    }

    /// A repeated or optional body as one symbol.
    fn body(&mut self, body: &RuleBody, owner: usize) -> Lowered<Part> {
        if let [sequence] = body.alternatives.as_slice() {
            if let [element] = sequence.elements.as_slice() {
                return self.part(element, owner);
            }
        }
        let productions = self.productions(body, owner)?;
        Ok(self.anonymous("group", owner, productions))
    }

    fn anonymous(
        &mut self,
        kind: &'static str,
        owner: usize,
        productions: Vec<Production>,
    ) -> Part {
        self.symbols.push(Nonterminal {
            kind,
            rule: self.grammar.rules[owner].name.clone(),
            type_name: None,
            trivia: owner,
            productions,
        });
        Part {
            capture: None,
            symbol: Symbol::Nonterminal(self.symbols.len() - 1),
        }
    }

    fn reject<T>(&self, what: &str, owner: usize) -> Lowered<T> {
        unsupported(format!("{what} in {}", self.grammar.rules[owner].name))
    }

    fn atom(&mut self, element: &ElementKind, owner: usize) -> Lowered<Symbol> {
        let repeat = |this: &mut Self, body: Part, min: u32, max: Option<u32>| {
            let id = this.symbols.len();
            let copies = |count: u32| vec![body.clone(); count as usize];
            let mut productions = vec![];
            for count in min..=max.unwrap_or(min) {
                productions.push(Production {
                    parts: copies(count),
                    consuming_from: (count > min).then_some(min as usize),
                });
            }
            if max.is_none() {
                let again = Part {
                    capture: None,
                    symbol: Symbol::Nonterminal(id),
                };
                productions.push(Production {
                    parts: vec![again, body],
                    consuming_from: Some(1),
                });
            }
            this.anonymous("repeat", owner, productions)
        };
        let part = match element {
            ElementKind::Terminal(SourceText::Scalar(text)) if !text.is_empty() => {
                return Ok(Symbol::Literal(text.to_string()));
            }
            ElementKind::RuleRef {
                namespace: None,
                name,
            } => return self.reference(name, owner),
            ElementKind::Group(body) => {
                let productions = self.productions(body, owner)?;
                self.anonymous("group", owner, productions)
            }
            ElementKind::Optional(body) => {
                let body = self.body(body, owner)?;
                let present = Production {
                    parts: vec![body],
                    consuming_from: Some(0),
                };
                self.anonymous("optional", owner, vec![Production::default(), present])
            }
            ElementKind::Repeat(body) => {
                let body = self.body(body, owner)?;
                repeat(self, body, 0, None)
            }
            ElementKind::OneOrMore(element) => {
                let body = self.bare(&element.kind, owner)?;
                repeat(self, body, 1, None)
            }
            ElementKind::BoundedRepeat { element, min, max } => {
                let body = self.bare(&element.kind, owner)?;
                let max = max.filter(|max| *max != i32::MAX as u32);
                if max.unwrap_or(*min) > REPEAT_CAP {
                    return self.reject("repeat bound", owner);
                }
                repeat(self, body, *min, max)
            }
            ElementKind::Separated { element, separator } => {
                let element = self.bare(&element.kind, owner)?;
                let separator = self.bare(&separator.kind, owner)?;
                let again = Part {
                    capture: None,
                    symbol: Symbol::Nonterminal(self.symbols.len()),
                };
                let first = Production {
                    parts: vec![element.clone()],
                    consuming_from: None,
                };
                let rest = Production {
                    parts: vec![again, separator, element],
                    consuming_from: None,
                };
                self.anonymous("separated", owner, vec![first, rest])
            }
            ElementKind::Terminal(_) => return self.reject("literal", owner),
            ElementKind::RuleRef { name, .. } => {
                return self.reject(&format!("reference {name}"), owner)
            }
            ElementKind::OwnedCapture { .. } => return self.reject("CAPTURE", owner),
            ElementKind::Replay { .. } => return self.reject("SAME_AS", owner),
            ElementKind::CaptureScope(_) => return self.reject("CAPTURE_SCOPE", owner),
            ElementKind::Commit { .. } => return self.reject("COMMIT", owner),
            ElementKind::Label { .. } => return self.reject("LABEL", owner),
            ElementKind::Catch { .. } => return self.reject("CATCH", owner),
            ElementKind::Error(_) => return self.reject("ERROR", owner),
        };
        Ok(part.symbol)
    }

    fn bare(&mut self, element: &ElementKind, owner: usize) -> Lowered<Part> {
        Ok(Part {
            capture: None,
            symbol: self.atom(element, owner)?,
        })
    }

    fn reference(&self, name: &str, owner: usize) -> Lowered<Symbol> {
        if let Some(rule) = self.rules.get(name) {
            return Ok(Symbol::Nonterminal(*rule));
        }
        let Some(token) = self.grammar.tokens.iter().find(|token| token.name == name) else {
            return self.reject(&format!("reference {name}"), owner);
        };
        let matcher = match &token.kind {
            TokenKind::Declarative { .. } => {
                Matcher::Lexical(self.program(name, &self.lexical[name])?)
            }
            TokenKind::Any => Matcher::Any,
            TokenKind::Eof => Matcher::Eof,
            TokenKind::Empty => Matcher::Empty,
            TokenKind::CharRange { min, max } => Matcher::Range(*min, *max),
            TokenKind::Negation { excluded_chars } => Matcher::Except(excluded_chars.clone()),
            _ => return unsupported(format!("token {name}")),
        };
        Ok(Symbol::Token(name.into(), matcher))
    }

    /// The runtime matcher borrows `'static` text from generated code. Here the grammar is read at
    /// run time, so its few lexical literals are leaked; the amount is bounded by the grammar.
    fn program(&self, name: &str, syntax: &Syntax) -> Lowered<Program> {
        let op = match syntax.op {
            Op::LITERAL => ProgramOp::LITERAL,
            Op::ANY => ProgramOp::ANY,
            Op::XID_IDENTIFIER => ProgramOp::XID_IDENTIFIER,
            Op::EOF => ProgramOp::EOF,
            Op::BOF => ProgramOp::BOF,
            Op::BOL => ProgramOp::BOL,
            Op::EOL => ProgramOp::EOL,
            Op::RANGE => ProgramOp::RANGE,
            Op::EXCEPT => ProgramOp::EXCEPT,
            Op::SEQUENCE => ProgramOp::SEQUENCE,
            Op::CHOICE => ProgramOp::CHOICE,
            Op::REPEAT => ProgramOp::REPEAT,
            Op::LOOK => ProgramOp::LOOK,
            Op::NOT => ProgramOp::NOT,
            Op::CAPTURE => ProgramOp::CAPTURE,
            Op::BACKREF => ProgramOp::BACKREF,
            Op::SCOPE => ProgramOp::SCOPE,
            Op::REF => return Err(Outcome::InvalidGrammar),
        };
        let Some(text) = syntax.text.as_str() else {
            return unsupported(format!("token {name}"));
        };
        let mut children = vec![];
        for child in &syntax.children {
            children.push(self.program(name, child)?);
        }
        Ok(Program {
            op,
            text: Box::leak(text.to_owned().into_boxed_str()),
            min: syntax.min,
            max: syntax.max,
            children,
        })
    }
}

// ---- Recognition: every (rule, start) keeps its set of ends and the positions waiting on it ----

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Step {
    call: usize,
    production: usize,
    dot: usize,
    position: usize,
}

struct Call {
    symbol: usize,
    start: usize,
    ends: BTreeSet<usize>,
    waiting: Vec<Step>,
}

struct Chart<'a> {
    grammar: &'a Grammar,
    input: &'a str,
    calls: Vec<Call>,
    index: HashMap<(usize, usize), usize>,
    seen: HashSet<Step>,
    pending: Vec<Step>,
    furthest: usize,
}

impl<'a> Chart<'a> {
    fn new(grammar: &'a Grammar, input: &'a str) -> Self {
        let mut chart = Self {
            grammar,
            input,
            calls: vec![],
            index: HashMap::new(),
            seen: HashSet::new(),
            pending: vec![],
            furthest: 0,
        };
        chart.call(grammar.entry, 0);
        chart
    }

    fn call(&mut self, symbol: usize, start: usize) -> usize {
        if let Some(call) = self.index.get(&(symbol, start)) {
            return *call;
        }
        let call = self.calls.len();
        self.index.insert((symbol, start), call);
        self.calls.push(Call {
            symbol,
            start,
            ends: BTreeSet::new(),
            waiting: vec![],
        });
        for production in 0..self.grammar.symbols[symbol].productions.len() {
            self.push(Step {
                call,
                production,
                dot: 0,
                position: start,
            });
        }
        call
    }

    fn push(&mut self, step: Step) {
        if self.seen.insert(step) {
            self.pending.push(step);
        }
    }

    fn run(&mut self, limit: usize) -> bool {
        while let Some(step) = self.pending.pop() {
            if self.seen.len() > limit {
                return false;
            }
            let grammar = self.grammar;
            let symbol = self.calls[step.call].symbol;
            let nonterminal = &grammar.symbols[symbol];
            let next = |position| Step {
                dot: step.dot + 1,
                position,
                ..step
            };
            match nonterminal.productions[step.production].parts.get(step.dot) {
                None => {
                    if self.calls[step.call].ends.insert(step.position) {
                        for waiting in self.calls[step.call].waiting.clone() {
                            self.push(Step {
                                dot: waiting.dot + 1,
                                position: step.position,
                                ..waiting
                            });
                        }
                    }
                }
                Some(Part {
                    symbol: Symbol::Nonterminal(callee),
                    ..
                }) => {
                    let call = self.call(*callee, step.position);
                    self.calls[call].waiting.push(step);
                    for end in self.calls[call].ends.clone() {
                        self.push(next(end));
                    }
                }
                Some(part) => {
                    let trivia = &grammar.trivia[nonterminal.trivia];
                    if let Some((_, end)) = self.terminal(trivia, &part.symbol, step.position) {
                        self.furthest = self.furthest.max(end);
                        self.push(next(end));
                    }
                }
            }
        }
        self.seen.len() <= limit
    }

    /// Token start and end. A token that consumes nothing leaves leading trivia alone.
    fn terminal(&self, trivia: &Trivia, symbol: &Symbol, from: usize) -> Option<(usize, usize)> {
        let start = self.skip(trivia, from);
        let rest = &self.input[start..];
        let end = match symbol {
            Symbol::Literal(text) => rest.starts_with(text).then_some(start + text.len()),
            Symbol::Token(_, matcher) => match matcher {
                Matcher::Any => rest.chars().next().map(|c| start + c.len_utf8()),
                Matcher::Eof => rest.is_empty().then_some(start),
                Matcher::Empty => Some(start),
                Matcher::Range(min, max) => rest
                    .chars()
                    .next()
                    .filter(|c| min <= c && c <= max)
                    .map(|c| start + c.len_utf8()),
                Matcher::Except(excluded) => rest
                    .chars()
                    .next()
                    .filter(|c| !excluded.contains(*c))
                    .map(|c| start + c.len_utf8()),
                Matcher::Lexical(program) => program.match_at(self.input, start),
            },
            Symbol::Nonterminal(_) => None,
        }?;
        Some(if end == start {
            (from, from)
        } else {
            (start, end)
        })
    }

    fn skip(&self, trivia: &Trivia, from: usize) -> usize {
        let mut position = from;
        loop {
            let start = position;
            match trivia {
                Trivia::None => return position,
                Trivia::Named(program) => {
                    if let Some(end) = program.match_at(self.input, position) {
                        position = end;
                    }
                }
                Trivia::Java => {
                    let bytes = self.input.as_bytes();
                    while bytes
                        .get(position)
                        .is_some_and(|c| matches!(c, b' ' | 9..=13))
                    {
                        position += 1;
                    }
                    let rest = &self.input[position..];
                    if rest.starts_with("//") {
                        position += rest.find(['\r', '\n']).unwrap_or(rest.len());
                    } else if let Some(end) =
                        rest.strip_prefix("/*").and_then(|text| text.find("*/"))
                    {
                        position += end + 4;
                    }
                }
            }
            if position <= start {
                return start;
            }
        }
    }

    // ---- Forest ----

    fn forest(&self, limits: Limits) -> Outcome {
        let code_points = code_points(self.input);
        let trivia = &self.grammar.trivia[self.grammar.symbols[self.grammar.entry].trivia];
        let mut found: Vec<(usize, usize)> = self.calls[0]
            .ends
            .iter()
            .filter(|end| self.skip(trivia, **end) == self.input.len())
            .map(|end| (0, *end))
            .collect();
        if found.is_empty() {
            return Outcome::Rejected {
                furthest: code_points[self.furthest],
            };
        }
        let roots: Vec<usize> = (0..found.len()).collect();
        let mut ids: HashMap<(usize, usize), usize> =
            found.iter().copied().zip(roots.clone()).collect();
        let mut nodes = vec![];
        let mut total = 0;
        while nodes.len() < found.len() {
            let (call, end) = found[nodes.len()];
            let symbol = &self.grammar.symbols[self.calls[call].symbol];
            let mut alternatives = vec![];
            for (choice, production) in symbol.productions.iter().enumerate() {
                let mut walk = Walk {
                    chart: self,
                    trivia: &self.grammar.trivia[symbol.trivia],
                    production,
                    end,
                    dead: HashSet::new(),
                    path: vec![],
                    found: vec![],
                    room: limits.alternatives.saturating_sub(total),
                };
                walk.from(self.calls[call].start);
                total += walk.found.len();
                if total > limits.alternatives {
                    return Outcome::Limit("alternatives");
                }
                for path in walk.found {
                    let mut children = vec![];
                    for (part, (start, stop)) in production.parts.iter().zip(path) {
                        let (start_cp, stop_cp) = (code_points[start], code_points[stop]);
                        let value = match &part.symbol {
                            Symbol::Nonterminal(callee) => {
                                let key = (self.index[&(*callee, start)], stop);
                                let next = found.len();
                                let id = *ids.entry(key).or_insert(next);
                                if id == next {
                                    found.push(key);
                                }
                                ChildValue::Node(id)
                            }
                            Symbol::Literal(text) => ChildValue::Literal {
                                text: text.clone(),
                                start: start_cp,
                                end: stop_cp,
                            },
                            Symbol::Token(name, _) => ChildValue::Token {
                                name: name.clone(),
                                start: start_cp,
                                end: stop_cp,
                            },
                        };
                        children.push(Child {
                            capture: part.capture.clone(),
                            value,
                        });
                    }
                    alternatives.push(Alternative { choice, children });
                }
            }
            if found.len() > limits.nodes {
                return Outcome::Limit("nodes");
            }
            nodes.push(Node {
                kind: symbol.kind,
                rule: symbol.rule.clone(),
                type_name: symbol.type_name.clone(),
                start: code_points[self.calls[call].start],
                end: code_points[end],
                alternatives,
            });
        }
        let derivations = derivations(&nodes, &roots);
        Outcome::Accepted(Forest {
            roots,
            nodes,
            derivations,
        })
    }
}

/// Every way one production covers one span. Token and child boundaries, in source order.
struct Walk<'a, 'b> {
    chart: &'a Chart<'b>,
    trivia: &'a Trivia,
    production: &'a Production,
    end: usize,
    /// `(parts done, position)` from which the span cannot be completed.
    dead: HashSet<(usize, usize)>,
    path: Vec<(usize, usize)>,
    found: Vec<Vec<(usize, usize)>>,
    room: usize,
}

impl Walk<'_, '_> {
    fn from(&mut self, position: usize) -> bool {
        let dot = self.path.len();
        let Some(part) = self.production.parts.get(dot) else {
            if position == self.end {
                self.found.push(self.path.clone());
            }
            return position == self.end;
        };
        if self.dead.contains(&(dot, position)) {
            return false;
        }
        let spans: Vec<(usize, usize)> = match &part.symbol {
            Symbol::Nonterminal(callee) => {
                self.chart
                    .index
                    .get(&(*callee, position))
                    .map_or(vec![], |call| {
                        let ends = &self.chart.calls[*call].ends;
                        ends.iter().map(|end| (position, *end)).collect()
                    })
            }
            symbol => self
                .chart
                .terminal(self.trivia, symbol, position)
                .into_iter()
                .collect(),
        };
        let consuming = self.production.consuming_from.is_some_and(|at| dot >= at);
        let mut reached = false;
        for (start, end) in spans {
            if end > self.end || consuming && end == position {
                continue;
            }
            if self.found.len() > self.room {
                return true;
            }
            self.path.push((start, end));
            reached |= self.from(end);
            self.path.pop();
        }
        if !reached {
            self.dead.insert((dot, position));
        }
        reached
    }
}

/// Trees under the roots, or `None` when a node contains itself.
fn derivations(nodes: &[Node], roots: &[usize]) -> Option<u64> {
    let children = |node: &Node| -> BTreeSet<usize> {
        node.alternatives
            .iter()
            .flat_map(|alternative| &alternative.children)
            .filter_map(|child| match child.value {
                ChildValue::Node(id) => Some(id),
                _ => None,
            })
            .collect()
    };
    let mut parents = vec![vec![]; nodes.len()];
    let mut waiting = vec![0; nodes.len()];
    for (id, node) in nodes.iter().enumerate() {
        for child in children(node) {
            parents[child].push(id);
            waiting[id] += 1;
        }
    }
    let mut ready: Vec<usize> = (0..nodes.len()).filter(|id| waiting[*id] == 0).collect();
    let mut counts = vec![None; nodes.len()];
    while let Some(id) = ready.pop() {
        let mut sum = 0u64;
        for alternative in &nodes[id].alternatives {
            let mut product = 1u64;
            for child in &alternative.children {
                if let ChildValue::Node(child) = child.value {
                    product = (product * counts[child].unwrap_or(0)).min(DERIVATION_CAP);
                }
            }
            sum = (sum + product).min(DERIVATION_CAP);
        }
        counts[id] = Some(sum);
        for parent in &parents[id] {
            waiting[*parent] -= 1;
            if waiting[*parent] == 0 {
                ready.push(*parent);
            }
        }
    }
    if counts.contains(&None) {
        return None;
    }
    let mut total = 0;
    for root in roots {
        total = (total + counts[*root]?).min(DERIVATION_CAP);
    }
    Some(total)
}

/// Code point offset of every byte boundary.
fn code_points(input: &str) -> Vec<usize> {
    let mut result = vec![0; input.len() + 1];
    let mut count = 0;
    for (at, character) in input.char_indices() {
        result[at] = count;
        count += 1;
        for byte in 1..character.len_utf8() {
            result[at + byte] = count;
        }
    }
    result[input.len()] = count;
    result
}

// ---- JSON ----

impl Outcome {
    pub fn to_json(&self) -> String {
        let mut json = String::from("{\"schemaVersion\":1,\"status\":");
        match self {
            Self::Accepted(forest) => forest.write(&mut json),
            Self::Rejected { furthest } => {
                let _ = write!(json, "\"rejected\",\"furthest\":{furthest}");
            }
            Self::Unsupported(subject) => {
                let _ = write!(json, "\"unsupported\",\"subject\":{}", quote(subject));
            }
            Self::InvalidGrammar => json.push_str("\"invalid-grammar\""),
            Self::Limit(limit) => {
                let _ = write!(json, "\"limit\",\"limit\":\"{limit}\"");
            }
        }
        json.push('}');
        json
    }
}

impl Forest {
    fn write(&self, json: &mut String) {
        let _ = write!(
            json,
            "\"accepted\",\"ambiguous\":{},\"derivations\":",
            self.ambiguous()
        );
        match self.derivations {
            Some(count) => {
                let _ = write!(json, "{count}");
            }
            None => json.push_str("\"infinite\""),
        }
        let _ = write!(json, ",\"roots\":{:?},\"nodes\":[", self.roots);
        for (id, node) in self.nodes.iter().enumerate() {
            let _ = write!(
                json,
                "{}{{\"id\":{id},\"kind\":\"{}\",\"rule\":{},\"type\":{},\"start\":{},\"end\":{},\"alternatives\":[",
                if id == 0 { "" } else { "," },
                node.kind,
                quote(&node.rule),
                optional(&node.type_name),
                node.start,
                node.end
            );
            for (at, alternative) in node.alternatives.iter().enumerate() {
                let _ = write!(
                    json,
                    "{}{{\"choice\":{},\"children\":[",
                    if at == 0 { "" } else { "," },
                    alternative.choice
                );
                for (at, child) in alternative.children.iter().enumerate() {
                    let _ = write!(
                        json,
                        "{}{{\"capture\":{},",
                        if at == 0 { "" } else { "," },
                        optional(&child.capture)
                    );
                    let _ = match &child.value {
                        ChildValue::Node(id) => write!(json, "\"node\":{id}}}"),
                        ChildValue::Literal { text, start, end } => write!(
                            json,
                            "\"literal\":{},\"start\":{start},\"end\":{end}}}",
                            quote(text)
                        ),
                        ChildValue::Token { name, start, end } => write!(
                            json,
                            "\"token\":{},\"start\":{start},\"end\":{end}}}",
                            quote(name)
                        ),
                    };
                }
                json.push_str("]}");
            }
            json.push_str("]}");
        }
        json.push(']');
    }
}

fn optional(value: &Option<String>) -> String {
    value.as_deref().map_or("null".into(), quote)
}
