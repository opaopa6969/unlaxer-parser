use unlaxer_runtime::{
    parse_detailed_shared_with_options, share_grammar, Diagnostics, Expr, ParseContext,
    ParseOptions, Rule, Span,
};

#[test]
fn full_input_uses_the_same_nested_choice_cases_as_java() {
    check_full_input_cases(|depth| depth <= 20);
}

#[test]
fn full_input_preserves_the_nested_choice_depth_boundary() {
    check_full_input_cases(|depth| depth > 20);
}

fn check_full_input_cases(includes_depth: impl Fn(usize) -> bool) {
    for row in include_str!("../../../conformance/nested-longest-choice/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let shape = columns[0];
        let depth: usize = columns[1].parse().unwrap();
        if !includes_depth(depth) {
            continue;
        }
        let input = columns[2];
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
        } else if shape == "tie" {
            (Expr::literal(terminal).capture("first"), 1)
        } else {
            (Expr::Literal(terminal), 1)
        };
        for _ in level..depth {
            child = Expr::longest_choice([child, Expr::Literal(sibling)]);
        }
        let root_sibling = if shape == "tie" {
            Expr::literal(root_sibling).capture("last")
        } else {
            Expr::literal(root_sibling)
        };
        let expression = Expr::longest_choice([child, root_sibling]);
        let options = ParseOptions::default().with_diagnostics(Diagnostics::Detailed);
        if depth <= 20 {
            let mut context = ParseContext::with_options(input, options);
            context.enable_checkpoint_metrics();
            context
                .parse(&expression)
                .unwrap_or_else(|error| panic!("{row}: {error:?}"));
            assert!(
                context.snapshot_checkpoint_metrics().opened <= 4 * depth as u64 + 8,
                "{row}: {:?}",
                context.snapshot_checkpoint_metrics()
            );
            assert_eq!(
                context.position(),
                columns[5].parse::<usize>().unwrap(),
                "{row}"
            );
            assert_eq!(
                context.matched_position(),
                columns[6].parse::<usize>().unwrap(),
                "{row}"
            );
        }
        let grammar = share_grammar(vec![Rule {
            name: "Root",
            expression,
        }]);
        let result = parse_detailed_shared_with_options(&grammar, 0, false, input, options);
        match columns[4] {
            "ok" => {
                let tree = result.unwrap_or_else(|error| panic!("{row}: {error:?}"));
                let span = tree.nodes[tree.root].span;
                assert_eq!(
                    span,
                    Span {
                        start: 0,
                        end: columns[5].parse().unwrap(),
                    },
                    "{row}"
                );
                assert_eq!(tree.text(span), columns[7], "{row}");
                if shape == "tie" {
                    let captures = &tree.nodes[tree.root].captures;
                    assert_eq!(captures.len(), 1, "{row}");
                    assert_eq!(
                        (captures[0].name, captures[0].span),
                        ("first", span),
                        "{row}"
                    );
                }
            }
            "depth" => {
                let error = result.expect_err(row);
                assert_eq!((error.kind, error.offset), ("resource_limit", 0), "{row}");
            }
            expected => panic!("unknown outcome: {expected}"),
        }
    }
}
