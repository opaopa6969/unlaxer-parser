//! Opt-in LSP module; the default five-file generation contract is unchanged.
use crate::{quote, Expression, GeneratedFile, GrammarIr, HEADER};
const KEYWORDS: &str = "grammar token @root @mapping @whitespace @interleave @backref @typeof @scopeTree @leftAssoc @rightAssoc @longestChoice @predictiveChoice @precedence @declares @catalog params level profile name mode symbol context description";
pub fn generate(ir: &GrammarIr, name: &str) -> GeneratedFile {
    let mut keywords: Vec<String> = KEYWORDS.split(' ').map(str::to_owned).collect();
    for rule in &ir.rules {
        collect(&rule.body, &mut keywords);
    }
    let mut server = "unlaxer_lsp::Server::new(backend())".to_owned();
    let mut catalog = String::new();
    if ir.rules.iter().any(|rule| rule.catalog.is_some()) {
        catalog.push_str("\npub fn server() -> unlaxer_lsp::Server<unlaxer_lsp::GrammarBackend> {\n    with_catalog(unlaxer_lsp::Server::new(backend()))\n}\n\npub fn with_catalog<B: unlaxer_lsp::Backend>(server: unlaxer_lsp::Server<B>) -> unlaxer_lsp::Server<B> {\n    const TARGETS: &[unlaxer_lsp::CatalogTarget] = &[\n");
        for rule in &ir.rules {
            if let Some(spec) = &rule.catalog {
                let captures = spec
                    .captures
                    .iter()
                    .map(|name| quote(name))
                    .collect::<Vec<_>>();
                catalog.push_str(&format!("        unlaxer_lsp::CatalogTarget {{ rule: {}, context: {}, captures: &[{}] }},\n", quote(&rule.name), crate::quote_text(&spec.context), captures.join(", ")));
            }
        }
        catalog.push_str("    ];\n    server.with_catalog(TARGETS, |source| {\n        super::parser::parse_editor_cst(source, &[], unlaxer_runtime::editor_cst::Options { max_fragments: 0, max_attempts: 0 })\n    })\n}\n");
        server = "server()".to_owned();
    }
    GeneratedFile { content_utf16: None, relative_path: "lsp.rs".into(), content: format!("{HEADER}\n/// Intrinsic Classic grammar adapter; implement Backend for additional typed/provider queries.\npub fn backend() -> unlaxer_lsp::GrammarBackend {{\n    unlaxer_lsp::GrammarBackend {{\n        name: {}.into(), entry: {}.into(),\n        grammar: std::sync::Arc::clone(super::parser::grammar()),\n        root: {}, whitespace: {},\n        keywords: vec![{}],\n    }}\n}}\n{catalog}\npub fn serve_stdio() -> std::io::Result<()> {{\n    {server}.serve_stdio()\n}}\n\n/// Stdio mains apply this status; this function never exits the host process.\npub fn serve_stdio_status() -> std::io::Result<i32> {{\n    let mut server = {server};\n    server.serve_stdio()?;\n    Ok(server.exit_code())\n}}\n", quote(name),quote(&ir.rules[ir.root].name),ir.root,ir.java_whitespace,keywords.iter().map(|k| format!("{}.into()",quote(k))).collect::<Vec<_>>().join(", ")) }
}
fn collect(expression: &Expression, keywords: &mut Vec<String>) {
    use Expression::*;
    match expression {
        Literal(text) | LexicalLiteral(text) => {
            if !text.is_empty() && !keywords.contains(text) {
                keywords.push(text.clone());
            }
        }
        Sequence(children) | Choice(children) | LongestChoice(children) => {
            for child in children {
                collect(child, keywords);
            }
        }
        PredictiveChoice { alternatives, .. } => {
            for child in alternatives {
                collect(child, keywords);
            }
        }
        RuleEffects { child, .. }
        | CaptureEquality { child, .. }
        | SemanticPredicate { child, .. }
        | SemanticPredicateScope { child, .. }
        | Recovery { child, .. }
        | OptionalExpr(child)
        | Repeat { child, .. }
        | Delimited(child)
        | TextValue(child)
        | ValueBoundary(child)
        | CaptureBoundary { child, .. }
        | TriviaScope { child, .. }
        | LexicalTriviaScope { child, .. } => collect(child, keywords),
        OwnedCapture {
            child: expression, ..
        }
        | CaptureScope(expression)
        | Commit {
            child: expression, ..
        }
        | Label {
            child: expression, ..
        }
        | Capture { expression, .. } => collect(expression, keywords),
        Separated { child, separator } => {
            collect(child, keywords);
            collect(separator, keywords);
        }
        // Same order as the Java host: the CATCH operands as a choice.
        CatchLabels {
            child, alternative, ..
        } => {
            collect(child, keywords);
            collect(alternative, keywords);
        }
        _ => {}
    }
}
