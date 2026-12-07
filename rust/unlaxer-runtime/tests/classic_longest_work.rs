//! #1030: Classic token-mode longest choices re-run the winner like Java (#1029) and
//! share the per-choice, per-offset attempt limit with the same corpus and outcomes.
use std::num::NonZeroU32;
use unlaxer_runtime::{
    share_grammar, token::TokenKind, Diagnostics, Expr, Memoization, ParseContext, ParseOptions,
    Rule,
};

fn build(shape: &str, depth: usize) -> Expr {
    let fallback = shape.starts_with("fallback");
    let terminal = if fallback { "x" } else { "😀文" };
    let sibling = if fallback { "x" } else { "😀" };
    let root_sibling = if shape == "winner" {
        sibling
    } else {
        "😀文"
    };
    let (mut child, level) = if shape == "fallback-empty" {
        (Expr::longest_choice([]), 2)
    } else {
        (Expr::Literal(terminal), 1)
    };
    for _ in level..depth {
        child = Expr::longest_choice([child, Expr::Literal(sibling)]);
    }
    Expr::longest_choice([child, Expr::literal(root_sibling)])
}

#[derive(Clone, Copy, Debug)]
enum Entry {
    Mode(TokenKind),
    SharedGrammar,
}

fn run(
    entry: Entry,
    expression: &Expr,
    input: &str,
    options: ParseOptions,
) -> (Result<(), Vec<String>>, usize, usize, usize) {
    let mut context = ParseContext::with_options(input, options);
    let result = match entry {
        Entry::Mode(kind) => context
            .parse_with_token_mode(expression, kind, false)
            .map(|_| ()),
        Entry::SharedGrammar => {
            // StopInvert is transparent here but selects the Classic token mode.
            let grammar = share_grammar(vec![Rule {
                name: "Root",
                expression: expression.clone().stop_invert(),
            }]);
            context.parse_shared_grammar(&grammar, 0, false).map(|_| ())
        }
    };
    let offset = result
        .as_ref()
        .err()
        .map_or(usize::MAX, |error| error.offset);
    (
        result.map_err(|error| error.expected),
        offset,
        context.position(),
        context.matched_position(),
    )
}

const ENTRIES: [Entry; 5] = [
    Entry::Mode(TokenKind::Consumed),
    Entry::Mode(TokenKind::MatchOnly),
    Entry::Mode(TokenKind::VirtualConsumed),
    Entry::Mode(TokenKind::VirtualMatchOnly),
    Entry::SharedGrammar,
];

const SHARED_GRAMMAR_MAX_DEPTH: usize = 1021;

fn check_rows(includes_depth: impl Fn(usize) -> bool) {
    for row in include_str!("../../../conformance/nested-longest-choice/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let depth: usize = columns[1].parse().unwrap();
        if !includes_depth(depth) {
            continue;
        }
        let expression = build(columns[0], depth);
        for entry in ENTRIES {
            for diagnostics in [Diagnostics::Detailed, Diagnostics::DetailedOnFailure] {
                for memoization in [Memoization::Off, Memoization::SafeFailures] {
                    let options =
                        ParseOptions::with_memoization(memoization).with_diagnostics(diagnostics);
                    let label = format!("{row} {entry:?} {diagnostics:?} {memoization:?}");
                    let (result, offset, position, matched) =
                        run(entry, &expression, columns[2], options);
                    // The Java column is the Classic contract: replaying winners is exponential
                    // until the per-offset attempt limit, and the depth limit is unchanged.
                    // The shared-grammar entry also spends rule and StopInvert frames on the
                    // 1024 expression-nesting budget, so it reaches the depth limit from 1022.
                    let outcome = match entry {
                        Entry::SharedGrammar if depth > SHARED_GRAMMAR_MAX_DEPTH => "depth",
                        _ => columns[3],
                    };
                    match outcome {
                        "ok" => {
                            result.unwrap_or_else(|error| panic!("{label}: {error:?}"));
                            let matched_end: usize = columns[6].parse().unwrap();
                            assert_eq!(matched, matched_end, "{label}");
                            let consumes = matches!(
                                entry,
                                Entry::SharedGrammar
                                    | Entry::Mode(TokenKind::Consumed)
                                    | Entry::Mode(TokenKind::VirtualConsumed)
                            );
                            let consumed_end: usize = columns[5].parse().unwrap();
                            assert_eq!(
                                position,
                                if consumes { consumed_end } else { 0 },
                                "{label}"
                            );
                        }
                        "work" => {
                            assert_eq!(
                                result,
                                Err(vec!["longest-choice attempts within 1048576".to_owned()]),
                                "{label}"
                            );
                            assert_eq!((offset, position, matched), (0, 0, 0), "{label}");
                        }
                        "depth" => {
                            let expected = result.expect_err(&label);
                            assert!(
                                !expected
                                    .iter()
                                    .any(|text| text.starts_with("longest-choice")),
                                "{label}: {expected:?}"
                            );
                            assert_eq!((offset, position, matched), (0, 0, 0), "{label}");
                        }
                        other => panic!("unknown outcome: {other}"),
                    }
                }
            }
        }
    }
}

