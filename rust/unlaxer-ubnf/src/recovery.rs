//! Explicit error recovery (#1069). The strict entry points are unaffected: only a caller
//! that asks for a partial AST gets one, always together with what it leaves out.
//!
//! After a strict failure the source is cut into declarations at their terminators. Each
//! one that the strict frontend accepts by itself stays, at its original position.
//! `UBNFRecovery` of the Java frontend follows the same steps.
use crate::lexer::{Kind, Token};
use crate::source::SourceRef;
use crate::{auto_commit, parse, parser, SourceSnapshot, Span, UbnfFile};

/// What a problem leaves out of the partial AST.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construct {
    Grammar,
    Import,
    Setting,
    Token,
    Rule,
    /// Text in which no declaration is recognizable.
    Unknown,
}

impl Construct {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grammar => "grammar",
            Self::Import => "import",
            Self::Setting => "setting",
            Self::Token => "token",
            Self::Rule => "rule",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub construct: Construct,
    /// The declared name, when there is one.
    pub name: Option<String>,
    /// The text left out. For a grammar without its closing brace, the header.
    pub span: Span,
}

/// A partial AST, complete exactly when there are no problems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovered {
    pub snapshot: SourceSnapshot,
    /// In source order.
    pub problems: Vec<Problem>,
}

/// Parse as [`crate::parse_with_source`], or keep the declarations that can be parsed.
pub fn parse_with_recovery(source: impl Into<String>) -> Recovered {
    let source = source.into();
    if let Ok(ast) = parse(&source) {
        return Recovered {
            snapshot: SourceSnapshot { source, ast },
            problems: Vec::new(),
        };
    }
    let mut recovery = Recovery {
        source: &source,
        lexemes: scan(&source),
        closing: Default::default(),
        problems: Vec::new(),
    };
    let mut last = true;
    for at in (0..recovery.lexemes.len()).rev() {
        last |= recovery.header(at) || recovery.is(at, "}") && recovery.is(at + 1, "grammar");
        if recovery.is(at, "}") && last {
            recovery.closing.insert(at);
            last = false;
        }
    }
    let grammars = recovery.file();
    let mut problems = recovery.problems;
    problems.sort_by_key(|problem| (problem.span.codepoint_start, problem.span.codepoint_end));
    let end = End::of(&source);
    let span = span(End::default(), end);
    if problems.is_empty() {
        problems.push(Problem {
            construct: Construct::Unknown,
            name: None,
            span,
        });
    }
    let ast = auto_commit::apply_file(UbnfFile { grammars, span });
    Recovered {
        snapshot: SourceSnapshot { source, ast },
        problems,
    }
}

#[derive(Clone, Copy, Default)]
struct End {
    byte: usize,
    cp: usize,
}

impl End {
    fn of(text: &str) -> Self {
        Self {
            byte: text.len(),
            cp: text.chars().count(),
        }
    }
}

fn span(start: End, end: End) -> Span {
    Span {
        byte_start: start.byte,
        byte_end: end.byte,
        codepoint_start: start.cp,
        codepoint_end: end.cp,
    }
}

struct Lexeme<'a> {
    text: &'a str,
    start: End,
    end: End,
    /// Nothing but trivia precedes it on its line.
    first: bool,
}

