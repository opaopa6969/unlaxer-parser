//! #847: recorded Choice / NonOrdered selections and their re-run, against the shared corpus
//! `conformance/selected-choice/cases.tsv` that Java's `SelectedChoiceParityTest` also runs
//! with `ChoiceCommitAction` / `MatchedChoiceParser` and `NonOrderedCommitAction` /
//! `MatchedNonOrderedParser`.
use unlaxer_runtime::{
    token::TokenKind, Diagnostics, Expr, Memoization, ParseContext, ParseOptions, ParseResult,
};

fn choice_alternatives() -> [Expr; 4] {
    [
        Expr::Literal("ab"),
        Expr::Literal("a"),
        Expr::Literal("😀"),
        Expr::Literal("\r\n"),
    ]
}

fn order_children() -> [Expr; 3] {
    [Expr::Literal("a"), Expr::Literal("b"), Expr::Literal("😀")]
}

fn record_choice(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_recorded_choice("kind", &choice_alternatives())
}

fn matched_choice(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_matched_choice("kind", &choice_alternatives())
}

fn record_order(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_recorded_non_ordered("set", &order_children())
}

fn matched_order(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_matched_order("set", &order_children())
}

/// The grammar of a corpus shape and, for `retry`, the parse that fails first.
fn shape(kind: &str, shape: &str) -> (Option<Expr>, Expr) {
    let (record, matched) = if kind == "choice" {
        (Expr::Custom(record_choice), Expr::Custom(matched_choice))
    } else {
        (Expr::Custom(record_order), Expr::Custom(matched_order))
    };
    match shape {
        "replay" => (None, Expr::sequence([record, matched])),
        "twice" => (None, Expr::sequence([record.clone(), record, matched])),
        "loser" => (
            None,
            Expr::choice([Expr::sequence([record, Expr::Literal("!")]), matched]),
        ),
        "ahead" => (None, Expr::sequence([record.ahead(), matched])),
        "none" => (None, matched),
        "retry" => (Some(Expr::sequence([record, Expr::Literal("!")])), matched),
        other => panic!("unknown shape {other}"),
    }
}

fn selection(context: &ParseContext<'_>, kind: &str) -> String {
    if kind == "choice" {
        context
            .selected_choice("kind")
            .map_or("-".to_owned(), |index| index.to_string())
    } else {
        context
            .selected_order("set")
            .map_or("-".to_owned(), |order| {
                order
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            })
    }
}

#[derive(Clone, Copy, Debug)]
enum Entry {
    Context,
    Classic(TokenKind),
}

#[test]
fn selected_choice_and_order_follow_the_shared_corpus() {
    let mut rows = 0;
    for row in include_str!("../../../conformance/selected-choice/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let input = columns[2].replace("\\r", "\r").replace("\\n", "\n");
        let (first, grammar) = shape(columns[0], columns[1]);
        for entry in [
            Entry::Context,
            Entry::Classic(TokenKind::Consumed),
            Entry::Classic(TokenKind::MatchOnly),
        ] {
            for memoization in [Memoization::Off, Memoization::SafeFailures] {
                for diagnostics in [Diagnostics::Detailed, Diagnostics::DetailedOnFailure] {
                    let label = format!("{row} {entry:?} {memoization:?} {diagnostics:?}");
                    let options =
                        ParseOptions::with_memoization(memoization).with_diagnostics(diagnostics);
                    let mut context = ParseContext::with_options(&input, options);
                    let parse = |context: &mut ParseContext<'_>, expr: &Expr| match entry {
                        Entry::Context => context.parse(expr).is_ok(),
                        Entry::Classic(kind) => {
                            context.parse_with_token_mode(expr, kind, false).is_ok()
                        }
                    };
                    if let Some(first) = &first {
                        assert!(!parse(&mut context, first), "{label}");
                    }
                    let accepted = parse(&mut context, &grammar);
                    assert_eq!(accepted, columns[3] == "ok", "{label}");
                    let expected: usize = columns[4].parse().unwrap();
                    let (consumed, matched) = (context.position(), context.matched_position());
                    match entry {
                        Entry::Classic(TokenKind::MatchOnly) => {
                            assert_eq!((consumed, matched), (0, expected), "{label}")
                        }
                        _ => assert_eq!(consumed, expected, "{label}"),
                    }
                    assert_eq!(selection(&context, columns[0]), columns[5], "{label}");
                    rows += 1;
                }
            }
        }
    }
    assert_eq!(rows, 30 * 3 * 2 * 2);
}

/// A selection is replaced by a later one and rolled back with the transaction that made it.
#[test]
fn selections_are_transactional_and_keyed_by_id() {
    let mut context = ParseContext::new("aab");
    context
        .transaction(|context| {
            context.parse(&Expr::Custom(record_choice))?;
            assert_eq!(context.selected_choice("kind"), Some(1));
            context.parse(&Expr::Literal("!"))
        })
        .unwrap_err();
    assert_eq!(context.selected_choice("kind"), None);
    assert_eq!(context.selected_order("kind"), None);
    context.parse(&Expr::Custom(record_choice)).unwrap();
    assert_eq!(context.selected_choice("kind"), Some(1));
    assert_eq!(context.selected_choice("other"), None);
    // The same ID holds one selection; an order is not a choice.
    assert_eq!(context.selected_order("kind"), None);
}
