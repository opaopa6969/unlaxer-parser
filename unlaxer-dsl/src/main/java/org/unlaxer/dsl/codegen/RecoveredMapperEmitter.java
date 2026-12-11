package org.unlaxer.dsl.codegen;

import java.util.stream.Collectors;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleDecl;

/** {@code mapRecoveredToken}: the typed view of a recovered CST ({@link org.unlaxer.mapper.RecoveredAst}). */
final class RecoveredMapperEmitter {
    private RecoveredMapperEmitter() {}

    static String mapper(GrammarDecl grammar, String astClass, String parsersClass, String mapperClass) {
        // Only an explicit @recovery rule adds the view; a custom parser keeps just the strict guard.
        if (grammar.rules().stream().noneMatch(rule -> ParserRuleEmitter.findRecoveryAnnotation(rule).isPresent())) return "";
        StringBuilder out = new StringBuilder("    private static final java.util.Map<String, org.unlaxer.mapper.RecoveredAst.Rule> RECOVERED_RULES = java.util.Map.ofEntries(\n");
        out.append(grammar.rules().stream().map(rule -> "        java.util.Map.entry(\"" + rule.name()
            + "\", org.unlaxer.mapper.RecoveredAst.Rule." + shape(rule) + ")").collect(Collectors.joining(",\n")));
        out.append("""
            );

                /**
                 * Typed view of a possibly recovered token: intact rules as the strict mapper produces them, partial
                 * and error nodes for the rest. Every other entry point keeps rejecting recovered syntax.
                 * Pass the committed parser root; callers must verify full-input consumption.
                 */
                public static synchronized org.unlaxer.mapper.RecoveredAst<%s> mapRecoveredToken(Token token) {
                    return guardedMapping(token, () -> {
                        if (token == null) throw new IllegalArgumentException("token must not be null");
                        if (!isGeneratedRuleToken(token)) {
                            throw new IllegalArgumentException("token must be produced by a rule parser from this generated grammar");
                        }
                        return org.unlaxer.mapper.RecoveredAst.<%s>project(token, RECOVERED_RULES, %s::recoveredRule,
                            %s::recoveredCaptures, %s::mapToken, %s::guardVisit,
                            () -> new SourceMappedAst<%s>(null)::sourceSpanOf);
                    });
                }

                private static String recoveredRule(Parser parser) {
            """.formatted(astClass, astClass, mapperClass, mapperClass, mapperClass, mapperClass, astClass));
        for (RuleDecl rule : grammar.rules()) for (String suffix : ParserRuleEmitter.findRecoveryAnnotation(rule).isPresent()
                ? new String[]{"Parser", "RecoveryParser"} : new String[]{"Parser"}) {
            out.append("        if (parser instanceof ").append(parsersClass).append(".").append(rule.name()).append(suffix)
                .append(") return \"").append(rule.name()).append("\";\n");
        }
        return out.append("""
                    return null;
                }

                private static List<String> recoveredCaptures(Parser parser) {
                    return parser instanceof %s.__CaptureBinding binding ? binding.captureBindings().stream()
                        .map(%s::editorCaptureName).filter(java.util.Objects::nonNull).toList() : List.of();
                }

            """.formatted(parsersClass, mapperClass)).toString();
    }

    private static String shape(RuleDecl rule) {
        if (MapperElementUtil.isSkipped(rule)) return "skip()";
        var mapping = MapperElementUtil.getMappingAnnotation(rule);
        if (mapping.isEmpty() || EnumSchema.isEnum(rule)) return "transparent()";
        return "mapped(\"" + mapping.get().className() + "\"" + mapping.get().paramNames().stream()
            .map(name -> ", \"" + name + "\"").collect(Collectors.joining()) + ")";
    }
}
