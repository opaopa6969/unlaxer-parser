use serde_json::Value;
use unlaxer_generator::{generate, portability::check};

fn corpus() -> Value {
    serde_json::from_str(include_str!(
        "../../../spec-corpus/multiple-grammars/corpus.json"
    ))
    .unwrap()
}

#[test]
fn independent_grammars_keep_single_grammar_bytes_and_private_names() {
    for row in corpus()["valid"].as_array().unwrap() {
        let source = row["source"].as_str().unwrap();
        assert!(check(source).portable, "{row}");
        let files = generate(source).unwrap();
        let parsed = unlaxer_ubnf::parse(source).unwrap();
        assert_eq!(1 + 5 * parsed.grammars.len(), files.len());
        assert_eq!("mod.rs", files.last().unwrap().relative_path);
        for grammar in parsed.grammars {
            let original = &source[grammar.span.byte_start..grammar.span.byte_end];
            let module = format!("grammar_{}", grammar.name.to_ascii_lowercase());
            for single in generate(original).unwrap() {
                let nested = files
                    .iter()
                    .find(|f| f.relative_path == format!("{module}/{}", single.relative_path))
                    .unwrap();
                assert_eq!(single.content, nested.content);
            }
        }
    }
}

#[test]
fn shared_rejections_have_exact_codepoint_origins() {
    for row in corpus()["invalid"].as_array().unwrap() {
        let source = row["source"].as_str().unwrap();
        let report = check(source);
        assert_eq!(row["structure"], report.structure, "{row}");
        let actual: Value = serde_json::from_str(&report.to_json()).unwrap();
        for (actual, expected) in actual["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .zip(row["diagnostics"].as_array().unwrap())
        {
            assert_eq!(expected["code"], actual["code"], "{row}");
            assert_eq!(expected["subject"], actual["subject"], "{row}");
            assert_eq!(expected["span"], actual["span"], "{row}");
            assert_eq!(expected["causeCode"], actual["causeCode"], "{row}");
        }
        assert_eq!(
            row["diagnostics"].as_array().unwrap().len(),
            report.diagnostics.len()
        );
        assert!(generate(source).is_err(), "{row}");
    }
}

#[test]
fn invalid_programmatic_grammar_name_is_a_diagnostic() {
    let mut file = unlaxer_ubnf::parse("grammar A { @root Root ::= 'a'; }").unwrap();
    file.grammars[0].name = "文法".into();
    let report = unlaxer_generator::portability::check_ast(&file);
    assert!(!report.portable);
    assert_eq!("P-GRAMMAR-NAME", report.diagnostics[0].code);
}

/// #931: every grammar's validator phase precedes the first grammar's lowering.
#[test]
fn validator_errors_of_any_grammar_precede_lowering_errors() {
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../spec-corpus/multiple-grammars/diagnostic-order.json"
    ))
    .unwrap();
    let cases = corpus["cases"].as_array().unwrap();
    assert_eq!(58, cases.len(), "all authored combinations execute");
    for case in cases {
        for newline in ["\n", "\r\n"] {
            let mut source = String::from("// 😀\n");
            let mut spans = Vec::new();
            let mut blocked = Vec::new();
            let mut structure = Vec::new();
            for (index, name) in case["grammars"].as_array().unwrap().iter().enumerate() {
                let part = &corpus["parts"][name.as_str().unwrap()];
                let width = |text: &str| text.replace('\n', newline).chars().count();
                let start = width(&source);
                let letter = char::from(b'A' + index as u8);
                let body = part["body"].as_str().unwrap();
                let grammar = format!("grammar {letter} {{\n{body}\n}}");
                let end = start + width(&grammar);
                let row = |code: &str, subject: &str, start: usize, end: usize| {
                    serde_json::json!({"code": code, "severity": "error",
                        "span": {"start": start, "end": end}, "subject": subject})
                };
                for check in part["check"].as_array().into_iter().flatten() {
                    let text = |at: usize| check[at].as_str().unwrap();
                    let from = start + width(&grammar[..grammar.find(text(2)).unwrap()]);
                    let diagnostic = row(text(0), text(1), from, from + width(text(2)));
                    // Schema rejections belong to the structural pass, not the inventory.
                    if ["P-COMMONFIELD", "P-NESTED-SHAPE"].contains(&text(0)) {
                        structure.push(diagnostic);
                    } else {
                        blocked.push(diagnostic);
                    }
                }
                if part["phase"].is_string() && part["check"].is_null() {
                    let mut diagnostic =
                        row("P-STRUCTURE", "Rust structural constraints", start, end);
                    if let Some(detail) = part["structureDiagnostic"].as_array() {
                        let subject = detail[1]
                            .as_str()
                            .unwrap()
                            .replace("$grammar", &letter.to_string());
                        let fragment = detail[2].as_str().unwrap();
                        let from = start + width(&grammar[..grammar.find(fragment).unwrap()]);
                        diagnostic = row(
                            "P-STRUCTURE",
                            &subject,
                            from,
                            if fragment.is_empty() {
                                end
                            } else {
                                from + width(fragment)
                            },
                        );
                        diagnostic["causeCode"] = detail[0].clone();
                    }
                    structure.push(diagnostic);
                }
                spans.push(format!("grammar {letter} [{start},{end}): "));
                source.push_str(&grammar);
                source.push('\n');
            }
            let source = source.replace('\n', newline);
            let first = case["first"].as_u64().unwrap() as usize;
            let name = case["grammars"][first].as_str().unwrap();
            let expected = format!(
                "{}{}",
                spans[first],
                corpus["parts"][name]["native"].as_str().unwrap()
            );
            let actual = generate(&source).unwrap_err();
            assert!(actual.starts_with(&expected), "{case}: {actual}");
            let state = if blocked.is_empty() {
                "failed"
            } else {
                "blocked"
            };
            let diagnostics = if blocked.is_empty() {
                structure
            } else {
                blocked
            };
            assert_eq!(
                serde_json::json!({"schemaVersion": 1, "target": "rust", "portable": false,
                    "structure": state, "diagnostics": diagnostics}),
                serde_json::from_str::<Value>(&check(&source).to_json()).unwrap(),
                "{case}"
            );
        }
    }
}
