//! Bootstrap parser-graph replay. The graph records structure, not wire replies.
//! Kept separate from the native frontend and from editor AST authorization.
use super::{diagnostic, text};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Word,
    Character,
    Chain,
    Choice,
    Declarations,
    Repeat,
    Zero,
    Not,
    Invert,
    Wrapper,
    Look,
    Adjacent,
    Parameterized,
    Lexical,
    Comment,
}

impl Kind {
    fn new(name: &str) -> Self {
        match name {
            "word" => Self::Word,
            "character" => Self::Character,
            "chain" => Self::Chain,
            "choice" => Self::Choice,
            "declarations" => Self::Declarations,
            "repeat" => Self::Repeat,
            "zero" => Self::Zero,
            "not" => Self::Not,
            "invert" => Self::Invert,
            "wrapper" => Self::Wrapper,
            "look" => Self::Look,
            "adjacent" => Self::Adjacent,
            "parameterized" => Self::Parameterized,
            "lexical" => Self::Lexical,
            "comment" => Self::Comment,
            _ => panic!("unknown parser kind in the bootstrap graph: {name}"),
        }
    }
}

struct Node {
    name: String,
    kind: Kind,
    children: Vec<usize>,
    terminal: bool,
    hints: Vec<String>,
    word: String,
    ranges: Vec<(u32, u32)>,
    min: usize,
    max: usize,
    terminator: Option<usize>,
}

fn nodes() -> &'static [Node] {
    static GRAPH: OnceLock<Vec<Node>> = OnceLock::new();
    GRAPH.get_or_init(|| {
        let value: Value = serde_json::from_str(include_str!("bootstrap-graph.json")).unwrap();
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|n| Node {
                name: n["name"].as_str().unwrap().into(),
                kind: Kind::new(n["kind"].as_str().unwrap()),
                children: n["children"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as usize)
                    .collect(),
                terminal: n["terminal"].as_bool().unwrap(),
                hints: n["hints"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().into())
                    .collect(),
                word: n["word"].as_str().unwrap_or("").into(),
                ranges: n["ranges"]
                    .as_array()
                    .map(|rs| {
                        rs.iter()
                            .map(|r| (r[0].as_u64().unwrap() as u32, r[1].as_u64().unwrap() as u32))
                            .collect()
                    })
                    .unwrap_or_default(),
                min: n["min"].as_u64().unwrap_or(0) as usize,
                max: n["max"].as_u64().unwrap_or(0) as usize,
                terminator: n["terminator"].as_u64().map(|i| i as usize),
            })
            .collect()
    })
}

/// Set of graph nodes. A failure is recorded for nearly every step, so the
/// expected names are collected only once the parse is over.
#[derive(Clone, Copy, Default)]
struct Ids([u64; 8]);

impl Ids {
    fn insert(&mut self, id: usize) {
        self.0[id / 64] |= 1 << (id % 64);
    }

    fn iter(self) -> impl Iterator<Item = usize> {
        (0..nodes().len()).filter(move |id| (self.0[id / 64] >> (id % 64)) & 1 == 1)
    }
}

#[derive(Clone, Copy, Default)]
struct Failure {
    at: usize,
    depth: usize,
    deepest: usize,
    failed: Ids,
    /// Innermost active terminals of those failures.
    terminals: Ids,
}

impl Failure {
    fn expected(&self) -> BTreeSet<String> {
        let mut expected = BTreeSet::new();
        for id in self.failed.iter() {
            let mut hints = BTreeSet::new();
            Replay::hints(id, 0, &mut hints);
            if hints.is_empty() {
                hints.insert(nodes()[id].name.clone());
            }
            expected.extend(hints);
        }
        for id in self.terminals.iter() {
            expected.extend(nodes()[id].hints.iter().cloned());
        }
        expected
    }
}

/// The parts of a successful derivation that the native frontend cannot supply.
#[derive(Clone, Copy)]
enum Mark {
    Grammar,
    /// Byte offset where a keyword ends inside an identifier run (`tokenA`).
    Break(usize),
}

struct Replay<'a> {
    source: &'a str,
    /// UBNFMapper's PARAMETERIZED_SYNTAX state; the base LSP parse has none.
    parameterized: &'a [super::mapper::Region],
    at: usize,
    stack: Vec<usize>,
    failure: Failure,
    marks: Vec<Mark>,
    /// Byte offset where the active parser frames would exceed the Java limit.
    limit: Option<usize>,
}

/// `ParseContext.MAX_PARSE_DEPTH`.
pub(super) const MAX_FRAMES: usize = 1024;

