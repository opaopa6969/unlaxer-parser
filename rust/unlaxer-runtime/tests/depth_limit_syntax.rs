//! A resource limit keeps the farthest syntax failure found before it (#1194).
use std::num::NonZeroU32;
use unlaxer_runtime::token::TokenKind;
use unlaxer_runtime::*;

const DIAGNOSTICS: [Diagnostics; 3] = [
    Diagnostics::Auto,
    Diagnostics::Detailed,
    Diagnostics::DetailedOnFailure,
];

fn on_standard_stack(operation: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(operation)
        .unwrap()
        .join()
        .unwrap();
}

fn all_options() -> Vec<ParseOptions> {
    [Memoization::Off, Memoization::SafeFailures]
        .into_iter()
        .flat_map(|memo| {
            DIAGNOSTICS.map(|mode| ParseOptions::with_memoization(memo).with_diagnostics(mode))
        })
        .collect()
}

/// The rules generated from `conformance/depth-limit-syntax/nested.ubnf`.
fn nested() -> SharedGrammar {
    let rule = |name, expression| Rule { name, expression };
    let mut loose = Expr::Rule(2).optional_java();
    for _ in 0..95 {
        loose = Expr::Sequence(vec![loose]).optional_java();
    }
    let open = ["if", "("].map(Expr::Literal);
    let mut conditional = Vec::from(open);
    conditional.extend([Expr::Rule(5), Expr::Literal(")"), Expr::Literal("{")]);
    conditional.extend([Expr::Rule(5), Expr::Literal("}"), Expr::Literal("else")]);
    conditional.extend([Expr::Literal("{"), Expr::Rule(1), Expr::Literal("}")]);
    share_grammar(vec![
        rule(
            "Program",
            Expr::Sequence(vec![Expr::Rule(1).capture("body")]),
        ),
        rule("Value", Expr::choice([Expr::Rule(2), Expr::Rule(3)])),
        rule("Strict", Expr::choice([Expr::Rule(4), Expr::Rule(5)])),
        rule("Loose", Expr::Sequence(vec![loose, Expr::Literal("!")])),
        rule("If", Expr::Sequence(conditional)),
        rule(
            "Number",
            Expr::Sequence(vec![
                Expr::Literal("1"),
                Expr::Sequence(vec![Expr::Literal("+"), Expr::Literal("1")]).optional_java(),
            ]),
        ),
    ])
}

fn outcome(result: Result<Tree, ParseDiagnostic>) -> String {
    let Err(error) = result else {
        return "ok".into();
    };
    if error.farthest.offset != error.offset {
        assert_eq!(error.farthest.expected, ["1"]);
        let kind = error.kind.replace("resource_limit", "limit");
        return format!("{kind}@{}+{}", error.offset, error.farthest.offset);
    }
    assert_eq!(error.expected, error.farthest.expected);
    format!(
        "{}@{}",
        error.kind.replace("resource_limit", "limit"),
        error.offset
    )
}

#[test]
fn the_shared_table_is_independent_of_memoization_and_diagnostics() {
    on_standard_stack(|| {
        let grammar = nested();
        let mut rows = 0;
        for row in include_str!("../../../conformance/depth-limit-syntax/cases.tsv").lines() {
            if row.starts_with('#') {
                continue;
            }
            let columns: Vec<_> = row.split('\t').collect();
            let levels = columns[1].parse().unwrap();
            let input = format!(
                "{}{}{}",
                "if(1){1}else{".repeat(levels),
                columns[0],
                "}".repeat(levels)
            );
            for options in all_options() {
                let result =
                    parse_detailed_shared_with_options(&grammar, 0, false, &input, options);
                assert_eq!(outcome(result), columns[3], "{row} {options:?}");
            }
            rows += 1;
        }
        assert_eq!(rows, 13);
    });
}

