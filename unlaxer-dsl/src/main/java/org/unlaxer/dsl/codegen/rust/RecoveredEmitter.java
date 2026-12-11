package org.unlaxer.dsl.codegen.rust;

import java.util.stream.Collectors;

/** {@code map_recovered}: the typed view of a recovered CST ({@code unlaxer_runtime::mapping::recovered}). */
final class RecoveredEmitter {
    private RecoveredEmitter() {}

    /** Only an explicit {@code @recovery} rule adds the view; a custom token keeps just the strict guard. */
    private static boolean recovers(GrammarIR.Expression body) {
        if (body instanceof GrammarIR.NamePredicate value) return recovers(value.child());
        if (body instanceof GrammarIR.NameResolutionScope value) return recovers(value.child());
        if (body instanceof GrammarIR.SemanticPredicate value) return recovers(value.child());
        if (body instanceof GrammarIR.SemanticPredicateScope value) return recovers(value.child());
        return body instanceof GrammarIR.Recovery;
    }

    static String mapper(GrammarIR ir) {
        if (ir.rules().stream().noneMatch(rule -> recovers(rule.body()))) return "";
        StringBuilder out = new StringBuilder("""

            /// Typed view of a possibly recovered tree: intact rules as [`map`] produces them, partial and
            /// error nodes for the rest. [`map`] itself keeps rejecting recovered syntax.
            pub fn map_recovered(tree: &unlaxer_runtime::Tree) -> Result<unlaxer_runtime::mapping::recovered::RecoveredAst<Ast>, String> {
                use unlaxer_runtime::mapping::recovered::Rule;
                const RULES: &[Rule] = &[
            """);
        for (var rule : ir.rules()) {
            String name = RustBackend.quote(rule.name());
            var mapping = rule.mapping();
            out.append("        Rule::");
            if (rule.skip()) out.append("skipped(").append(name);
            else if (mapping == null || !rule.enumLiterals().isEmpty()) out.append("transparent(").append(name);
            else out.append("mapped(").append(name).append(", ").append(RustBackend.quote(mapping.name())).append(", &[")
                .append(mapping.fields().stream().map(field -> RustBackend.quote(field.name())).collect(Collectors.joining(", ")))
                .append("]");
            out.append("),\n");
        }
        return out.append("    ];\n    let tree = &Tree::new(tree, ").append(ir.rules().size())
            .append(")?;\n    unlaxer_runtime::mapping::recovered::project(tree, RULES, |id| required(map_node(tree, id)?, \"node\"))\n}\n")
            .toString();
    }
}