impl Replay<'_> {
    fn hints(id: usize, depth: usize, out: &mut BTreeSet<String>) {
        let node = &nodes()[id];
        out.extend(node.hints.iter().cloned());
        if !node.terminal && depth < 2 {
            for &child in &node.children {
                Self::hints(child, depth + 1, out);
            }
        }
    }

    fn failed(&mut self, id: usize) {
        if self.at < self.failure.at {
            return;
        }
        if self.at > self.failure.at {
            self.failure = Failure {
                at: self.at,
                ..Failure::default()
            };
        }
        if self.stack.len() > self.failure.depth {
            self.failure.depth = self.stack.len();
            self.failure.deepest = id;
        }
        self.failure.failed.insert(id);
        if let Some(&terminal) = self.stack.iter().rev().find(|&&i| nodes()[i].terminal) {
            self.failure.terminals.insert(terminal);
        }
    }

    /// None means that the active frames reached the Java limit. Never promote a
    /// partially replayed attempt to an exact diagnostic.
    fn run(&mut self, id: usize, invert: bool) -> Option<bool> {
        if self.stack.len() >= MAX_FRAMES {
            self.limit = Some(self.at);
            return None;
        }
        // Java の宣言振り分けはフレームを増やさない。
        if nodes()[id].kind == Kind::Declarations {
            // tokenized は規則を優先し、空白なしの旧 tokenA = ... も再現する。
            let rule_first = self.source[self.at..]
                .strip_prefix("token")
                .and_then(|rest| rest.chars().next())
                .is_some_and(text::word);
            let order = if rule_first { [1, 0] } else { [0, 1] };
            for index in order {
                if self.run(nodes()[id].children[index], invert)? {
                    return Some(true);
                }
            }
            return Some(false);
        }
        self.stack.push(id);
        let start = self.at;
        let marks = self.marks.len();
        let node = &nodes()[id];
        let success = match node.kind {
            Kind::Word => {
                let matches = self.source[self.at..].starts_with(&node.word);
                if matches ^ invert {
                    let end = self.source[self.at..]
                        .char_indices()
                        .nth(node.word.chars().count())
                        .map_or(self.source.len(), |(i, _)| self.at + i);
                    self.at = end;
                    let next = self.source[end..].chars().next();
                    if matches && node.word.ends_with(text::word) && next.is_some_and(text::word) {
                        self.marks.push(Mark::Break(end));
                    }
                    true
                } else {
                    false
                }
            }
            Kind::Character => {
                if let Some(c) = self.source[self.at..].chars().next().filter(|c| {
                    node.ranges
                        .iter()
                        .any(|&(lo, hi)| lo <= *c as u32 && *c as u32 <= hi)
                        ^ invert
                }) {
                    self.at += c.len_utf8();
                    true
                } else {
                    false
                }
            }
            Kind::Comment if !invert && block_comment(&self.source[start..]).is_some() => {
                self.at += block_comment(&self.source[start..]).unwrap_or_default();
                true
            }
            Kind::Chain | Kind::Comment => {
                let mut success = true;
                for &child in &node.children {
                    if !self.run(child, invert)? {
                        self.at = start;
                        success = false;
                        break;
                    }
                }
                success
            }
            Kind::Choice | Kind::Declarations => {
                let mut success = false;
                for &child in &node.children {
                    if self.run(child, invert)? {
                        success = true;
                        break;
                    }
                }
                success
            }
            Kind::Repeat => {
                let mut count = 0;
                while count < node.max {
                    if let Some(terminator) = node.terminator {
                        let before = self.at;
                        let kept = self.marks.len();
                        let stopped = self.run(terminator, false)?;
                        self.at = before;
                        self.marks.truncate(kept);
                        if stopped {
                            break;
                        }
                    }
                    let before = self.at;
                    if !self.run(node.children[0], invert)? {
                        break;
                    }
                    count += 1;
                    if self.at == before {
                        break;
                    }
                }
                if count < node.min {
                    self.at = start;
                    false
                } else {
                    true
                }
            }
            Kind::Zero => {
                let matched = self.run(node.children[0], invert)?;
                self.at = start;
                !matched
            }
            Kind::Not => {
                let before = self.failure;
                let matches = self.run(node.children[0], invert)?;
                self.at = start;
                if !matches {
                    self.failure = before;
                }
                !matches
            }
            Kind::Invert => self.run(node.children[0], !invert)?,
            Kind::Wrapper => self.run(node.children[0], false)?,
            Kind::Look => {
                let matches = self.run(node.children[0], invert)?;
                self.at = start;
                matches
            }
            Kind::Adjacent => {
                if self.source[..start]
                    .chars()
                    .next_back()
                    .is_some_and(text::word)
                    && self.source[start..].starts_with('(')
                {
                    self.at += 1;
                    true
                } else {
                    false
                }
            }
            // Base LSP doParse creates a fresh ParseContext without the mapper's
            // PARAMETERIZED_SYNTAX state. Calls therefore remain a reference plus
            // a group, even when the file declares a parameterized rule.
            Kind::Parameterized => {
                let end = super::mapper::call_name(self.source, start, self.parameterized);
                self.at = end.unwrap_or(start);
                end.is_some()
            }
            Kind::Lexical => {
                if let Some(end) = super::lexical::end(self.source, self.at).filter(|_| !invert) {
                    self.at = end;
                    true
                } else {
                    false
                }
            }
        };
        if !success {
            self.failed(id);
        } else if node.name == "GrammarDeclParser" {
            self.marks.push(Mark::Grammar);
        }
        // A rolled back or look-ahead attempt is not part of the derivation.
        if !success || matches!(node.kind, Kind::Zero | Kind::Not | Kind::Look) {
            self.marks.truncate(marks);
        }
        self.stack.pop();
        Some(success)
    }
}

