use unlaxer_runtime::token::TokenKind;
use unlaxer_runtime::{
    share_grammar, Diagnostics, Expr, Memoization, ParseContext, ParseError, ParseMatch,
    ParseOptions, ParseResult, Rule, Span,
};

#[derive(Clone, Copy)]
struct Case {
    id: &'static str,
    success: bool,
    warm: usize,
    retry: usize,
    resource: bool,
    accepted: bool,
    hits: usize,
    enabled: bool,
    classic: bool,
}
fn wrappers(mut child: Expr, depth: usize) -> Expr {
    for _ in 0..depth {
        child = child.optional();
    }
    child
}
fn parse_case(context: &mut ParseContext<'_>, expression: &Expr, classic: bool) -> ParseResult {
    if classic {
        context.parse_with_token_mode(expression, TokenKind::Consumed, false)
    } else {
        context.parse(expression)
    }
}
fn driver(context: &mut ParseContext<'_>) -> ParseResult {
    let case = *context.state::<Case>("case").unwrap();
    let warm = wrappers(Expr::Rule(1), case.warm);
    let _: Result<(), ParseError> = context.transaction(|context| {
        assert_eq!(
            parse_case(context, &warm, case.classic).is_ok(),
            case.success || case.warm > 0,
            "{} warm",
            case.id
        );
        Err(ParseError {
            offset: 0,
            expected: vec![],
        })
    });
    assert_eq!((context.position(), context.matched_position()), (0, 0));
    let retry = wrappers(Expr::Rule(1), case.retry);
    let result = parse_case(context, &retry, case.classic);
    if case.resource {
        let failure = result.as_ref().unwrap_err();
        assert!(
            failure
                .expected
                .iter()
                .any(|text| text.contains("expression nesting")),
            "{}: {failure:?}",
            case.id
        );
        assert_eq!(
            &parse_case(context, &Expr::Rule(1), case.classic).unwrap_err(),
            failure
        );
        assert_eq!(failure.offset, 0);
    } else {
        assert_eq!(result.is_ok(), case.accepted, "{} retry", case.id);
    }
    let hits = if case.success {
        context.memoized_success_hits()
    } else {
        context.memoized_failure_hits()
    };
    assert_eq!(
        hits,
        if case.enabled { case.hits } else { 0 },
        "{} hits",
        case.id
    );
    assert_eq!((context.position(), context.matched_position()), (0, 0));
    // Root success cannot swallow a resource failure; the shared entry must keep it sticky.
    Ok(ParseMatch::empty(Span { start: 0, end: 0 }))
}
#[test]
fn warm_results_respect_resource_budget_and_keep_shallower_hits() {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let mut observations = 0;
            for classic in [false, true] {
                for row in include_str!("../../../conformance/memo-resource-depth/cases.tsv")
                    .lines()
                    .filter(|r| !r.starts_with('#') && !r.is_empty())
                {
                    let p: Vec<_> = row.split('\t').collect();
                    for memo in [Memoization::Off, Memoization::SafeFailures] {
                        for diagnostics in [
                            Diagnostics::Detailed,
                            Diagnostics::DetailedOnFailure,
                            Diagnostics::Auto,
                        ] {
                            let case = Case {
                                id: p[0],
                                success: p[1].parse().unwrap(),
                                warm: p[2].parse().unwrap(),
                                retry: p[3].parse().unwrap(),
                                resource: p[4].parse().unwrap(),
                                accepted: p[5].parse().unwrap(),
                                hits: p[6].parse().unwrap(),
                                enabled: memo == Memoization::SafeFailures,
                                classic,
                            };
                            let body = wrappers(Expr::literal("z"), 64).then(if case.success {
                                Expr::Eof
                            } else {
                                Expr::Lookahead {
                                    child: Box::new(Expr::Eof),
                                    positive: false,
                                }
                            });
                            let grammar = share_grammar(vec![
                                Rule {
                                    name: "driver",
                                    expression: Expr::Custom(driver),
                                },
                                Rule {
                                    name: "target",
                                    expression: body,
                                },
                            ]);
                            let mut context = ParseContext::with_options(
                                "",
                                ParseOptions {
                                    memoization: memo,
                                    diagnostics,
                                    ..ParseOptions::default()
                                },
                            );
                            context.set_state("case", case);
                            assert_eq!(
                                context.parse_shared_grammar(&grammar, 0, false).is_err(),
                                case.resource,
                                "{} root",
                                case.id
                            );
                            observations += 1;
                        }
                    }
                }
            }
            assert_eq!(observations, 144);
        })
        .unwrap()
        .join()
        .unwrap();
}

fn scopes(mut child: Expr, depth: usize) -> Expr {
    for _ in 0..depth {
        child = Expr::sequence([child]);
    }
    child
}

