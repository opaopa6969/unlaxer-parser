//! Scope snapshots of a committed parse (`unlaxer_runtime::scope_tree`).
use crate::ir::{Expression, GrammarIr};

/// Only a grammar which declares symbols has names to resolve.
pub(crate) fn declares(ir: &GrammarIr) -> bool {
    fn within(body: &Expression) -> bool {
        match body {
            Expression::RuleEffects { effects, .. } => effects.declares.is_some(),
            Expression::CaptureEquality { child, .. }
            | Expression::Recovery { child, .. }
            | Expression::NamePredicate { child, .. }
            | Expression::NameResolutionScope { child, .. }
            | Expression::SemanticPredicate { child, .. }
            | Expression::SemanticPredicateScope { child, .. } => within(child),
            _ => false,
        }
    }
    ir.rules.iter().any(|rule| within(&rule.body))
}

pub(crate) fn parser(ir: &GrammarIr) -> &'static str {
    if !declares(ir) {
        return "";
    }
    "\n/// Scopes, bindings and references of one committed tree, independent of the parse.\npub fn scope_tree(tree: &Tree) -> Result<unlaxer_runtime::scope_tree::ScopeTree, String> {\n    unlaxer_runtime::scope_tree::ScopeTree::of(grammar(), tree)\n}\n"
}

pub(crate) fn mapper(ir: &GrammarIr) -> &'static str {
    if !declares(ir) {
        return "";
    }
    "\n/// [`map`] with the scope snapshot of the same tree.\npub fn map_scoped(tree: &unlaxer_runtime::Tree) -> Result<unlaxer_runtime::scope_tree::Scoped<Ast>, String> {\n    Ok(unlaxer_runtime::scope_tree::Scoped { ast: map(tree)?, scopes: super::parser::scope_tree(tree)? })\n}\n"
}
