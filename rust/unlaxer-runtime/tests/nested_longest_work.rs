use unlaxer_runtime::{parse_detailed_with_options, Diagnostics, Expr, ParseOptions, Rule, Span};

#[test]
fn full_input_uses_the_same_nested_choice_cases_as_java() {
    for row in include_str!("../../../conformance/nested-longest-choice/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let shape = columns[0];
        let depth: usize = columns[1].parse().unwrap();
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
        } else {
            (Expr::Literal(terminal), 1)
        };
        for _ in level..depth {
            child = Expr::longest_choice([child, Expr::Literal(sibling)]);
        }
        let rules = [Rule {
            name: "Root",
            expression: Expr::longest_choice([child, Expr::Literal(root_sibling)]),
        }];
        let result = parse_detailed_with_options(
            &rules,
            0,
            false,
            input,
            ParseOptions::default().with_diagnostics(Diagnostics::Detailed),
        );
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
            }
            "depth" => {
                let error = result.expect_err(row);
                assert_eq!((error.kind, error.offset), ("resource_limit", 0), "{row}");
            }
            expected => panic!("unknown outcome: {expected}"),
        }
    }
}