/// Warms the target (after `first`, when given), then retries it `wrappers` levels deeper.
fn sweep(
    memo: Memoization,
    diagnostics: Diagnostics,
    grammar: &[Rule],
    wrap: usize,
) -> (bool, usize) {
    #[derive(Clone, Copy)]
    struct Sweep(usize);
    fn driver(context: &mut ParseContext<'_>) -> ParseResult {
        let Sweep(wrap) = *context.state::<Sweep>("sweep").unwrap();
        for rule in [2, 1] {
            let _: Result<(), ParseError> = context.transaction(|context| {
                let _ = context.parse(&Expr::Rule(rule));
                Err(ParseError {
                    offset: 0,
                    expected: vec![],
                })
            });
        }
        let _ = context.parse(&wrappers(Expr::Rule(1), wrap));
        Ok(ParseMatch::empty(Span { start: 0, end: 0 }))
    }
    let mut rules = vec![Rule {
        name: "driver",
        expression: Expr::Custom(driver),
    }];
    rules.extend(grammar.iter().cloned());
    let grammar = share_grammar(rules);
    let options = ParseOptions {
        memoization: memo,
        diagnostics,
        ..ParseOptions::default()
    };
    let mut context = ParseContext::with_options("", options);
    context.set_state("sweep", Sweep(wrap));
    let resource = context.parse_shared_grammar(&grammar, 0, false).is_err();
    let hits = context.memoized_success_hits() + context.memoized_failure_hits();
    (resource, hits)
}

/// Across the limit, memoization never changes whether a retry runs out of nesting.
#[test]
fn deeper_retries_reuse_results_without_hiding_the_nesting_limit() {
    let deep = || wrappers(Expr::literal("z"), 64);
    let rule = |name, expression| Rule { name, expression };
    let grammars = [
        (
            "plain",
            vec![rule("target", deep()), rule("first", Expr::Eof)],
        ),
        // FIRST excludes the deep candidate where the walk still fits, not deeper.
        (
            "excluded",
            vec![
                rule(
                    "target",
                    Expr::choice([scopes(Expr::literal("z"), 64), Expr::Eof]),
                ),
                rule("first", Expr::Eof),
            ],
        ),
        // The target's own evaluation replays `first`, whose nesting it must inherit.
        (
            "inherited",
            vec![rule("target", Expr::Rule(2)), rule("first", deep())],
        ),
        // A shallow memoized rule after a deep element must not shrink the target's nesting.
        (
            "sibling",
            vec![
                rule("target", Expr::sequence([deep(), Expr::Rule(3)])),
                rule("first", Expr::Eof),
                rule("inner", Expr::Eof),
            ],
        ),
    ];
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            for (name, grammar) in &grammars {
                for diagnostics in [Diagnostics::Detailed, Diagnostics::DetailedOnFailure] {
                    let mut outcomes = [0, 0];
                    let mut deepest_hit = 0;
                    for wrap in 800..1024 {
                        let (off, _) = sweep(Memoization::Off, diagnostics, grammar, wrap);
                        let (on, hits) =
                            sweep(Memoization::SafeFailures, diagnostics, grammar, wrap);
                        assert_eq!(on, off, "{name} {diagnostics:?} {wrap}");
                        outcomes[usize::from(off)] += 1;
                        if !off && hits > 0 {
                            deepest_hit = wrap;
                        }
                    }
                    assert!(
                        outcomes.iter().all(|count| *count > 0),
                        "{name} {outcomes:?}"
                    );
                    assert!(deepest_hit > 800, "{name} {diagnostics:?} {deepest_hit}");
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

/// Work stays linear in the nesting, with and without a syntax error (#1188).
#[test]
fn nested_retries_one_level_deeper_do_not_multiply() {
    // P ::= Q 'x' | W ;  W ::= Q 'y' ;  Q ::= '(' P ')' | '1' : W retries Q one level deeper.
    let rule = |name, expression| Rule { name, expression };
    let grammar = share_grammar(vec![
        rule(
            "P",
            Expr::choice([
                Expr::sequence([Expr::Rule(2), Expr::literal("x")]),
                Expr::Rule(1),
            ]),
        ),
        rule("W", Expr::sequence([Expr::Rule(2), Expr::literal("y")])),
        rule(
            "Q",
            Expr::choice([
                Expr::sequence([Expr::literal("("), Expr::Rule(0), Expr::literal(")")]),
                Expr::literal("1"),
            ]),
        ),
    ]);
    let nesting = 40;
    for valid in [true, false] {
        let source = format!(
            "{}{}{}y",
            "(".repeat(nesting),
            if valid { "1" } else { "?" },
            "y)".repeat(nesting)
        );
        for diagnostics in [Diagnostics::Detailed, Diagnostics::DetailedOnFailure] {
            let options = ParseOptions {
                memoization: Memoization::SafeFailures,
                diagnostics,
                ..ParseOptions::default()
            };
            let mut context = ParseContext::with_options(&source, options);
            let parsed = context.parse_shared_grammar(&grammar, 0, false);
            assert_eq!(parsed.is_ok(), valid);
            let hits = context.memoized_success_hits() + context.memoized_failure_hits();
            // Refusing the deeper retry evaluates each level again for every level above it.
            assert!(
                hits > 0 && hits <= 4 * (nesting + 1),
                "{valid} {diagnostics:?} {hits}"
            );
            assert_eq!(context.failure_memo_budget_misses(), 0);
        }
    }
}
