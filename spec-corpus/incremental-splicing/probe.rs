mod script;
mod longest;
use unlaxer_runtime::incremental::{IncrementalParser, Outcome};
use unlaxer_runtime::source::Edit;
use unlaxer_runtime::{json_string, ParseDiagnostic, Span, Tree};

fn open(grammar: &str) -> IncrementalParser {
    let rules = match grammar {
        "Script" => script::parser::grammar(),
        "Longest" => longest::parser::grammar(),
        _ => panic!("unknown fixture grammar"),
    };
    let root = rules.iter().position(|rule| rule.name == "Script").unwrap();
    IncrementalParser::new(rules, root, true, &["Statement"]).unwrap()
}
fn fresh(grammar: &str, text: &str) -> Result<Tree, ParseDiagnostic> {
    match grammar {
        "Script" => script::parser::parse_tree_detailed(text),
        _ => longest::parser::parse_tree_detailed(text),
    }
}
fn mapped(grammar: &str, tree: &Tree) -> String {
    match grammar {
        "Script" => script::mapper::map(tree).unwrap().canonical_json(),
        _ => longest::mapper::map(tree).unwrap().canonical_json(),
    }
}
fn edits(list: &[(usize, usize, &str)]) -> Vec<Edit> {
    list.iter()
        .map(|&(start, end, text)| Edit { span: Span { start, end }, replacement: text.into() })
        .collect()
}
fn spans(spans: &[Span]) -> String {
    let spans: Vec<_> = spans.iter().map(|span| format!("[{},{}]", span.start, span.end)).collect();
    format!("[{}]", spans.join(","))
}
fn observe(grammar: &str, parser: &IncrementalParser, outcome: Result<Outcome, &'static str>) {
    let text = parser.document().unwrap_or("").to_owned();
    let Ok(outcome) = outcome else {
        println!(r#"{{"text":{},"rejected":true}}"#, json_string(&text));
        return;
    };
    let (ast, diagnostic) = match (&outcome.result, &fresh(grammar, &text)) {
        (Ok(tree), Ok(full)) => {
            // The arena, its order and every span, not only the projection.
            assert_eq!(format!("{:?}", tree.nodes), format!("{:?}", full.nodes));
            assert_eq!((tree.root, &tree.source), (full.root, &full.source));
            let ast = mapped(grammar, tree);
            assert_eq!(ast, mapped(grammar, full));
            (ast, "null".to_owned())
        }
        (Err(error), Err(full)) => {
            assert_eq!(error, full);
            ("null".into(), error.offset.to_string())
        }
        other => panic!("acceptance differs: {other:?}"),
    };
    println!(
        r#"{{"text":{},"mode":"{}","reused":{},"reparsed":{},"invalidated":{},"ast":{},"diagnostic":{}}}"#,
        json_string(&text), outcome.mode.name(), spans(&outcome.reused), spans(&outcome.reparsed),
        outcome.invalidated, ast, diagnostic
    );
}
