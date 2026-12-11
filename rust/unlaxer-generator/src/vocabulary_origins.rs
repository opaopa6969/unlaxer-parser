//! Read-only module source and verified identity snapshots used by authoring tools.
use serde_json::{json, Value};
use std::path::Path;

pub fn inspect(path: &Path) -> Result<Value, String> {
    let path = crate::modules::normalize(path)?;
    let source = crate::packages::read_local_source(&path)?;
    crate::modules::resolve_for_inspect(
        &source,
        &path,
        &mut crate::packages::Resolver::new(&path),
    )?;
    inspect_resolved(&path, &source, &mut crate::packages::Resolver::new(&path))
}

pub fn inspect_resolved(
    path: &Path,
    source: &str,
    resolver: &mut crate::packages::Resolver,
) -> Result<Value, String> {
    let ast = unlaxer_ubnf::parse(source).map_err(|e| e.to_string())?;
    let mut modules = Vec::new();
    for grammar in &ast.grammars {
        for imported in &grammar.imports {
            let specifier = crate::modules::import_specifier(&imported.path)?;
            let target = resolver.import_path(path, specifier)?;
            let source_text = resolver.read_source(&target)?;
            let module = unlaxer_ubnf::parse_source(source_text).map_err(|e| e.to_string())?;
            let text = module.source().java_utf8_stream();
            let definitions: Vec<Value> = module.ast().grammars[0].tokens.iter().map(|token| {
                json!({"end":token.span.codepoint_end,"name":token.name,"start":token.span.codepoint_start})
            }).chain(module.ast().grammars[0].rules.iter().map(|rule| {
                json!({"end":rule.span.codepoint_end,"kind":"rule","name":rule.name,"start":rule.span.codepoint_start})
            })).collect();
            modules.push(json!({"alias":imported.alias,"grammar":grammar.name,"identity":resolver.identity(&target)?,
                "source":specifier,"text":text,"definitions":definitions}));
        }
    }
    let mut whitespace = Vec::new();
    for grammar in &ast.grammars {
        let global = grammar
            .settings
            .iter()
            .find_map(|setting| match &setting.value {
                unlaxer_ubnf::SettingValue::String(value) if setting.key == "whitespace" => {
                    Some(value.as_str())
                }
                _ => None,
            })
            .unwrap_or("none");
        let normalize = |style: &str| {
            let style = style.trim();
            if style.eq_ignore_ascii_case("javaStyle") {
                "javaStyle".to_owned()
            } else if style.eq_ignore_ascii_case("none") {
                "none".to_owned()
            } else {
                style.to_owned()
            }
        };
        whitespace.push(json!({"grammar":grammar.name,"rule":null,"policy":normalize(global)}));
        for rule in &grammar.rules {
            let local =
                rule.annotations
                    .iter()
                    .rev()
                    .find_map(|annotation| match &annotation.kind {
                        unlaxer_ubnf::AnnotationKind::Whitespace { style } => {
                            Some(style.as_deref().unwrap_or("javaStyle"))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| {
                        if rule.annotations.iter().any(|a| {
                            matches!(a.kind, unlaxer_ubnf::AnnotationKind::Interleave { .. })
                        }) {
                            "javaStyle"
                        } else {
                            global
                        }
                    });
            whitespace
                .push(json!({"grammar":grammar.name,"rule":rule.name,"policy":normalize(local)}));
        }
    }
    Ok(json!({"modules":modules,"schemaVersion":1,"whitespace":whitespace}))
}

/// Match the Java JSON writer's escaping of JavaScript line separators.
pub fn to_json(value: &Value) -> String {
    value
        .to_string()
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