/// `parse` and its variants return one error: the limit, never the syntax failure instead of it.
#[test]
fn single_error_entry_points_still_return_the_limit() {
    on_standard_stack(|| {
        let grammar = nested();
        let input = format!("{}1+{}", "if(1){1}else{".repeat(6), "}".repeat(6));
        for options in all_options() {
            let error = parse_shared_with_options(&grammar, 0, false, &input, options).unwrap_err();
            assert_eq!(error.offset, 65);
            assert_eq!(error.expected, ["expression nesting below 1024"]);
            let stacked =
                parse_detailed_shared_with_rule_stack(&grammar, 0, false, &input, options)
                    .unwrap_err();
            assert_eq!(stacked.diagnostic.farthest.offset, 80);
            assert!(stacked.rule_stack.is_none());
        }
    });
}

/// The Classic longest-choice attempt budget is a resource limit too. A context cannot parse
/// again by itself, so only detailed diagnostics know the syntax failure.
#[test]
fn a_context_keeps_the_syntax_failure_found_before_the_attempt_limit() {
    let choice = Expr::longest_choice([
        Expr::Sequence(vec![Expr::Literal("😀b"), Expr::Literal("c")]),
        Expr::Literal("😀"),
    ]);
    for (mode, input, expected) in [
        (Diagnostics::Detailed, "😀bx", Some((2, "c"))),
        // Not past the limit: nothing to add.
        (Diagnostics::Detailed, "x", None),
        (Diagnostics::DetailedOnFailure, "😀bx", None),
    ] {
        let options = ParseOptions::default()
            .with_diagnostics(mode)
            .with_longest_choice_attempt_limit(NonZeroU32::MIN);
        let mut context = ParseContext::with_options(input, options);
        assert!(context.syntax_failure_before_limit().is_none());
        let error = context
            .parse_with_token_mode(&choice, TokenKind::Consumed, false)
            .unwrap_err();
        assert_eq!(error.offset, 0);
        assert_eq!(error.expected, ["longest-choice attempts within 1"]);
        assert_eq!(context.failure(), error);
        let syntax = context
            .syntax_failure_before_limit()
            .map(|failure| (failure.offset, failure.expected[0].as_str()));
        assert_eq!(syntax, expected, "{mode:?} {input}");
    }
}

fn child() -> source::Language {
    source::Language {
        id: "child".into(),
        package_id: "org.example".into(),
        version: "1".into(),
        grammar: "Child".into(),
        entry: "Root".into(),
    }
}

fn call_deep_child(context: &mut ParseContext<'_>) -> ParseResult {
    let grammar = embedded::CstGrammar {
        name: "Child".into(),
        grammar: share_grammar(vec![Rule {
            name: "Root",
            expression: Expr::Sequence(vec![Expr::Rule(0)]),
        }]),
        entries: [("Root".to_owned(), 0)].into_iter().collect(),
        bindings: Vec::new(),
        whitespace: false,
    };
    shared_calls::Registry::new([(child(), grammar)].into_iter().collect())
        .unwrap()
        .call(context, &child())
        .map_err(|failure| failure.error)
}

/// A shared grammar call isolates its diagnostics; a limit inside it still keeps the failure
/// its caller had found. Java `limitInsideASharedCallKeepsTheCallersSyntaxFailure`.
#[test]
fn a_limit_inside_a_shared_call_keeps_the_callers_syntax_failure() {
    on_standard_stack(|| {
        let grammar = share_grammar(vec![Rule {
            name: "Root",
            expression: Expr::choice([
                Expr::Sequence(vec![Expr::Literal("ab"), Expr::Literal("c")]),
                Expr::Custom(call_deep_child),
            ]),
        }]);
        for options in all_options() {
            let options = options.with_diagnostics(Diagnostics::Detailed);
            let error =
                parse_detailed_shared_with_options(&grammar, 0, false, "abx", options).unwrap_err();
            assert_eq!((error.kind, error.offset), ("resource_limit", 0));
            assert_eq!(error.farthest.offset, 2);
            assert_eq!(error.farthest.expected, ["c"]);
        }
    });
}