/// Byte length of a closed block comment, which `UBNFParsers.BlockCommentParser` takes as one token.
pub(super) fn block_comment(source: &str) -> Option<usize> {
    let end = source.strip_prefix("/*")?.find("*/")?;
    Some(end + 4)
}

impl<'a> Replay<'a> {
    fn new(source: &'a str, parameterized: &'a [super::mapper::Region]) -> Self {
        Self {
            source,
            parameterized,
            at: 0,
            stack: vec![],
            failure: Failure::default(),
            marks: vec![],
            limit: None,
        }
    }

    fn abandoned(&self) -> usize {
        self.limit.expect("the graph has only known parser kinds")
    }
}

/// The root parse of UBNFMapper, which must consume the whole input.
pub(super) struct Recognition {
    pub success: bool,
    /// Byte offset after the successful prefix, zero when the root failed.
    pub consumed: usize,
    pub grammars: usize,
    /// Byte offsets of keyword ends that fall inside an identifier run.
    pub breaks: Vec<usize>,
}

/// The error is the byte offset at which Java stops for too many parser frames.
pub(super) fn recognize(
    source: &str,
    parameterized: &[super::mapper::Region],
) -> Result<Recognition, usize> {
    let mut r = Replay::new(source, parameterized);
    let success = r.run(0, false).ok_or_else(|| r.abandoned())?;
    let mut result = Recognition {
        success,
        consumed: if success { r.at } else { 0 },
        grammars: 0,
        breaks: vec![],
    };
    for mark in r.marks {
        match mark {
            Mark::Grammar => result.grammars += 1,
            Mark::Break(at) => result.breaks.push(at),
        }
    }
    Ok(result)
}

/// The base LSP parse. The error is the frame limit of [`recognize`].
pub(super) fn replay(source: &str) -> Result<super::Replay, usize> {
    let mut r = Replay::new(source, &[]);
    let success = r.run(0, false).ok_or_else(|| r.abandoned())?;
    let consumed = if success { r.at } else { 0 };
    let complete = success && consumed == source.len();
    let expected = r.failure.expected();
    let expected = expected
        .iter()
        .filter(|s| !s.trim().is_empty())
        .take(20)
        .collect::<Vec<_>>();
    let root_diagnostic = (!complete).then(|| {
        diagnostic(
            source,
            r.failure.at.max(consumed),
            consumed,
            &expected,
            &nodes()[r.failure.deepest].name,
        )
    });
    Ok(super::Replay {
        consumed: source[..consumed].encode_utf16().count(),
        complete,
        root_diagnostic,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_resource_boundary() {
        std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let source = format!("grammar Deep {{ @root Start ::= {}", "(".repeat(200));
                assert!(replay(&source).is_err());
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn root_and_header_oracles() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../../spec-corpus/ubnf-authoring-lsp/syntax-status.json"
        ))
        .unwrap();
        for section in ["rootFailures", "headerFailures", "bodyFailures"] {
            for case in fixture[section].as_array().unwrap() {
                let source = case["source"].as_str().unwrap();
                {
                    let actual = replay(source).unwrap_or_else(|at| panic!("frame limit at {at}"));
                    assert_eq!(
                        actual.root_diagnostic.as_ref(),
                        case["diagnostics"].as_array().unwrap().first(),
                        "{}",
                        case["id"]
                    );
                }
            }
        }
    }
}