#[test]
fn classic_entries_follow_the_java_nested_choice_cases() {
    check_rows(|depth| depth <= 20);
}

#[test]
fn classic_entries_preserve_the_nested_choice_depth_boundary() {
    // Release Classic frames fit the 2 MiB default for 1024 levels; unoptimized frames did
    // not before #1030 either, so debug builds get headroom without changing the contract.
    let stack = if cfg!(debug_assertions) { 32 } else { 2 } * 1024 * 1024;
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(|| {
            check_rows(|depth| depth > 20);
            let options = ParseOptions::default();
            for (depth, accepted) in [
                (SHARED_GRAMMAR_MAX_DEPTH, true),
                (SHARED_GRAMMAR_MAX_DEPTH + 1, false),
            ] {
                let (result, offset, ..) = run(
                    Entry::SharedGrammar,
                    &build("fallback", depth),
                    "😀文",
                    options,
                );
                if accepted {
                    assert_eq!(result, Ok(()), "{depth}");
                } else {
                    assert_eq!(
                        result,
                        Err(vec!["expression nesting below 1024".to_owned()]),
                        "{depth}"
                    );
                    assert_eq!(offset, 0);
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn classic_budget_is_per_choice_and_start_offset_not_per_document() {
    let limit = |value| {
        ParseOptions::default().with_longest_choice_attempt_limit(NonZeroU32::new(value).unwrap())
    };
    let each = Expr::longest_choice([Expr::Literal("😀"), Expr::Literal("文")]);
    let document = each.clone().one_or_more();
    let input = "😀".repeat(40);
    for entry in ENTRIES {
        // A match-only repetition makes no consumed progress, so only consuming entries repeat.
        if !matches!(
            entry,
            Entry::Mode(TokenKind::MatchOnly | TokenKind::VirtualMatchOnly)
        ) {
            let (result, _, _, matched) = run(entry, &document, &input, limit(3));
            assert_eq!(result, Ok(()), "{entry:?}");
            assert_eq!(matched, 40, "{entry:?}");
        }
        // The inner choice is entered by the trial and by the winner replay at offset 0: 6 > 3.
        let nested = Expr::longest_choice([each.clone(), Expr::Literal("x")]);
        let (result, offset, position, matched) = run(entry, &nested, "😀", limit(3));
        assert_eq!(
            result,
            Err(vec!["longest-choice attempts within 3".to_owned()]),
            "{entry:?}"
        );
        assert_eq!((offset, position, matched), (0, 0, 0), "{entry:?}");
        let (result, _, _, matched) = run(entry, &nested, "😀", limit(6));
        assert_eq!(result, Ok(()), "{entry:?}");
        assert_eq!(matched, 1, "{entry:?}");
    }
}

#[test]
fn full_input_entries_are_not_charged() {
    let nested = Expr::longest_choice([
        Expr::longest_choice([Expr::Literal("😀"), Expr::Literal("文")]),
        Expr::Literal("x"),
    ]);
    let options =
        ParseOptions::default().with_longest_choice_attempt_limit(NonZeroU32::new(1).unwrap());
    let mut context = ParseContext::with_options("😀", options);
    assert!(context.parse(&nested).is_ok());
    assert_eq!(context.position(), 1);
}

thread_local! {
    static CALLBACKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn counted(context: &mut ParseContext<'_>) -> unlaxer_runtime::ParseResult {
    CALLBACKS.with(|calls| calls.set(calls.get() + 1));
    context.parse(&Expr::Literal("😀文"))
}

/// Same shape and numbers as Java's `chargesWinnerReplayBeforeCallbackAndRestoresRegisteredState`.
#[test]
fn classic_charges_the_winner_replay_before_its_callback() {
    let choice = Expr::longest_choice([Expr::Custom(counted), Expr::Literal("😀")]);
    for (limit, accepted) in [(2, false), (3, true)] {
        CALLBACKS.with(|calls| calls.set(0));
        let options = ParseOptions::default()
            .with_diagnostics(Diagnostics::Detailed)
            .with_longest_choice_attempt_limit(NonZeroU32::new(limit).unwrap());
        let mut context = ParseContext::with_options("!😀文😀文", options);
        context
            .parse_with_token_mode(&Expr::Literal("!"), TokenKind::Consumed, false)
            .unwrap();
        let first = context.parse_with_token_mode(&choice, TokenKind::Consumed, false);
        if accepted {
            first.unwrap();
            context
                .parse_with_token_mode(&choice, TokenKind::Consumed, false)
                .unwrap();
            assert_eq!(CALLBACKS.with(|calls| calls.get()), 4);
            assert_eq!(context.position(), 5);
        } else {
            let error = first.unwrap_err();
            assert_eq!(error.expected, ["longest-choice attempts within 2"]);
            assert_eq!(error.offset, 1);
            assert_eq!(CALLBACKS.with(|calls| calls.get()), 1);
            assert_eq!((context.position(), context.matched_position()), (1, 1));
        }
    }
}
