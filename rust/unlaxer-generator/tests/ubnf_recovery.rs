//! Explicit recovery (#1069), from the fixture that Java's UBNFRecoveryTest shares.
use serde_json::{json, Value};
use unlaxer_ubnf::{Span, UbnfFile};

fn declaration(construct: &str, name: &str, span: Span) -> Value {
    json!({
        "construct": construct,
        "name": name,
        "span": [span.codepoint_start, span.codepoint_end],
    })
}

fn declarations(file: &UbnfFile) -> Value {
    let grammars = file.grammars.iter().map(|grammar| {
        let imports = grammar.imports.iter();
        let imports = imports.map(|i| declaration("import", &i.alias, i.span));
        let settings = grammar.settings.iter();
        let settings = settings.map(|s| declaration("setting", &s.key, s.span));
        let tokens = grammar.tokens.iter();
        let tokens = tokens.map(|t| declaration("token", &t.name, t.span));
        let rules = grammar.rules.iter();
        let rules = rules.map(|r| declaration("rule", &r.name, r.span));
        let all: Vec<_> = imports.chain(settings).chain(tokens).chain(rules).collect();
        json!({
            "name": grammar.name,
            "span": [grammar.span.codepoint_start, grammar.span.codepoint_end],
            "declarations": all,
        })
    });
    Value::Array(grammars.collect())
}

#[test]
fn recovery_keeps_whole_declarations_at_their_positions() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../spec-corpus/ubnf-recovery/cases.json"
    ))
    .unwrap();
    for case in cases.as_array().unwrap() {
        let source = case["source"].as_str().unwrap();
        let recovered = unlaxer_ubnf::parse_with_recovery(source);
        let name = &case["name"];
        assert_eq!(
            declarations(recovered.snapshot.ast()),
            case["grammars"],
            "{name}"
        );
        let problems: Vec<_> = recovered
            .problems
            .iter()
            .map(|problem| {
                let span = problem.span;
                json!({
                    "construct": problem.construct.as_str(),
                    "name": problem.name,
                    "span": [span.codepoint_start, span.codepoint_end],
                })
            })
            .collect();
        assert_eq!(Value::Array(problems), case["problems"], "{name}");
        assert_eq!(recovered.snapshot.source(), source);
        // The strict frontend accepts exactly what has no problems, with the same AST.
        match unlaxer_ubnf::parse_with_source(source) {
            Ok(strict) => assert_eq!(strict, recovered.snapshot),
            Err(_) => assert!(!recovered.problems.is_empty(), "{name}"),
        }
        assert_eq!(
            unlaxer_ubnf::parse(source).is_ok(),
            recovered.problems.is_empty()
        );
    }
}
