package org.unlaxer.dsl.codegen.rust;

/** Scope snapshots of a committed parse ({@code unlaxer_runtime::scope_tree}). */
final class ScopeEmitter {
    private ScopeEmitter() {}

    /** Only a grammar which declares symbols has names to resolve. */
    static boolean declares(GrammarIR ir) {
        return ir.rules().stream().anyMatch(rule -> declares(rule.body()));
    }

    private static boolean declares(GrammarIR.Expression body) {
        if (body instanceof GrammarIR.CaptureEquality value) return declares(value.child());
        if (body instanceof GrammarIR.Recovery value) return declares(value.child());
        if (body instanceof GrammarIR.NamePredicate value) return declares(value.child());
        if (body instanceof GrammarIR.NameResolutionScope value) return declares(value.child());
        if (body instanceof GrammarIR.SemanticPredicate value) return declares(value.child());
        if (body instanceof GrammarIR.SemanticPredicateScope value) return declares(value.child());
        return body instanceof GrammarIR.RuleEffects value && value.effects().declares() != null;
    }

    static String parser(GrammarIR ir) {
        return declares(ir) ? """

            /// Scopes, bindings and references of one committed tree, independent of the parse.
            pub fn scope_tree(tree: &Tree) -> Result<unlaxer_runtime::scope_tree::ScopeTree, String> {
                unlaxer_runtime::scope_tree::ScopeTree::of(grammar(), tree)
            }
            """ : "";
    }

    static String mapper(GrammarIR ir) {
        return declares(ir) ? """

            /// [`map`] with the scope snapshot of the same tree.
            pub fn map_scoped(tree: &unlaxer_runtime::Tree) -> Result<unlaxer_runtime::scope_tree::Scoped<Ast>, String> {
                Ok(unlaxer_runtime::scope_tree::Scoped { ast: map(tree)?, scopes: super::parser::scope_tree(tree)? })
            }
            """ : "";
    }
}