/// The lexemes of any text. A quote that its line does not close ends with the line.
fn scan(source: &str) -> Vec<Lexeme<'_>> {
    let mut out = Vec::new();
    let mut at = End::default();
    let mut first = true;
    while at.byte < source.len() {
        let rest = &source[at.byte..];
        let c = rest.chars().next().unwrap_or_default();
        let line = rest.find(['\r', '\n']).unwrap_or(rest.len());
        let word = |accept: fn(&char) -> bool| rest.find(|c| !accept(&c)).unwrap_or(rest.len());
        let (length, lexeme) = if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}') {
            first |= matches!(c, '\r' | '\n');
            (1, false)
        } else if rest.starts_with("//") {
            (line, false)
        } else if let Some(end) = rest.strip_prefix("/*").and_then(|text| text.find("*/")) {
            (end + 4, false)
        } else if c.is_ascii_alphabetic() || c == '_' {
            (word(|c| c.is_ascii_alphanumeric() || *c == '_'), true)
        } else if c.is_ascii_digit() {
            (word(char::is_ascii_digit), true)
        } else if rest.starts_with("::=") {
            (3, true)
        } else if c == '\'' {
            let mut escaped = false;
            let closed = rest[1..line].find(|c| {
                let closes = c == '\'' && !escaped;
                escaped = c == '\\' && !escaped;
                closes
            });
            (closed.map_or(line, |end| end + 2), true)
        } else {
            (c.len_utf8(), true)
        };
        let end = End {
            byte: at.byte + length,
            cp: at.cp + rest[..length].chars().count(),
        };
        if lexeme {
            out.push(Lexeme {
                text: &rest[..length],
                start: at,
                end,
                first,
            });
            first = false;
        }
        at = end;
    }
    out
}

struct Item {
    construct: Construct,
    name: Option<String>,
    /// Lexeme indices, end exclusive.
    start: usize,
    end: usize,
}

struct Recovery<'a> {
    source: &'a str,
    lexemes: Vec<Lexeme<'a>>,
    /// Indices of the braces that close a grammar.
    closing: std::collections::HashSet<usize>,
    problems: Vec<Problem>,
}

