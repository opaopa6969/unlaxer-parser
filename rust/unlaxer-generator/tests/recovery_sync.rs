//! `@recovery(sync='...')` with only blank entries is refused, not read as `;` (#1212).
//! The Java hosts read the same file in `JavaRecoveryGenerationTest`.
use serde_json::Value;
use unlaxer_generator::portability::{check_for, Target};

#[test]
fn blank_sync_is_rejected_by_generate_and_both_checks() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../spec-corpus/recovery/invalid.json")).unwrap();
    assert_eq!(4, cases.len());
    for case in cases {
        let source = case["grammar"].as_str().unwrap();
        assert_eq!(
            "E-ANNOTATION-RECOVERY-SYNC: @recovery(sync=...) has no sync token on Root",
            unlaxer_generator::generate(source).unwrap_err(),
            "{}",
            case["id"]
        );
        for target in [Target::Java, Target::Rust] {
            let report: Value = serde_json::from_str(&check_for(source, target).to_json()).unwrap();
            assert_eq!("failed", report["structure"], "{}", case["id"]);
            let diagnostics = report["diagnostics"].as_array().unwrap();
            assert_eq!(1, diagnostics.len(), "{}", case["id"]);
            assert!(
                diagnostics[0]
                    .to_string()
                    .contains("E-ANNOTATION-RECOVERY-SYNC"),
                "{report}"
            );
        }
    }
}

#[test]
fn auto_without_a_following_literal_keeps_the_semicolon_default() {
    let files = unlaxer_generator::generate(
        "grammar G { @root @mapping(Result) @recovery(auto) Root ::= 'ok'; }",
    )
    .unwrap();
    let parser = files
        .iter()
        .find(|file| file.relative_path == "parser.rs")
        .unwrap();
    assert!(parser
        .content
        .contains("RecoveryMode::Sync, tokens: vec![\";\"]"));
}
