//! #850: `unlaxer_runtime::suggest` against `conformance/suggest/`, which Java's
//! `SuggestParityTest` measures with `SuggestableParser` and `SuggestsCollectorParser`.
use std::cell::RefCell;
use unlaxer_runtime::suggest::{Alternative, Suggest, Suggestable, Suggestion};
use unlaxer_runtime::{
    token::TokenKind, Expr, ParseContext, ParseError, ParseMatch, ParseResult, Parser, Span,
};

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next().unwrap() {
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            '\\' => out.push('\\'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            other => panic!("escape {other}"),
        }
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn suggestable(id: &str) -> Suggestable {
    match id {
        "sin" => Suggestable::new("sin", true, &["sin"]),
        "cos" => Suggestable::new("cos", true, &["cos"]),
        "sqrt" => Suggestable::new("sqrt", true, &["sqrt"]),
        "exact" => Suggestable::new("exact", false, &["abc", "abd", "x😀", "ab"]),
        "folded" => Suggestable::new("folded", true, &["k", "straße", "𐐀x", "ſt"]),
        other => panic!("unknown suggestable {other}"),
    }
}

fn rows(table: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    table
        .lines()
        .filter(|row| !row.starts_with('#'))
        .map(|row| row.split('\t').collect())
}

#[test]
fn recognition_matches_the_java_table() {
    let kinds = [
        TokenKind::Consumed,
        TokenKind::MatchOnly,
        TokenKind::VirtualConsumed,
        TokenKind::VirtualMatchOnly,
    ];
    let mut count = 0;
    for columns in rows(include_str!("../../../conformance/suggest/recognize.tsv")) {
        let parser = suggestable(columns[0]);
        let input = unescape(columns[1]);
        let mut actual = vec![];
        for invert in [false, true] {
            for kind in kinds {
                let mut context = ParseContext::new(&input);
                actual.push(match context.parse_with_token_mode(&parser, kind, invert) {
                    Ok(_) => format!(
                        "succeeded@{}:{}",
                        context.position(),
                        context.matched_position()
                    ),
                    Err(_) => "x".to_owned(),
                });
            }
        }
        assert_eq!(actual, columns[2..], "{columns:?}");
        count += 1;
    }
    assert_eq!(count, 5 * 26);
}

#[test]
fn suggests_match_the_java_table() {
    let mut count = 0;
    for columns in rows(include_str!("../../../conformance/suggest/suggests.tsv")) {
        let parser = suggestable(columns[0]);
        let actual = match parser.suggests(&unescape(columns[1])) {
            Some(Suggest {
                suggested_by,
                words,
            }) => {
                assert_eq!(suggested_by, parser.id);
                escape(&words.join("|"))
            }
            None => "-".to_owned(),
        };
        assert_eq!(actual, columns[2], "{columns:?}");
        count += 1;
    }
    assert_eq!(count, 5 * 27);
}

/// A port of the Java grammar shapes: `Chain` stops at a stopped child and succeeds with what
/// it consumed, `Occurs` ends without counting a stopped round, and `Choice` passes the stop up.
enum Node {
    Expr(Expr),
    Suggesting(Vec<Alt>),
    Chain(Vec<Node>),
    Repeat(usize, Box<Node>),
    Choice(Vec<Node>),
}

enum Alt {
    Expr(Expr),
    Suggestable(Suggestable),
    Collector,
}

/// A collector that reached the final tree: its cursor and its suggestions.
type Collected = Vec<(usize, Vec<Suggest>)>;

struct Outcome {
    stopped: bool,
    collected: Collected,
}

fn run(node: &Node, context: &mut ParseContext<'_>) -> Result<Outcome, ParseError> {
    match node {
        Node::Expr(expression) => context.parse(expression).map(|_| Outcome {
            stopped: false,
            collected: vec![],
        }),
        Node::Suggesting(alternatives) => {
            let alternatives: Vec<Alternative<'_>> = alternatives
                .iter()
                .map(|alternative| match alternative {
                    Alt::Expr(expression) => Alternative::Parser(expression),
                    Alt::Suggestable(suggestable) => Alternative::Suggestable(suggestable),
                    Alt::Collector => Alternative::Collector,
                })
                .collect();
            Ok(match context.parse_suggesting_choice(&alternatives)? {
                Suggestion::Matched(_) => Outcome {
                    stopped: false,
                    collected: vec![],
                },
                Suggestion::Stopped { span, suggests } => Outcome {
                    stopped: true,
                    collected: vec![(span.start, suggests)],
                },
            })
        }
        // Java's Chain keeps the matched cursor for its children (#861).
        Node::Chain(elements) => context.transaction(|context| {
            let reset = context.reset_matched_with_consumed();
            context.set_reset_matched_with_consumed(false);
            let mut collected = vec![];
            let mut result = Ok(());
            for element in elements {
                match run(element, context) {
                    Ok(outcome) => {
                        collected.extend(outcome.collected);
                        if outcome.stopped {
                            break;
                        }
                    }
                    Err(error) => {
                        result = Err(error);
                        break;
                    }
                }
            }
            context.set_reset_matched_with_consumed(reset);
            result.map(|()| Outcome {
                stopped: false,
                collected,
            })
        }),
        Node::Repeat(min, child) => context.transaction(|context| {
            let mut collected = vec![];
            let mut count = 0;
            loop {
                let start = (context.position(), context.matched_position());
                match context.transaction(|context| run(child, context)) {
                    Ok(outcome) => {
                        collected.extend(outcome.collected);
                        if outcome.stopped {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                count += 1;
                if start == (context.position(), context.matched_position()) {
                    break;
                }
            }
            if count < *min {
                return Err(context.error("repetition"));
            }
            Ok(Outcome {
                stopped: false,
                collected,
            })
        }),
        Node::Choice(alternatives) => {
            let mut last = None;
            for alternative in alternatives {
                match context.transaction(|context| run(alternative, context)) {
                    Ok(outcome) => return Ok(outcome),
                    Err(error) => last = Some(error),
                }
            }
            Err(last.unwrap())
        }
    }
}

fn functions() -> Node {
    Node::Suggesting(vec![
        Alt::Suggestable(suggestable("cos")),
        Alt::Suggestable(suggestable("sin")),
        Alt::Suggestable(suggestable("sqrt")),
        Alt::Collector,
    ])
}

fn sin_or_collector() -> Node {
    Node::Suggesting(vec![Alt::Suggestable(suggestable("sin")), Alt::Collector])
}

fn digit() -> Node {
    Node::Expr(unlaxer_runtime::recipes::posix::digit())
}

fn word(text: &'static str) -> Node {
    Node::Expr(Expr::literal(text))
}

fn shape(name: &str) -> Node {
    match name {
        "chain" => Node::Chain(vec![digit(), word("+"), functions()]),
        "chain_rest" => Node::Chain(vec![digit(), word("+"), functions(), word("-"), digit()]),
        "choice" => functions(),
        "one_or_more" => Node::Repeat(1, Box::new(sin_or_collector())),
        "zero_or_more" => Node::Repeat(0, Box::new(sin_or_collector())),
        "repeated_chain" => {
            Node::Repeat(1, Box::new(Node::Chain(vec![digit(), sin_or_collector()])))
        }
        "retry" => Node::Choice(vec![
            Node::Chain(vec![Node::Chain(vec![digit(), functions()]), word("-")]),
            Node::Chain(vec![digit(), word("s")]),
        ]),
        "mixed_siblings" => Node::Chain(vec![
            digit(),
            Node::Suggesting(vec![
                Alt::Expr(Expr::literal("q")),
                Alt::Suggestable(suggestable("sin")),
                Alt::Collector,
                Alt::Suggestable(suggestable("sqrt")),
            ]),
        ]),
        other => panic!("unknown shape {other}"),
    }
}

fn describe(collected: &Collected) -> String {
    if collected.is_empty() {
        return "-".to_owned();
    }
    let parts: Vec<String> = collected
        .iter()
        .map(|(at, suggests)| {
            let suggests: Vec<String> = suggests
                .iter()
                .map(|suggest| format!("{}={}", suggest.suggested_by, suggest.words.join("|")))
                .collect();
            format!("{at}[{}]", suggests.join(","))
        })
        .collect();
    escape(&parts.join(" "))
}

/// The Classic entry runs a [`Parser`]; the port keeps its outcome beside it.
struct Root<'n> {
    node: &'n Node,
    outcome: RefCell<Option<Outcome>>,
}

impl Parser for Root<'_> {
    fn parse(&self, context: &mut ParseContext<'_>) -> ParseResult {
        let start = context.position();
        let outcome = run(self.node, context)?;
        self.outcome.replace(Some(outcome));
        Ok(ParseMatch::empty(Span {
            start,
            end: context.position(),
        }))
    }
    fn parse_classic(&self, context: &mut ParseContext<'_>) -> ParseResult {
        self.parse(context)
    }
}

#[test]
fn collector_stops_match_the_java_table() {
    let mut count = 0;
    for columns in rows(include_str!("../../../conformance/suggest/stops.tsv")) {
        let node = shape(columns[0]);
        let input = unescape(columns[1]);
        let mut actual = vec![];
        for kind in [TokenKind::Consumed, TokenKind::MatchOnly] {
            let mut context = ParseContext::new(&input);
            let root = Root {
                node: &node,
                outcome: RefCell::new(None),
            };
            let result = context
                .parse_with_token_mode(&root, kind, false)
                .map(|_| root.outcome.take().unwrap());
            match result {
                Ok(outcome) => {
                    let status = if outcome.stopped {
                        "stopped"
                    } else {
                        "succeeded"
                    };
                    actual.push(format!(
                        "{status}@{}:{}",
                        context.position(),
                        context.matched_position()
                    ));
                    actual.push(describe(&outcome.collected));
                }
                Err(_) => {
                    actual.push("x".to_owned());
                    actual.push("-".to_owned());
                }
            }
        }
        assert_eq!(actual, columns[2..], "{columns:?}");
        count += 1;
    }
    assert_eq!(count, 8 * 21);
}