impl<'a> Recovery<'a> {
    fn is(&self, at: usize, text: &str) -> bool {
        self.lexemes
            .get(at)
            .is_some_and(|lexeme| lexeme.text == text)
    }
    fn word(&self, at: usize) -> bool {
        self.lexemes.get(at).is_some_and(|lexeme| {
            lexeme
                .text
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        })
    }
    fn text(&self, start: usize, end: usize) -> &'a str {
        &self.source[self.lexemes[start].start.byte..self.lexemes[end - 1].end.byte]
    }
    fn span(&self, start: usize, end: usize) -> Span {
        span(self.lexemes[start].start, self.lexemes[end - 1].end)
    }
    fn name(&self, at: usize) -> Option<String> {
        self.word(at).then(|| self.lexemes[at].text.to_owned())
    }
    fn problem(&mut self, construct: Construct, name: Option<String>, start: usize, end: usize) {
        let span = self.span(start, end);
        self.problems.push(Problem {
            construct,
            name,
            span,
        });
    }

    fn header(&self, at: usize) -> bool {
        self.is(at, "grammar") && self.word(at + 1) && self.is(at + 2, "{")
    }
    /// Only the last brace before the next grammar closes one: others belong to broken rules.
    fn closes(&self, at: usize) -> bool {
        self.closing.contains(&at)
    }
    fn token(&self, at: usize) -> bool {
        self.is(at, "token")
            && self.word(at + 1)
            && (self.is(at + 2, "=") || self.is(at + 2, "::="))
    }
    /// The index of `::=` when `name ::=` or `name(parameters) ::=` starts here.
    fn rule(&self, at: usize) -> Option<usize> {
        if !self.word(at) {
            return None;
        }
        let mut end = at + 1;
        if self.is(end, "(") {
            end += 1;
            while self.word(end) || self.is(end, ",") || self.is(end, "=") {
                end += 1;
            }
            if !self.is(end, ")") {
                return None;
            }
            end += 1;
        }
        self.is(end, "::=").then_some(end)
    }

    fn file(&mut self) -> Vec<crate::GrammarDecl> {
        let mut grammars = Vec::new();
        let mut at = 0;
        while at < self.lexemes.len() {
            if self.header(at) {
                at = self.grammar(at, &mut grammars);
                continue;
            }
            let construct = if self.is(at, "grammar") {
                Construct::Grammar
            } else {
                Construct::Unknown
            };
            let start = at;
            while at < self.lexemes.len() && !self.header(at) {
                at += 1;
            }
            self.problem(construct, None, start, at);
        }
        grammars
    }

    /// The index after the grammar that starts here.
    fn grammar(&mut self, start: usize, grammars: &mut Vec<crate::GrammarDecl>) -> usize {
        let name = self.name(start + 1);
        let mut items = Vec::new();
        let mut at = start + 3;
        while at < self.lexemes.len() && !self.closes(at) && !self.header(at) {
            let item = self.item(at);
            at = item.end;
            items.push(item);
        }
        let closed = self.closes(at);
        let end = at + usize::from(closed);
        if !closed {
            self.problem(Construct::Grammar, name.clone(), start, start + 3);
        }
        let header = self.text(start, start + 3);
        let (kept, broken) = self.select(header, items);
        for item in broken {
            self.problem(item.construct, item.name, item.start, item.end);
        }
        match self.build(start, &kept, end, closed) {
            Some(grammar) => grammars.push(grammar),
            None => self.problem(Construct::Grammar, name, start, end),
        }
        end
    }

    fn item(&self, start: usize) -> Item {
        let item = |construct, name, end| Item {
            construct,
            name,
            start,
            end,
        };
        if self.is(start, "@") && self.is(start + 1, "import") {
            let shaped = self.word(start + 2)
                && self.is(start + 3, "from")
                && self
                    .lexemes
                    .get(start + 4)
                    .is_some_and(|path| path.text.starts_with('\''));
            let end = if shaped {
                start + 5
            } else {
                self.resume(start + 2)
            };
            return item(Construct::Import, self.name(start + 2), end);
        }
        if self.is(start, "@") && self.word(start + 1) && self.is(start + 2, ":") {
            let end = self.setting(start + 3);
            return item(Construct::Setting, self.name(start + 1), end);
        }
        if self.is(start, "token") && self.word(start + 1) {
            let end = if self.is(start + 2, "::=") {
                self.terminator(start + 3, true)
            } else if self.is(start + 2, "=") && self.word(start + 3) {
                self.token_value(start + 4)
            } else {
                self.resume(start + 2)
            };
            return item(Construct::Token, self.name(start + 1), end);
        }
        let end = self.terminator(start, false);
        match (start..end).find(|at| self.rule(*at).is_some()) {
            Some(name) => item(Construct::Rule, self.name(name), end),
            None => item(Construct::Unknown, None, end),
        }
    }

    fn dotted(&self, mut at: usize) -> usize {
        while self.is(at, ".") && self.word(at + 1) {
            at += 2;
        }
        at
    }

    /// After `key :`.
    fn setting(&self, at: usize) -> usize {
        if !self.is(at, "{") {
            return match self.lexemes.get(at) {
                Some(value) if value.text.starts_with(|c: char| c.is_ascii_alphanumeric()) => {
                    self.dotted(at + 1)
                }
                _ => self.resume(at),
            };
        }
        let mut end = at + 1;
        while self.word(end) && self.is(end + 1, ":") && end + 2 < self.lexemes.len() {
            end += 3;
        }
        if self.is(end, "}") {
            end + 1
        } else {
            self.resume(end)
        }
    }

    /// After `token name = value`, whose value is a class name or a call.
    fn token_value(&self, at: usize) -> usize {
        let mut end = self.dotted(at);
        if !self.is(end, "(") {
            return end;
        }
        while end < self.lexemes.len() && !self.is(end, ")") {
            if self.is(end, ";") || self.token(end) || self.rule(end).is_some() || self.closes(end)
            {
                return self.resume(at);
            }
            end += 1;
        }
        self.lexemes.len().min(end + 1)
    }

    /// Where the next declaration can start, for one that has no terminator.
    fn resume(&self, mut at: usize) -> usize {
        while at < self.lexemes.len() && !self.closes(at) {
            if self.is(at, ";") {
                return at + 1;
            }
            if self.is(at, "@") || self.token(at) || self.rule(at).is_some() || self.header(at) {
                break;
            }
            at += 1;
        }
        at
    }

    /// After `;`, or before the declaration that follows a missing one.
    fn terminator(&self, start: usize, mut defined: bool) -> usize {
        let mut at = start;
        while at < self.lexemes.len() && !self.closes(at) {
            if self.is(at, ";") {
                return at + 1;
            }
            let import = self.is(at, "@") && self.is(at + 1, "import");
            if at > start && (import || self.token(at) || self.header(at)) {
                break;
            }
            if self.rule(at).is_some() {
                if defined {
                    return self.annotated(start, at);
                }
                defined = true;
            }
            at += 1;
        }
        at
    }

    /// The start of the annotations of the rule name at `at`: those written on their own lines.
    fn annotated(&self, start: usize, at: usize) -> usize {
        let mut first = at;
        let mut end = at;
        loop {
            let mut name = end.saturating_sub(1);
            if self.is(name, ")") {
                let mut depth = 1;
                while depth > 0 && name > start {
                    name -= 1;
                    depth += usize::from(self.is(name, ")"));
                    depth -= usize::from(self.is(name, "("));
                }
                name = name.saturating_sub(1);
            }
            if name <= start + 1 || !self.word(name) || !self.is(name - 1, "@") {
                return first;
            }
            end = name - 1;
            if self.lexemes[end].first {
                first = end;
            }
        }
    }

    /// The items that the strict frontend accepts, in its order of declarations, and the rest.
    fn select(&self, header: &str, items: Vec<Item>) -> (Vec<Item>, Vec<Item>) {
        // A call needs the declaration of its parameterized rule, but not a correct one.
        let stubs: Vec<(String, String)> = items
            .iter()
            .filter(|item| item.construct == Construct::Rule)
            .filter_map(|item| {
                (item.start..item.end).find_map(|at| {
                    let define = self.rule(at)?;
                    let stub = format!("{} ::= 'x';\n", self.text(at, define));
                    (define > at + 1).then(|| (self.lexemes[at].text.to_owned(), stub))
                })
            })
            .collect();
        let (mut kept, mut broken) = (Vec::<Item>::new(), Vec::new());
        let mut settings = String::new();
        for item in items {
            let text = self.text(item.start, item.end);
            let ordered = kept
                .last()
                .is_none_or(|last| last.construct as u8 <= item.construct as u8);
            let mut context = format!("{header}\n{settings}");
            if item.construct == Construct::Rule {
                for (name, stub) in &stubs {
                    if item.name.as_ref() != Some(name) {
                        context.push_str(stub);
                    }
                }
                if parse(&format!("{context}}}")).is_err() {
                    context = format!("{header}\n{settings}");
                }
            }
            if ordered
                && item.construct != Construct::Unknown
                && parse(&format!("{context}{text}\n}}")).is_ok()
            {
                if item.construct == Construct::Setting {
                    settings.push_str(text);
                    settings.push('\n');
                }
                kept.push(item);
            } else {
                broken.push(item);
            }
        }
        (kept, broken)
    }

    fn build(
        &self,
        start: usize,
        kept: &[Item],
        end: usize,
        closed: bool,
    ) -> Option<crate::GrammarDecl> {
        let mut ranges = vec![(start, start + 3)];
        ranges.extend(kept.iter().map(|item| (item.start, item.end)));
        if closed {
            ranges.push((end - 1, end));
        }
        let mut tokens = Vec::new();
        for (start, end) in ranges {
            let offset = self.lexemes[start].start;
            let mut part = crate::lexer::lex(self.text(start, end)).ok()?;
            part.pop();
            tokens.extend(part.into_iter().map(|mut token| {
                token.span.byte_start += offset.byte;
                token.span.byte_end += offset.byte;
                token.span.codepoint_start += offset.cp;
                token.span.codepoint_end += offset.cp;
                token.storage.start += offset.byte;
                token.storage.end += offset.byte;
                token
            }));
        }
        let end = self.lexemes[end - 1].end;
        let empty = |kind| Token {
            kind,
            span: span(end, end),
            storage: end.byte..end.byte,
        };
        if !closed {
            tokens.push(empty(Kind::Symbol('}')));
        }
        tokens.push(empty(Kind::Eof));
        let file = parser::parse(SourceRef::Scalar(self.source), tokens).ok()?;
        file.grammars.into_iter().next()
    }
}
