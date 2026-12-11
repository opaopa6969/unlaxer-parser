//! `map_recovered`: the typed view of a recovered CST (`unlaxer_runtime::mapping::recovered`).
use crate::ir::{Expression, GrammarIr};
use crate::quote;
use std::fmt::Write;

/// Only an explicit `@recovery` rule adds the view; a custom token keeps just the strict guard.
fn recovers(body: &Expression) -> bool {
    match body {
        Expression::Recovery { .. } => true,
        Expression::NamePredicate { child, .. }
        | Expression::NameResolutionScope { child, .. }
        | Expression::SemanticPredicate { child, .. }
        | Expression::SemanticPredicateScope { child, .. } => recovers(child),
        _ => false,
    }
}

pub(crate) fn mapper(ir: &GrammarIr) -> String {
    if !ir.rules.iter().any(|rule| recovers(&rule.body)) {
        return String::new();
    }
    let mut out = String::from("\n/// Typed view of a possibly recovered tree: intact rules as [`map`] produces them, partial and\n/// error nodes for the rest. [`map`] itself keeps rejecting recovered syntax.\npub fn map_recovered(tree: &unlaxer_runtime::Tree) -> Result<unlaxer_runtime::mapping::recovered::RecoveredAst<Ast>, String> {\n    use unlaxer_runtime::mapping::recovered::Rule;\n    const RULES: &[Rule] = &[\n");
    for rule in &ir.rules {
        let name = quote(&rule.name);
        match &rule.mapping {
            _ if rule.skip => writeln!(out, "        Rule::skipped({name}),"),
            Some(mapping) if rule.enum_literals.is_empty() => writeln!(
                out,
                "        Rule::mapped({name}, {}, &[{}]),",
                quote(&mapping.name),
                (mapping.fields.iter())
                    .map(|field| quote(&field.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            _ => writeln!(out, "        Rule::transparent({name}),"),
        }
        .unwrap();
    }
    writeln!(
        out,
        "    ];\n    let tree = &Tree::new(tree, {})?;\n    unlaxer_runtime::mapping::recovered::project(tree, RULES, |id| required(map_node(tree, id)?, \"node\"))\n}}",
        ir.rules.len()
    )
    .unwrap();
    out
}
