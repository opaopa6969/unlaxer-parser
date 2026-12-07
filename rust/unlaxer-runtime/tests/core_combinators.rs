//! #853: `Expr` ports of Java's `Not` with arbitrary children, `EmptyParser` /
//! `EndOfSourceParser`, the constructed and lazy core combinators (Lazy* classes become the
//! same `Expr` built once), every `ChoicePredictor` factory, `Zero`, `Flatten`, every `Reverse`
//! constructor and the inverted `ParserWrapper`, against `conformance/core-combinators/cases.tsv`,
//! which Java's `CoreCombinatorParityTest` measures.
use unlaxer_runtime::recipes::{composite, elementary, posix};
use unlaxer_runtime::{token::TokenKind, Expr, ParseContext, ParseResult, Predictor};

fn unescape(text: &str) -> String {
    text.replace("\\r", "\r").replace("\\n", "\n")
}

fn word(text: &'static str) -> Expr {
    Expr::literal(text)
}

/// Java `Not(child)`: the child runs match-only with the inherited inversion; it consumes
/// nothing and keeps neither cursor.
fn not(child: Expr) -> Expr {
    child.java_not()
}

/// Java `Choice` of predictors and alternatives, in declaration order.
fn predictive() -> Expr {
    Expr::predictive_choice([
        (Predictor::Literal("x"), word("x")),
        (Predictor::Number, composite::number()),
        (Predictor::Identifier, composite::identifier()),
        (Predictor::Quoted('"'), composite::double_quoted()),
        (
            Predictor::OneOf(vec![Predictor::Literal("q"), Predictor::Number]),
            Expr::sequence([word("q"), posix::digit()]),
        ),
        (Predictor::Any, word("?")),
    ])
}

/// Java `ParserWrapper(child, kind, invert)` with a fixed kind or inversion: a custom parser
/// re-enters the child through `parse_with_token_mode`, which ignores the inherited arguments.
fn virtual_consumed(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_with_token_mode(&word("a"), TokenKind::VirtualConsumed, false)
}

fn virtual_match_only_inverted(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_with_token_mode(&word("a"), TokenKind::VirtualMatchOnly, true)
}

fn virtual_match_only(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_with_token_mode(&word("a"), TokenKind::VirtualMatchOnly, false)
}

fn shape(name: &str) -> Expr {
    match name {
        "not_word" => not(word("ab")),
        "named_not" => not(word("a")),
        "not_chain" => not(Expr::sequence([word("a"), word("b")])),
        "not_choice" => not(Expr::choice([word("a"), posix::digit()])),
        "not_repeat" => not(posix::digit().repeat_java(1, None)),
        "not_not" => not(not(word("a"))),
        "not_then_any" => Expr::sequence([not(word("x")), elementary::wild_card_character()]),
        "word_then_not" => Expr::sequence([word("a"), not(word("b"))]),
        "empty" => Expr::JavaEmpty,
        "eof" => Expr::Eof,
        "word_then_empty" => Expr::sequence([word("a"), Expr::JavaEmpty]),
        "word_then_eof" => Expr::sequence([word("a"), Expr::Eof]),
        "match_only_then_empty" => Expr::sequence([word("a").match_only(), Expr::JavaEmpty]),
        "empty_then_word" => Expr::sequence([Expr::JavaEmpty, word("a")]),
        "chain"
        | "lazy_chain"
        | "ordered"
        | "flatten_chain"
        | "reverse_list"
        | "reverse_named_parsers"
        | "reverse_varargs"
        | "reverse_named_varargs" => Expr::sequence([word("a"), word("b")]),
        "flatten_choice" => Expr::sequence([word("a"), word("b")]),
        "choice" | "lazy_choice" => Expr::choice([word("ab"), word("a")]),
        "longest" | "lazy_longest" => Expr::longest_choice([word("a"), word("ab")]),
        "unique" | "lazy_unique" => Expr::unique_longest_choice([word("a"), word("ab")]),
        "unique_tie" => Expr::unique_longest_choice([word("a"), posix::alphabet()]),
        "predictive" | "lazy_predictive" => predictive(),
        "zero" | "lazy_zero" => posix::digit().zero_match(),
        // Java `ParserWrapper(child, consumed, true)` ignores the inherited kind and inversion.
        "wrapper_consumed_inverted" => word("a").invert_match().stop_invert().stop_consume(),
        "wrapper_virtual_consumed" => Expr::Custom(virtual_consumed),
        "wrapper_virtual_match_only_inverted" => Expr::Custom(virtual_match_only_inverted),
        "chain_wrapper_match_only" => Expr::sequence([Expr::Custom(virtual_match_only), word("a")]),
        other => panic!("unknown shape {other}"),
    }
}

#[test]
fn rust_core_combinators_match_the_java_table() {
    let kinds = [
        TokenKind::Consumed,
        TokenKind::MatchOnly,
        TokenKind::VirtualConsumed,
        TokenKind::VirtualMatchOnly,
    ];
    let mut rows = 0;
    let mut mismatches = vec![];
    for row in include_str!("../../../conformance/core-combinators/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let expression = shape(columns[0]);
        let input = unescape(columns[1]);
        let mut actual = vec![];
        for invert in [false, true] {
            for kind in kinds {
                let mut context = ParseContext::new(&input);
                actual.push(
                    match context.parse_with_token_mode(&expression, kind, invert) {
                        Ok(_) => format!("{}:{}", context.position(), context.matched_position()),
                        Err(_) => "x".to_owned(),
                    },
                );
            }
        }
        if actual != columns[2..] {
            mismatches.push(format!("{row}\n  rust: {}", actual.join("\t")));
        }
        rows += 1;
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    assert_eq!(rows, 38 * 12);
}
