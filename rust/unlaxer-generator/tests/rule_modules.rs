//! Rule modules (#1065), from the fixture that Java's RuleModuleConformanceTest shares.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn corpus() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = path.join("../../spec-corpus/rule-modules/corpus.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

struct Directory(PathBuf);
impl Directory {
    fn new(fixture: &Value) -> Self {
        let name = fixture["name"].as_str().unwrap();
        let path =
            std::env::temp_dir().join(format!("unlaxer-rules-{}-{name}", std::process::id()));
        for (file, text) in fixture["files"].as_object().unwrap() {
            let file = path.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text.as_str().unwrap()).unwrap();
        }
        let manifest = path.join("ubnf.json");
        if manifest.exists() {
            unlaxer_generator::packages::resolve(&manifest).unwrap();
        }
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn imported_rules_keep_their_sources_and_positions() {
    for fixture in corpus()["valid"].as_array().unwrap() {
        let directory = Directory::new(fixture);
        let root = directory
            .0
            .join(fixture["root"].as_str().unwrap_or("root.ubnf"));
        let linked = unlaxer_generator::modules::load_linked(&root).unwrap();
        let sources: Vec<_> = linked.sources().iter().map(|source| &source.id).collect();
        assert_eq!(json!(sources), fixture["sources"]);
        let grammar = &linked.ast().grammars[0];
        let mut imported = Vec::new();
        for rule in linked.imported_rules() {
            let origin = linked.origin(rule.span).unwrap();
            let (start, end) = origin.source.utf16(origin.span).unwrap();
            imported.push(json!({
                "rule": rule.rule,
                "source": origin.source.id,
                "span": [origin.span.codepoint_start, origin.span.codepoint_end],
                "utf16": [start, end],
                "reference": [rule.reference.codepoint_start, rule.reference.codepoint_end],
            }));
            // Bytes and code points select the same text of the rule's own source.
            let text = origin.source.text.as_str().unwrap();
            let slice = origin.source.slice(origin.span).unwrap();
            assert_eq!(slice, text[origin.span.byte_start..origin.span.byte_end]);
            let declaration = grammar.rules.iter().find(|r| r.name == rule.rule).unwrap();
            for span in [
                declaration.body.span,
                declaration.body.alternatives[0].span,
                declaration.body.alternatives[0].elements[0].element.span,
            ] {
                let inner = linked.origin(span).unwrap();
                assert_eq!(inner.source.id, origin.source.id);
                assert!(origin.span.byte_start <= inner.span.byte_start);
                assert!(inner.span.byte_end <= origin.span.byte_end);
            }
        }
        assert_eq!(json!(imported), fixture["imported"]);
        assert_eq!(linked.imported_source(grammar.rules[0].span), None);
        for token in &grammar.tokens {
            if token.name.starts_with("ImportedLexical") {
                let origin = linked.origin(token.span).unwrap();
                assert_ne!(origin.source.id, linked.sources()[0].id);
                let text = origin.source.slice(origin.span).unwrap();
                assert!(text.as_str().unwrap().starts_with("token "));
            }
        }
        assert!(unlaxer_generator::portability::check_file(&root).portable);
    }
}

#[test]
fn rejections_match_the_shared_expectations() {
    let corpus = corpus();
    for fixture in corpus["invalid"]
        .as_array()
        .unwrap()
        .iter()
        .chain(corpus["rejected"].as_array().unwrap())
    {
        let directory = Directory::new(fixture);
        let name = &fixture["name"];
        let root = directory.0.join("root.ubnf");
        let error = unlaxer_generator::generate_file(&root).unwrap_err();
        match fixture["stderr"].as_str() {
            Some(expected) => {
                let path = directory.0.display().to_string();
                assert_eq!(error, expected.replace("${DIR}", &path), "{name}");
            }
            None => {
                let notes: Vec<_> = error.lines().filter(|l| l.starts_with("note: ")).collect();
                assert_eq!(json!(notes), fixture["notes"], "{name}");
            }
        }
        let report = unlaxer_generator::portability::check_file(&root).to_json();
        let report: Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report, fixture["check"], "{name}");
    }
}
