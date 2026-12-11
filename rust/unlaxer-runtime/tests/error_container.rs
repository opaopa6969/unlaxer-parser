//! #854: Java `ErrorMessageParser` against `conformance/error-container/cases.tsv`, which Java's
//! `ErrorContainerParityTest` measures. The failing expected hint is `Expr::Error(message)`.
//! The succeeding empty container is ported as a parser that succeeds without input and
//! returns a zero-width capture named by its message at the consumed cursor; Java's
//! `getRangedContents` by parser class becomes a filter over the final captures.
use unlaxer_runtime::{
    token::TokenKind, Capture, Diagnostics, Expr, ParseContext, ParseMatch, ParseOptions,
    ParseResult, Parser, Span,
};

const HINT: &str = "digit";

fn unescape(text: &str) -> String {
    text.replace("\\r", "\r").replace("\\n", "\n")
}

/// Java `new ErrorMessageParser(message)`: an empty token at the consumed cursor.
struct Container(&'static str);

impl Parser for Container {
    fn parse(&self, context: &mut ParseContext<'_>) -> ParseResult {
        let at = context.position();
        let span = Span { start: at, end: at };
        Ok(ParseMatch {
            span,
            nodes: vec![],
            captures: vec![Capture {
                name: self.0,
                span,
                nodes: vec![],
            }],
        })
    }
    fn parse_classic(&self, context: &mut ParseContext<'_>) -> ParseResult {
        self.parse(context)
    }
}

/// A grammar shape: an `Expr` tree whose containers are custom parsers.
enum Shape {
    Expr(Expr),
    Sequence(Vec<Shape>),
    Choice(Vec<Shape>),
    Container(&'static str),
}

impl Parser for Shape {
    fn parse(&self, context: &mut ParseContext<'_>) -> ParseResult {
        match self {
            Shape::Expr(expression) => context.parse(expression),
            Shape::Container(message) => context.parse(&Container(message)),
            Shape::Sequence(elements) => context.transaction(|context| {
                let reset = context.reset_matched_with_consumed();
                context.set_reset_matched_with_consumed(false);
                let start = context.position();
                let mut captures = vec![];
                let mut result = Ok(());
                for element in elements {
                    match context.parse(element) {
                        Ok(found) => captures.extend(found.captures),
                        Err(error) => {
                            result = Err(error);
                            break;
                        }
                    }
                }
                context.set_reset_matched_with_consumed(reset);
                result.map(|()| ParseMatch {
                    span: Span {
                        start,
                        end: context.position(),
                    },
                    nodes: vec![],
                    captures,
                })
            }),
            Shape::Choice(alternatives) => {
                let mut last = None;
                for alternative in alternatives {
                    match context.parse(alternative) {
                        Ok(found) => return Ok(found),
                        Err(error) => last = Some(error),
                    }
                }
                Err(last.unwrap())
            }
        }
    }
    fn parse_classic(&self, context: &mut ParseContext<'_>) -> ParseResult {
        self.parse(context)
    }
}

fn word(text: &'static str) -> Shape {
    Shape::Expr(Expr::literal(text))
}

fn shape(name: &str) -> Shape {
    match name {
        "hint_choice" => Shape::Sequence(vec![
            Shape::Expr(Expr::literal("a").optional()),
            Shape::Expr(Expr::choice([Expr::literal("b"), Expr::Error(HINT)])),
        ]),
        "hint_only" => Shape::Expr(Expr::Error(HINT)),
        "hint_after_optional" => Shape::Expr(Expr::sequence([
            Expr::literal("a").optional(),
            Expr::Error(HINT),
        ])),
        "container" => Shape::Sequence(vec![
            word("a"),
            Shape::Container("missing b"),
            Shape::Expr(Expr::literal("b").optional()),
        ]),
        "container_choice" => Shape::Choice(vec![word("x"), Shape::Container("fallback")]),
        "container_rolled_back" => Shape::Choice(vec![
            Shape::Sequence(vec![Shape::Container("first"), word("q")]),
            Shape::Sequence(vec![word("😀"), Shape::Container("second")]),
        ]),
        other => panic!("unknown shape {other}"),
    }
}

#[test]
fn rust_error_containers_match_the_java_table() {
    let options = ParseOptions::default().with_diagnostics(Diagnostics::Detailed);
    let messages = ["missing b", "fallback", "first", "second"];
    let mut rows = 0;
    for row in include_str!("../../../conformance/error-container/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let parser = shape(columns[0]);
        let input = unescape(columns[1]);
        let mut actual = vec![];
        for kind in [TokenKind::Consumed, TokenKind::MatchOnly] {
            let mut context = ParseContext::with_options(&input, options);
            match context.parse_with_token_mode(&parser, kind, false) {
                Ok(found) => {
                    actual.push(format!(
                        "{}:{}",
                        context.position(),
                        context.matched_position()
                    ));
                    let containers: Vec<String> = found
                        .captures
                        .iter()
                        .filter(|capture| messages.contains(&capture.name))
                        .map(|capture| {
                            format!(
                                "{}:{}:{}",
                                capture.span.start, capture.span.end, capture.name
                            )
                        })
                        .collect();
                    actual.push(if containers.is_empty() {
                        "-".to_owned()
                    } else {
                        containers.join(",")
                    });
                }
                Err(_) => {
                    let failure = context.failure();
                    let hinted = failure.expected.iter().any(|expected| expected == HINT);
                    actual.push("x".to_owned());
                    actual.push(format!(
                        "{}{}",
                        failure.offset,
                        if hinted { "+hint" } else { "" }
                    ));
                }
            }
        }
        assert_eq!(actual, columns[2..], "{row}");
        rows += 1;
    }
    assert_eq!(rows, 6 * 10);
}
