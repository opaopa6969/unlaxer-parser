//! #1210: `parser.rs` writes each lexical definition once; references call it.
use unlaxer_codegen::lexical::{LexicalExpression, Op};

fn corpus(name: &str) -> String {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../spec-corpus/shared-lexical-definitions/"
    );
    std::fs::read_to_string(format!("{root}{name}.ubnf")).unwrap()
}

fn parser(source: &str) -> String {
    let files = unlaxer_generator::generate(source).unwrap();
    let parser = files.into_iter().find(|f| f.relative_path == "parser.rs");
    parser.unwrap().content
}

// The same rows as Java's `RustBackendTest`: each grammar, and the grammar with one more reference.
const ROWS: [(&str, &str, &str, [&str; 2]); 3] = [
    ("token", "';' WORD;", "';' WORD WORD;", ["alpha", "!"]),
    (
        "whitespace",
        "@mapping(N0, params=[word]) R0",
        "@mapping(N0, params=[word]) @whitespace(DOTS) R0",
        ["//", "."],
    ),
    (
        "token-stream",
        "ID @first ID @second;",
        "ID @first ID @second ID;",
        ["alpha", "#"],
    ),
];

#[test]
fn definitions_are_written_once_for_every_reference() {
    for (name, from, to, literals) in ROWS {
        let source = corpus(name);
        let more = source.replace(from, to);
        assert_ne!(source, more, "{name}");
        for source in [source, more] {
            let parser = parser(&source);
            assert_eq!(parser.matches("\nfn __lexical_").count(), 2, "{name}");
            assert!(parser.contains("super::__lexical_0()"), "{name}");
            for literal in literals {
                let text = format!("Op::LITERAL, text: \"{literal}\"");
                assert_eq!(parser.matches(&text).count(), 1, "{name} {literal}");
            }
        }
    }
}

#[test]
fn another_reference_adds_only_a_call() {
    let source = corpus("token");
    let more = source.replace("';' WORD;", "';' WORD WORD;");
    assert_ne!(source, more);
    let added = parser(&more).len() - parser(&source).len();
    // One call in `grammar()` and one in the preferred grammar.
    assert!(added < 150, "{added}");
}

#[test]
fn changing_a_definition_changes_the_preferred_schema() {
    let marker = |source: &str| {
        let parser = parser(source);
        let at = parser.find("#preferred-schema:").unwrap();
        parser[at..].split('"').next().unwrap().to_owned()
    };
    let source = corpus("token");
    assert_ne!(
        marker(&source),
        marker(&source.replace("'gamma'", "'delta'"))
    );
}

#[test]
fn a_standalone_lexing_api_stays_self_contained() {
    let digit = LexicalExpression {
        op: Op::LITERAL,
        text: "7".into(),
        min: 0,
        max: 0,
        children: vec![],
    };
    let api = unlaxer_codegen::lexing_api(&[("SEVEN".into(), false, digit)], 0, false);
    assert!(api.contains("text: \"7\""));
    assert!(!api.contains("__lexical_"));
}
