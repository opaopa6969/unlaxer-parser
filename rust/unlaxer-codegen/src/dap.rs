//! Opt-in typed AST DAP module; ordinary parser generation stays unchanged.
use crate::{mappings, quote, Cardinality, GeneratedFile, GrammarIr, Kind, HEADER};
use std::fmt::Write;

pub fn generate(ir: &GrammarIr) -> GeneratedFile {
    let mut out = format!("{HEADER}\n/// Strict typed AST nodes in mapping-field declaration order.\npub fn steps(source: &str) -> Result<Vec<unlaxer_dap::Step>, String> {{\n    let tree = super::parser::parse_tree_detailed(source).map_err(|error| unlaxer_dap::parse_error(source, &error))?;\n    let ast = super::mapper::map(&tree)?;\n");
    let mappings = mappings(ir);
    if mappings.is_empty() {
        out.push_str("    match ast {}\n}\n");
    } else {
        out.push_str("    let mut out = Vec::new();\n    collect(&ast, &mut out);\n    Ok(out)\n}\n\nfn collect(node: &super::ast::Ast, out: &mut Vec<unlaxer_dap::Step>) {\n    match node {\n");
        for mapping in mappings {
            write!(out, "        super::ast::Ast::r#{} {{ span", mapping.name).unwrap();
            for field in &mapping.fields {
                if matches!(field.kind, Kind::Node | Kind::NullableNode | Kind::Value)
                    || crate::nested::dap_node(field)
                {
                    write!(out, ", r#{}", field.name).unwrap();
                }
            }
            out.push_str(", .. } => {\n");
            writeln!(
                out,
                "            out.push(unlaxer_dap::Step {{ label: {}.into(), span: *span, generated_text: None, projected_text: None }});",
                quote(&mapping.name)
            )
            .unwrap();
            for field in &mapping.fields {
                if let Kind::Nested { leaf, containers } = &field.kind {
                    if crate::nested::dap_node(field) {
                        writeln!(
                            out,
                            "            {}",
                            crate::nested::dap_walk(
                                leaf,
                                containers,
                                &format!("r#{}", field.name),
                                0,
                                crate::has_nested_containers(ir)
                            )
                        )
                        .unwrap();
                    }
                    continue;
                }
                if !matches!(field.kind, Kind::Node | Kind::NullableNode | Kind::Value) {
                    continue;
                }
                let name = format!("r#{}", field.name);
                let body: &str = if matches!(field.kind, Kind::Node | Kind::NullableNode) {
                    "collect(child, out);"
                } else {
                    "if let super::ast::AstValue::Node(child) = child { collect(child, out); }"
                };
                match field.cardinality {
                    Cardinality::One if field.kind == Kind::NullableNode => {
                        writeln!(out, "            if let Some(child) = {name} {{ {body} }}")
                            .unwrap()
                    }
                    Cardinality::One => {
                        writeln!(out, "            {{ let child = {name}; {body} }}").unwrap()
                    }
                    Cardinality::Optional => {
                        writeln!(out, "            if let Some(child) = {name} {{ {body} }}")
                            .unwrap()
                    }
                    Cardinality::Many => {
                        writeln!(out, "            for child in {name} {{ {body} }}").unwrap()
                    }
                }
            }
            out.push_str("        },\n");
        }
        out.push_str("    }\n}\n");
        if crate::has_nested_containers(ir) {
            out.push_str(crate::nested::DAP_CONTAINERS);
        }
    }
    out.push_str("\n/// Real committed terminal trace; a bounded metadata failure is never a CST fallback.\npub fn token_steps(source: &str) -> Result<Vec<unlaxer_dap::Step>, String> {\n    let options = unlaxer_runtime::ParseOptions::default().with_token_trace(unlaxer_runtime::token_trace::Limits::default());\n    let tree = super::parser::parse_tree_detailed_with_options(source, options).map_err(|error| unlaxer_dap::parse_error(source, &error))?;\n    unlaxer_dap::token_steps(&tree)\n}\n\n");
    out.push_str(if crate::scopes::declares(ir) {
        "/// Bindings of the scope annotations.\npub fn scopes(source: &str) -> Result<unlaxer_runtime::scope_tree::ScopeTree, String> {\n    let tree = super::parser::parse_tree_detailed(source).map_err(|error| unlaxer_dap::parse_error(source, &error))?;\n    super::parser::scope_tree(&tree)\n}\n\npub fn backend() -> unlaxer_dap::ScopedBackend {\n    unlaxer_dap::ScopedBackend { parser: unlaxer_dap::ParserBackend { mapper: steps, tokens: token_steps }, scopes }\n}\n"
    } else {
        "pub fn backend() -> unlaxer_dap::ParserBackend {\n    unlaxer_dap::ParserBackend { mapper: steps, tokens: token_steps }\n}\n"
    });
    out.push_str("\npub fn serve_stdio() -> std::io::Result<()> {\n    unlaxer_dap::Server::new(backend()).serve_stdio()\n}\n");
    out.push_str("\n/// Explicit live evaluator entry; ordinary adapters remain structural inspection.\npub fn serve_live_stdio<E: unlaxer_dap::live::Evaluator>(evaluator: E) -> std::io::Result<()> {\n    unlaxer_dap::live::Session::new(evaluator).serve_stdio()\n}\n");
    GeneratedFile {
        content_utf16: None,
        relative_path: "dap.rs".into(),
        content: out,
    }
}
