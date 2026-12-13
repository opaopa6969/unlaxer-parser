//! Native side of `spec-corpus/flat-container-captures/cases.json` (#1155); the Java side is
//! `FlatContainerCapturesConformanceTest`. Authoring diagnostics report the same message as the
//! Java validator, and native generation rejects the same capture as the Java-host lowering.
use serde_json::Value;
use unlaxer_generator::{generate, validation};

const CODE: &str = "E-NESTED-CONTAINER-CAPTURE";
const DETAIL: &str = "name the inner element or a mapped wrapper rule";

fn grammar(template: &str, shape: &str, nested: bool) -> String {
    let params = if shape.contains("@g") { "f, g" } else { "f" };
    let text = template.replace("PARAMS", params).replace("SHAPE", shape);
    if nested {
        text.replace("@root ", "@root @nestedCaptures ")
    } else {
        text
    }
}

fn errors(source: &str) -> Vec<validation::Issue> {
    let file = unlaxer_ubnf::parse(source).unwrap();
    validation::collect(&file.grammars[0])
        .into_iter()
        .filter(|issue| issue.code.starts_with("E-"))
        .collect()
}

#[test]
fn corpus_shapes_are_rejected_alike_by_authoring_diagnostics_and_generation() {
    let path = format!(
        "{}/../../spec-corpus/flat-container-captures/cases.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let corpus: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let template = corpus["template"].as_str().unwrap();
    let (mut rejected, mut accepted) = (0, 0);
    for row in corpus["cases"].as_array().unwrap() {
        let shape = row["shape"].as_str().unwrap();
        let source = grammar(template, shape, false);
        let issues = errors(&source);
        let generated = generate(&source);
        match row["rejected"].as_str() {
            None => {
                accepted += 1;
                assert_eq!(Vec::<validation::Issue>::new(), issues, "{shape}");
                assert!(generated.is_ok(), "{shape}: {:?}", generated.err());
            }
            Some(name) => {
                rejected += 1;
                assert_eq!(1, issues.len(), "{shape}: {issues:?}");
                assert_eq!(CODE, issues[0].code, "{shape}");
                assert_eq!(
                    format!("{CODE}: R0: nested container capture @{name}; {DETAIL}"),
                    issues[0].message,
                    "{shape}"
                );
                assert_eq!(Some("R0"), issues[0].rule.as_deref(), "{shape}");
                let error = generated
                    .err()
                    .unwrap_or_else(|| panic!("{shape}: generated"));
                assert!(
                    error.contains(&format!(
                        "{CODE}: nested container capture @{name}; {DETAIL}"
                    )),
                    "{shape}: {error}"
                );
            }
        }
        // @nestedCaptures keeps the structure instead; its own shape rules decide the rest.
        assert!(
            errors(&grammar(template, shape, true))
                .iter()
                .all(|issue| issue.code != CODE),
            "{shape}"
        );
    }
    assert!(rejected >= 900, "rejected={rejected}");
    assert!(accepted >= 200, "accepted={accepted}");
}
