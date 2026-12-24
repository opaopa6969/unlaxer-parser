package org.unlaxer.dsl.codegen;

import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.MappingAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RootAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.SkipAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.StringSettingValue;
import org.unlaxer.dsl.bootstrap.UBNFAST.TokenDecl;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.stream.Collectors;

/**
 * GrammarDecl から XxxMapper.java を生成する。
 */
public class MapperGenerator implements CodeGenerator {

    @Override
    public GeneratedSource generate(GrammarDecl grammar) {
        org.unlaxer.dsl.bootstrap.RegexRetirement.requireValid(grammar);
        NestedCaptures.requireValid(grammar);
        FlatContainerCaptures.requireValid(grammar);
        GrammarValidator.requireValidBoundedRepeatElements(grammar);
        org.unlaxer.dsl.bootstrap.PrecedenceLevels.requireNoOverflow(grammar);
        LeftRecursionAnalysis.requireValid(grammar);
        CommonFieldSchema.build(grammar);
        EnumSchema.validate(grammar);
        TypeofConstraints.validate(grammar);
        var enumRoots = EnumSchema.rootEnums(grammar);
        String packageName = getPackageName(grammar);
        String grammarName = grammar.name();
        String astClass = grammarName + "AST";
        String mapperClass = grammarName + "Mapper";
        String parsersClass = grammarName + "Parsers";

        Map<String, TokenDecl> tokenDeclByName = grammar.tokens().stream()
            .collect(Collectors.toMap(TokenDecl::name, t -> t, (a, b) -> a, LinkedHashMap::new));

        Map<String, RuleDecl> ruleByName = grammar.rules().stream()
            .collect(Collectors.toMap(RuleDecl::name, r -> r, (a, b) -> a, LinkedHashMap::new));

        Optional<RuleDecl> rootRule = grammar.rules().stream()
            .filter(r -> r.annotations().stream().anyMatch(a -> a instanceof RootAnnotation))
            .findFirst();

        Map<String, RuleDecl> mappingRules = new LinkedHashMap<>();
        Map<String, List<RuleDecl>> allMappingRules = new LinkedHashMap<>();
        Map<String, String> mappedClassByRuleName = new LinkedHashMap<>();
        for (RuleDecl rule : grammar.rules()) {
            boolean isSkip = rule.annotations().stream().anyMatch(a -> a instanceof SkipAnnotation);
            if (!isSkip && !EnumSchema.isEnum(rule)) {
                MapperElementUtil.getMappingAnnotation(rule).ifPresent(m -> {
                    mappingRules.putIfAbsent(m.className(), rule);
                    allMappingRules.computeIfAbsent(m.className(), k -> new ArrayList<>()).add(rule);
                    mappedClassByRuleName.putIfAbsent(rule.name(), m.className());
                });
            }
        }

        for (var entry : enumRoots.entrySet()) {
            RuleDecl source = ruleByName.get(entry.getKey());
            RuleDecl projected = EnumSchema.projection(source, entry.getValue());
            mappingRules.put(entry.getValue(), projected);
            allMappingRules.put(entry.getValue(), List.of(projected));
            mappedClassByRuleName.put(source.name(), entry.getValue());
        }

        StringBuilder sb = new StringBuilder();
        sb.append("package ").append(packageName).append(";\n\n");
        sb.append("import java.util.ArrayList;\n");
        sb.append("import java.util.List;\n");
        sb.append("import java.util.Optional;\n\n");
        sb.append("import org.unlaxer.Parsed;\n");
        sb.append("import org.unlaxer.StringSource;\n");
        sb.append("import org.unlaxer.Token;\n");
        sb.append("import org.unlaxer.context.ParseContext;\n");
        sb.append("import org.unlaxer.context.ParseOptions;\n");
        sb.append("import org.unlaxer.parser.Parser;\n\n");

        sb.append(CodeGenerator.generatedAnnotation("org.unlaxer.dsl.codegen.MapperGenerator"));
        sb.append("/**\n");
        sb.append(" * ").append(grammarName).append(" parse tree (Token) -> ")
          .append(astClass).append(" mapper.\n");
        sb.append(" */\n");
        sb.append("public class ").append(mapperClass).append(" {\n\n");
        sb.append("    private ").append(mapperClass).append("() {}\n\n");
        if(grammar.rules().stream().anyMatch(NestedCaptures::enabled)) sb.append(NestedMapperEmitter.HELPERS);
        if(grammar.rules().stream().filter(NestedCaptures::enabled).anyMatch(rule -> NestedCaptures.captureNames(rule).stream().anyMatch(name -> NestedCaptures.field(grammar,rule,name).javaLeafType()!=null))) sb.append(NestedMapperEmitter.PROJECT_HELPERS);
        if(NestedCaptures.hasMixed(grammar)) sb.append(NestedMixedEmitter.mapper(grammar));
        // Span layers of the current mapping call. SourceMappedAst snapshots freeze the layers they
        // reference instead of copying every span, so later registrations open a new layer and the
        // next mapping call starts from an empty layer; a snapshot therefore never changes after
        // construction. Keys are always freshly created objects, so entries are never overwritten.
        sb.append("    private static SpanLayer NODE_SOURCE_SPANS = new SpanLayer(null);\n\n");
        sb.append("    /**\n");
        sb.append("     * One layer of the current mapping generation's source spans. Taking a SourceMappedAst\n");
        sb.append("     * snapshot freezes the top layer; later registrations open a new layer on top of it, so a\n");
        sb.append("     * snapshot's layers are never mutated again and can be read without the mapper lock.\n");
        sb.append("     * Lookups walk from the newest layer down; keys are fresh objects, so there are no overrides.\n");
        sb.append("     */\n");
        sb.append("    private static final class SpanLayer {\n");
        sb.append("        private final java.util.IdentityHashMap<Object, int[]> spans = new java.util.IdentityHashMap<>();\n");
        sb.append("        private final SpanLayer parent;\n");
        sb.append("        private boolean frozen;\n\n");
        sb.append("        private SpanLayer(SpanLayer parent) {\n");
        sb.append("            this.parent = parent;\n");
        sb.append("        }\n\n");
        sb.append("        int[] get(Object node) {\n");
        sb.append("            for (SpanLayer layer = this; layer != null; layer = layer.parent) {\n");
        sb.append("                int[] span = layer.spans.get(node);\n");
        sb.append("                if (span != null) return span;\n");
        sb.append("            }\n");
        sb.append("            return null;\n");
        sb.append("        }\n");
        sb.append("    }\n\n");
        // Per-parse memo of token -> mapped AST node; see mapToken. Cleared at the start of parse().
        // (tinyexpression #49)
        sb.append("    private static final java.util.IdentityHashMap<Token, ").append(astClass).append("> MAP_MEMO =\n");
        sb.append("        new java.util.IdentityHashMap<>();\n\n");
        // Per-parse memo of token -> best mapped token in its subtree; see findBestMappedToken.
        sb.append("    private static final java.util.IdentityHashMap<Token, MappingCandidate> BEST_MEMO =\n");
        sb.append("        new java.util.IdentityHashMap<>();\n\n");

        String rootClassName = rootRule.filter(r -> !EnumSchema.isEnum(r)).flatMap(MapperElementUtil::getMappingAnnotation)
            .map(m -> astClass + "." + m.className())
            .orElse(astClass);

        // ----- Entry Point -----
        emitEntryPoint(sb, grammar, astClass, parsersClass, rootClassName, rootRule);

        // The trivia chain around a repeated nested value is not a level of the source shape.
        String depthStep = NestedCaptures.readsTrivia(grammar) ? "mappedDepthStep(token)" : "1";
        if (NestedCaptures.readsTrivia(grammar))
            sb.append("    private static int mappedDepthStep(Token token) {\n        return token.parser instanceof ")
                .append(parsersClass).append(".__NestedItem ? 0 : 1;\n    }\n\n");
        sb.append(MapperRuleEmitter.emitMappedTree(astClass,
            grammar.rules().stream().anyMatch(MapperElementUtil::isSkipped), depthStep));

        sb.append("    /** Bounded editor-only EOF repair. Captures crossing inserted syntax stay synthetic. */\n");
        sb.append("    public static synchronized org.unlaxer.editor.EditorCst parseEditorCst(String source, List<String> completions, org.unlaxer.editor.EditorCst.Options options) {\n");
        sb.append("        return org.unlaxer.editor.EditorCst.parse(source, ").append(parsersClass).append(".getRootParser(), completions,\n");
        sb.append("            parser -> {\n");
        for (RuleDecl rule : grammar.rules()) {
            sb.append("                if (parser instanceof ").append(parsersClass).append(".").append(rule.name()).append("Parser) return \"").append(rule.name()).append("\";\n");
        }
        for (RuleDecl rule : grammar.rules()) {
            if (ParserRuleEmitter.findRecoveryAnnotation(rule).isPresent()) {
                sb.append("                if (parser instanceof ").append(parsersClass).append(".").append(rule.name()).append("RecoveryParser) return \"").append(rule.name()).append("\";\n");
            }
        }
        sb.append("                return null;\n            },\n");
        sb.append("            parser -> parser instanceof ").append(parsersClass).append(".__CaptureBinding binding ? binding.captureBindings().stream().map(" + mapperClass + "::editorCaptureName).filter(java.util.Objects::nonNull).toList() : List.of(), options);\n    }\n\n");

        sb.append("    private static String editorCaptureName(String binding) {\n        return switch (binding) {\n");
        for (RuleDecl rule : grammar.rules()) {
            new CaptureBindingPlan(rule).namesBySite().forEach((identity, name) ->
                sb.append("            case \"").append(identity).append("\" -> \"").append(name).append("\";\n"));
        }
        sb.append("            default -> null;\n        };\n    }\n\n");

        sb.append(RecoveredMapperEmitter.mapper(grammar, astClass, parsersClass, mapperClass));

        // ----- mapToken -----
        sb.append(MapperRuleEmitter.emitMapTokenMethod(astClass, parsersClass, allMappingRules));

        // ----- findBestMappedToken -----
        sb.append(MapperRuleEmitter.emitFindBestMappedToken(astClass, parsersClass,
            grammar.rules().stream().filter(MapperElementUtil::isSkipped).map(RuleDecl::name).toList(), depthStep));

        // ----- mapTransparentValue (heterogeneous @value node resolution) -----
        sb.append(MapperRuleEmitter.emitMapTransparentValue(astClass,
            grammar.rules().stream().anyMatch(MapperElementUtil::isSkipped), grammar.rules().stream().anyMatch(EnumSchema::isEnum)));

        boolean hasTypeof = grammar.rules().stream().anyMatch(rule -> !TypeofConstraints.collect(rule).isEmpty());
        if (hasTypeof || grammar.rules().stream().anyMatch(EnumSchema::isEnum)) {
            sb.append("    private static Class<?> semanticType(Object value) {\n");
            if (grammar.rules().stream().anyMatch(EnumSchema::isEnum))
                sb.append("        if (value instanceof ").append(astClass).append(".EnumValue item) return item.value().getDeclaringClass();\n");
            if (NestedCaptures.hasMixed(grammar)) {
                sb.append("        if (value instanceof ").append(astClass).append(".NestedValue.Text) return java.lang.String.class;\n")
                    .append("        if (value instanceof ").append(astClass).append(".NestedValue.Integer) return java.lang.Integer.class;\n")
                    .append("        if (value instanceof ").append(astClass).append(".NestedValue.Node item) return semanticType(item.value());\n");
                if (NestedCaptures.hasMixedContainers(grammar))
                    sb.append("        if (value instanceof ").append(astClass).append(".NestedValue.Optional) return java.util.Optional.class;\n")
                        .append("        if (value instanceof ").append(astClass).append(".NestedValue.List) return java.util.List.class;\n");
                for (RuleDecl rule : grammar.rules()) if (EnumSchema.isEnum(rule))
                    sb.append("        if (value instanceof ").append(astClass).append(".NestedValue.Enum").append(rule.name()).append(" item) return item.value().getDeclaringClass();\n");
            }
            sb.append("        if (value instanceof java.util.List<?>) return java.util.List.class;\n")
                .append("        if (value instanceof java.util.Optional<?>) return java.util.Optional.class;\n")
                .append("        return value instanceof Enum<?> item ? item.getDeclaringClass() : value.getClass();\n    }\n\n");
        }
        if (hasTypeof) {
            sb.append("    private static int[] typeofSpan(Token token, java.util.Set<String> bindings, Object value) {\n")
                .append("        int start = Integer.MAX_VALUE, end = -1;\n")
                .append("        boolean empty = value instanceof List<?> list && list.isEmpty() || value instanceof Optional<?> option && option.isEmpty();\n")
                .append("        for (CaptureOccurrence occurrence : empty ? java.util.List.<CaptureOccurrence>of() : findCaptureOccurrences(token, bindings)) {\n")
                .append("            Token site = occurrence.token();\n")
                .append("            int at = site.source.offsetFromRoot().value();\n")
                .append("            start = Math.min(start, at); end = Math.max(end, at + site.source.codePointLength().value());\n")
                .append("        }\n")
                .append("        if (end < 0) { start = token.source.offsetFromRoot().value(); end = start + token.source.codePointLength().value(); }\n")
                .append("        return new int[]{start, end};\n    }\n\n");
        }
        if (grammar.rules().stream().anyMatch(EnumSchema::isEnum)) {
            sb.append("    private static Object directEnumValue(Token token) {\n        if (token == null) return null;\n");
            for (RuleDecl rule : grammar.rules()) if (EnumSchema.isEnum(rule)) sb.append("        if (token.parser instanceof ")
                .append(parsersClass).append(".").append(rule.name()).append("Parser) return registerNodeSourceSpan(new ")
                .append(astClass).append(".EnumValue(").append(astClass).append(".").append(rule.name())
                .append(".fromText(tokenTextCompat(token))), token);\n");
            sb.append("        return null;\n    }\n    private static Object findEnumValue(Token token) {\n        guardVisit(token);\n        if (token == null) return null;\n");
            if (grammar.rules().stream().anyMatch(MapperElementUtil::isSkipped)) sb.append("        if (isSkippedRuleToken(token)) return null;\n");
            sb.append("        Object direct = directEnumValue(token); if (direct != null) return direct;\n");
            for (String name : mappedClassByRuleName.keySet()) if (!EnumSchema.isEnum(ruleByName.get(name))) {
                sb.append("        if (token.parser instanceof ").append(parsersClass).append(".").append(name).append("Parser) return null;\n");
            }
            sb.append("        for (Token child : token.filteredChildren) { Object value = findEnumValue(child); if (value != null) return value; }\n        return null;\n    }\n\n");
        }

        // ----- Mapping Methods -----
        sb.append(MapperRuleEmitter.emitMappingMethods(grammar, astClass, parsersClass,
            mappingRules, allMappingRules, mappedClassByRuleName, tokenDeclByName, ruleByName));

        // ----- Utilities -----
        sb.append(MapperRuleEmitter.emitUtilities(parsersClass, mappedClassByRuleName.keySet()));
        if (hasTypeof || grammar.rules().stream().anyMatch(rule -> !MapperElementUtil.isSkipped(rule)
                && (!SemanticCardinality.associative(rule) || NestedCaptures.enabled(rule))
                && MapperElementUtil.getMappingAnnotation(rule).isPresent())) {
            sb.append(MapperRuleEmitter.emitCaptureOccurrenceUtilities(parsersClass, ruleByName.keySet()));
        }
        if (new SemanticCardinality(grammar).enabled()) {
            sb.append(MapperRuleEmitter.emitSemanticUtilities(grammar, parsersClass));
        }

        sb.append("}\n");

        return new GeneratedSource(packageName, mapperClass, sb.toString());
    }

    /**
     * parse() エントリポイントを生成する。
     */
    private void emitEntryPoint(StringBuilder sb, GrammarDecl grammar,
            String astClass, String parsersClass, String rootClassName,
            Optional<RuleDecl> rootRule) {

        boolean mayRecover = mayRecover(grammar);

        sb.append("    // =========================================================================\n");
        sb.append("    // Entry Point\n");
        sb.append("    // =========================================================================\n\n");
        sb.append("    private static final boolean DEFERRED_DIAGNOSTICS_SAFE =\n");
        sb.append("        org.unlaxer.context.DiagnosticsSafety.isDeferredDiagnosticsSafe(")
            .append(parsersClass).append(".getRootParser());\n\n");
        sb.append("""
                /** Parser diagnostics only: offsets are Unicode code points, not UTF-16 indices. */
                public record ParseDiagnostic(String kind, int offset, List<String> expected,
                        int farthestOffset, List<String> farthestExpected) {
                    public ParseDiagnostic {
                        expected = List.copyOf(expected);
                        farthestExpected = List.copyOf(farthestExpected);
                    }
                }

                /**
                 * Validates full-input parsing without mapping or clearing retained source maps.
                 * Empty means parser acceptance, not successful AST mapping or evaluation.
                 * Native syntax hints are backend-specific; trailing input always expects end of input.
                 * AUTO defers diagnostics only when every reachable parser is declared safe.
                 * DETAILED_ON_FAILURE retries failures in a fresh DETAILED context with the same memo policy.
                 * Custom parsers must not depend on diagnostics and must be safe to run twice.
                 */
                public static synchronized Optional<ParseDiagnostic> diagnose(String source) {
            """);
        sb.append("        return diagnose(source, ParseOptions.DEFAULT);\n");
        sb.append("    }\n\n");
        sb.append("    public static synchronized Optional<ParseDiagnostic> diagnose(String source, ParseOptions options) {\n");
        sb.append("        options = options.resolveDiagnostics(DEFERRED_DIAGNOSTICS_SAFE);\n");
        sb.append("        Parser rootParser = ").append(parsersClass).append(".getRootParser();\n");
        sb.append("""
                    try (ParseContext context = ParseContext.withOptions(createRootSourceCompat(source), options)) {
                        Parsed parsed = rootParser.parse(context);
                        int consumed = consumedLengthCompat(context, source);
                        if (parsed.isSucceeded() && consumed == source.length()) {
            """);
        if (mayRecover) sb.append("""
                            var recoveries = org.unlaxer.parser.combinator.RecoveryDiagnostic.from(context);
                            if (!recoveries.isEmpty()) {
                                var first = recoveries.get(0);
                                return Optional.of(new ParseDiagnostic("recovery", first.start(),
                                    List.of(first.message()), first.end(), List.of()));
                            }
            """);
        sb.append("""
                            return Optional.empty();
                        }
                        if (options.diagnostics() == ParseOptions.Diagnostics.DETAILED) {
                            return Optional.of(failureDiagnostic(source, context, parsed));
                        }
                    } catch (org.unlaxer.context.ParseLimitException limit) {
                        // Only a DETAILED pass knows the syntax failures found before the limit.
                        if (options.diagnostics() == ParseOptions.Diagnostics.DETAILED) throw limit;
                    }
                    // Close the first context before retrying with a fresh memo table and state.
                    return diagnose(source, options.withDiagnostics(ParseOptions.Diagnostics.DETAILED));
                }

                private static ParseDiagnostic failureDiagnostic(String source, ParseContext context, Parsed parsed) {
            """);
        if(SemanticPredicates.enabled(grammar)) sb.append("""
                    var predicateFailure = org.unlaxer.context.SemanticPredicateBindings.failure(context);
                    if (predicateFailure.isPresent()) {
                        var failure = predicateFailure.get();
                        return new ParseDiagnostic(failure.kind(), failure.start(), List.of(failure.expected()),
                            failure.start(), List.of(failure.expected()));
                    }
            """);
        if(NamePredicates.enabled(grammar)) sb.append("""
                    var nameFailure = org.unlaxer.context.NameResolution.failure(context);
                    if (nameFailure.isPresent()) {
                        var failure = nameFailure.get();
                        return new ParseDiagnostic(failure.kind(), failure.start(), List.of(failure.expected()),
                            failure.start(), List.of(failure.expected()));
                    }
            """);
        // Only grammars using COMMIT / LABEL / CATCH (#700) change; others keep their output.
        if (RaisingOperators.used(grammar)) sb.append("""
                    var raised = context.getRaisedFailure();
                    if (raised.isPresent()) {
                        // Committed / labeled failures (#700) are structural final errors.
                        var failure = raised.get();
                        return new ParseDiagnostic(failure.isCommit() ? "commit" : "label", failure.offset(),
                            List.of(failure.message()), failure.offset(), List.of(failure.message()));
                    }
            """);
        sb.append("""
                    var nativeFailure = context.getParseFailureDiagnostics();
                    List<String> hints = nativeFailure.getExpectedTokens().stream().sorted().toList();
                    int farthest = nativeFailure.getFarthestOffset();
                    if (parsed.isSucceeded()) {
                        int offset = source.codePointCount(0, consumedLengthCompat(context, source));
                        return new ParseDiagnostic("trailing_input", offset, List.of("end of input"), farthest, hints);
                    }
            """);
        if (grammar.rules().stream().anyMatch(rule -> rule.annotations().stream().anyMatch(
                org.unlaxer.dsl.bootstrap.UBNFAST.UniqueLongestChoiceAnnotation.class::isInstance))) {
            sb.append("""
                    String kind = hints.contains("unique longest alternative") ? "ambiguity"
                        : hints.contains("nonempty unique longest alternative") ? "empty_choice"
                        : hints.contains("2 to 64 unique longest alternatives") ? "choice_limit" : "syntax";
                    return new ParseDiagnostic(kind, farthest, hints, farthest, hints);
            """);
        } else {
            sb.append("        return new ParseDiagnostic(\"syntax\", farthest, hints, farthest, hints);\n");
        }
        sb.append("""
                }

            """);
        if(NamePredicates.enabled(grammar)) sb.append(nameSnapshotEntryPoints(astClass,rootClassName,parsersClass,mayRecover));
        if(SemanticPredicates.enabled(grammar)) sb.append(predicateEntryPoints(astClass,rootClassName,parsersClass,mayRecover));
        sb.append("    /** Selected parse-tree token and its generated AST mapping. */\n");
        sb.append("    public record MappedAst(Token token, ").append(astClass).append(" ast) {}\n\n");
        sb.append("    /** Immutable identity-based source map; offsets are code points, end exclusive. */\n");
        sb.append("    public static final class SourceMappedAst<T extends ").append(astClass).append("> {\n");
        sb.append("        private final T ast;\n");
        sb.append("        private final SpanLayer spans;\n\n");
        sb.append("        private SourceMappedAst(T ast) {\n");
        sb.append("            this(ast, NODE_SOURCE_SPANS);\n");
        sb.append("            // Owns the current layers by freezing them: later registrations and later parses\n");
        sb.append("            // write to new layers, so this snapshot never changes and needs no copy.\n");
        sb.append("            spans.frozen = true;\n");
        sb.append("        }\n\n");
        sb.append("        private SourceMappedAst(T ast, SpanLayer spans) {\n");
        sb.append("            this.ast = ast;\n");
        sb.append("            this.spans = spans;\n");
        sb.append("        }\n\n");
        sb.append("        public T ast() { return ast; }\n\n");
        sb.append("        public Optional<int[]> sourceSpanOf(Object node) {\n");
        sb.append("            int[] span = spans.get(node);\n");
        sb.append("            return span == null ? Optional.empty() : Optional.of(span.clone());\n");
        sb.append("        }\n");
        sb.append("    }\n\n");
        sb.append("    /** Retains source spans across subsequent parses. Synthetic nodes may have no span. */\n");
        sb.append("    public static synchronized SourceMappedAst<").append(rootClassName).append("> parseWithSourceMap(String source) {\n");
        sb.append("        return new SourceMappedAst<>(parse(source));\n");
        sb.append("    }\n\n");
        sb.append("    public static synchronized SourceMappedAst<").append(astClass).append("> mapParsedTokenWithSourceMap(Token token) {\n");
        sb.append("        return new SourceMappedAst<>(mapParsedToken(token).ast());\n");
        sb.append("    }\n\n");
        if (ParserScopeEmitter.declares(grammar)) {
            String scoped = "org.unlaxer.dsl.runtime.ScopeTree.Scoped<SourceMappedAst<" + astClass + ">>";
            sb.append("    /** Maps a committed root with the scope snapshot of the same parse; both outlive it. */\n");
            sb.append("    public static synchronized ").append(scoped).append(" mapParsedTokenWithScopes(Token token) {\n");
            sb.append("        return new org.unlaxer.dsl.runtime.ScopeTree.Scoped<>(mapParsedTokenWithSourceMap(token), ")
                .append(parsersClass).append(".scopeTree(token));\n");
            sb.append("    }\n\n");
        }
        sb.append("    /** Maps an alternate parser entry and retains its identity-based source snapshot. */\n");
        sb.append("    public static synchronized SourceMappedAst<").append(astClass).append("> mapSubtreeTokenWithSourceMap(Token token) {\n");
        sb.append("        return new SourceMappedAst<>(mapSubtreeToken(token).ast());\n");
        sb.append("    }\n\n");
        sb.append("    /** Selected token and the identity-based source snapshot from the same mapping. */\n");
        sb.append("    public record SourceMappedSelection(Token token, SourceMappedAst<").append(astClass)
            .append("> sourceMap) {}\n\n");
        sb.append("    public static SourceMappedSelection selectParsedTokenWithSourceMap(Token token) {\n");
        sb.append("        return selectParsedTokenWithSourceMap(token, null);\n");
        sb.append("    }\n\n");
        sb.append("    /**\n");
        sb.append("     * Selects once using mapParsedToken's preferred-type and root-validation contract.\n");
        sb.append("     * Mapping and snapshot capture share the mapper lock; later parses cannot replace these spans.\n");
        sb.append("     * The caller may inspect the selected token to enforce whole-source coverage.\n");
        sb.append("     * Retain the actual parser input separately when extracting text from code-point spans.\n");
        sb.append("     */\n");
        sb.append("    public static synchronized SourceMappedSelection selectParsedTokenWithSourceMap(Token token, String preferredAstSimpleName) {\n");
        sb.append("        MappedAst selected = mapParsedToken(token, preferredAstSimpleName);\n");
        sb.append("        return new SourceMappedSelection(selected.token(), new SourceMappedAst<>(selected.ast()));\n");
        sb.append("    }\n\n");
        sb.append("    public static SourceMappedSelection selectSubtreeTokenWithSourceMap(Token token) {\n");
        sb.append("        return selectSubtreeTokenWithSourceMap(token, null);\n");
        sb.append("    }\n\n");
        sb.append("    /**\n");
        sb.append("     * Maps an explicitly selected parser entry without requiring the grammar's @root token.\n");
        sb.append("     * Mapping and snapshot capture share the mapper lock; later parses cannot replace these spans.\n");
        sb.append("     * Use this only for a committed token produced by an intentional alternate parser entry.\n");
        sb.append("     * The token must belong to this generated grammar and contain a mapped node.\n");
        sb.append("     * The caller must verify full-input consumption before calling this method.\n");
        sb.append("     */\n");
        sb.append("    public static synchronized SourceMappedSelection selectSubtreeTokenWithSourceMap(Token token, String preferredAstSimpleName) {\n");
        sb.append("        MappedAst selected = mapSubtreeToken(token, preferredAstSimpleName);\n");
        sb.append("        return new SourceMappedSelection(selected.token(), new SourceMappedAst<>(selected.ast()));\n");
        sb.append("    }\n\n");
        sb.append("    /** Maps an already parsed token tree without accessing mapper internals. */\n");
        sb.append("    public static MappedAst mapParsedToken(Token rootToken) {\n");
        sb.append("        return mapParsedToken(rootToken, null);\n");
        sb.append("    }\n\n");
        sb.append("    /**\n");
        sb.append("     * Maps an already parsed token tree, preferring an AST type by simple name.\n");
        sb.append("     * The returned token is the token selected for the returned AST.\n");
        sb.append("     * A mapped grammar root must be present as the input token itself.\n");
        sb.append("     * Use the committed parser root, not a choice's root-stripped Parsed token.\n");
        sb.append("     */\n");
        sb.append("    public static synchronized MappedAst mapParsedToken(Token rootToken, String preferredAstSimpleName) {\n");
        sb.append("        return guardedMapping(rootToken, () -> {\n");
        sb.append("            validateParsedRoot(rootToken);\n");
        sb.append("            return mapTokenTree(rootToken, preferredAstSimpleName);\n");
        sb.append("        });\n");
        sb.append("    }\n\n");
        sb.append("    /** Maps once for repeated selection; uses mapParsedToken's committed-root validation. */\n");
        sb.append("    public static synchronized MappedTree mapParsedTree(Token rootToken) {\n");
        sb.append("        return guardedMapping(rootToken, () -> {\n");
        sb.append("            validateParsedRoot(rootToken);\n");
        sb.append("            return mapTree(rootToken);\n");
        sb.append("        });\n");
        sb.append("    }\n\n");
        sb.append("    private static void validateParsedRoot(Token rootToken) {\n");
        sb.append("        if (rootToken == null) {\n");
        sb.append("            throw new IllegalArgumentException(\"rootToken must not be null\");\n");
        sb.append("        }\n");
        if (mayRecover) sb.append("        rejectRecoveredSyntax(rootToken);\n");
        if (rootRule.isPresent() && MapperElementUtil.getMappingAnnotation(rootRule.get()).isPresent()) {
            String ruleName = rootRule.get().name();
            boolean recoveredRoot = ParserRuleEmitter.findRecoveryAnnotation(rootRule.get()).isPresent();
            sb.append("        if (rootToken.parser.getClass() != ").append(parsersClass).append(".")
                .append(ruleName).append("Parser.class");
            if (recoveredRoot) sb.append(" && rootToken.parser.getClass() != ")
                .append(parsersClass).append(".").append(ruleName).append("RecoveryParser.class");
            sb.append(") {\n");
            sb.append("            throw new IllegalArgumentException(\"Mapped root token is missing for ")
                .append(ruleName).append("; pass the committed parser root from ParseContext.getCurrent().getTokens(), not a root-stripped token\");\n");
            sb.append("        }\n");
        }
        sb.append("    }\n\n");
        sb.append("    /** Maps a committed token from an intentional alternate parser entry. */\n");
        sb.append("    public static MappedAst mapSubtreeToken(Token subtreeToken) {\n");
        sb.append("        return mapSubtreeToken(subtreeToken, null);\n");
        sb.append("    }\n\n");
        sb.append("    /** Maps a committed alternate-entry token, preferring an AST type by simple name. */\n");
        sb.append("    public static synchronized MappedAst mapSubtreeToken(Token subtreeToken, String preferredAstSimpleName) {\n");
        sb.append("        return guardedMapping(subtreeToken, () -> {\n");
        sb.append("            validateSubtreeToken(subtreeToken);\n");
        sb.append("            return mapTokenTree(subtreeToken, preferredAstSimpleName);\n");
        sb.append("        });\n");
        sb.append("    }\n\n");
        sb.append("    /**\n");
        sb.append("     * Maps a committed alternate-entry token once for repeated selection.\n");
        sb.append("     * Uses mapSubtreeToken's generated-rule validation; callers must verify full-input consumption.\n");
        sb.append("     */\n");
        sb.append("    public static synchronized MappedTree mapSubtreeTree(Token subtreeToken) {\n");
        sb.append("        return guardedMapping(subtreeToken, () -> {\n");
        sb.append("            validateSubtreeToken(subtreeToken);\n");
        sb.append("            return mapTree(subtreeToken);\n");
        sb.append("        });\n");
        sb.append("    }\n\n");
        sb.append("    private static void validateSubtreeToken(Token subtreeToken) {\n");
        sb.append("        if (subtreeToken == null) {\n");
        sb.append("            throw new IllegalArgumentException(\"subtreeToken must not be null\");\n");
        sb.append("        }\n");
        if (mayRecover) sb.append("        rejectRecoveredSyntax(subtreeToken);\n");
        sb.append("        if (!isGeneratedRuleToken(subtreeToken)) {\n");
        sb.append("            throw new IllegalArgumentException(\"subtreeToken must be produced by a rule parser from this generated grammar\");\n");
        sb.append("        }\n");
        sb.append("    }\n\n");
        if (mayRecover) {
            sb.append("    private static void rejectRecoveredSyntax(Token token) {\n");
            sb.append("        if (MAPPING_GUARD.hasRecoveredSyntax()) {\n");
            sb.append("            throw new IllegalArgumentException(\"cannot map recovered syntax\");\n");
            sb.append("        }\n");
            sb.append("    }\n\n");
        }
        sb.append("    private static boolean isGeneratedRuleToken(Token token) {\n");
        sb.append("        if (token.parser == null) return false;\n");
        sb.append("        Class<?> parserClass = token.parser.getClass();\n");
        sb.append("        return ");
        if (grammar.rules().isEmpty()) sb.append("false");
        for (int i = 0; i < grammar.rules().size(); i++) {
            RuleDecl rule = grammar.rules().get(i);
            if (i > 0) sb.append("\n            || ");
            sb.append("parserClass == ").append(parsersClass).append(".")
                .append(rule.name()).append("Parser.class");
            if (ParserRuleEmitter.findRecoveryAnnotation(rule).isPresent()) {
                sb.append("\n            || parserClass == ").append(parsersClass).append(".")
                    .append(rule.name()).append("RecoveryParser.class");
            }
        }
        sb.append(";\n");
        sb.append("    }\n\n");
        sb.append("    /** Starts a mapping call: a fresh span layer (snapshots keep the old ones) and empty memos. */\n");
        sb.append("    private static void resetMappingMemos() {\n");
        sb.append("        NODE_SOURCE_SPANS = new SpanLayer(null);\n");
        sb.append("        MAP_MEMO.clear();\n");
        sb.append("        BEST_MEMO.clear();\n");
        sb.append("    }\n\n");
        sb.append("""
                private static org.unlaxer.mapper.MappingGuard MAPPING_GUARD;
                private static void guardVisit(Token token) {
                    if (MAPPING_GUARD != null) MAPPING_GUARD.visit(token);
                }
                private static <T> T guardedMapping(Token token, java.util.function.Supplier<T> operation) {
                    resetMappingMemos();
                    // Public entry validators retain their root/subtree null argument contract.
                    if (token == null) return operation.get();
                    MAPPING_GUARD = org.unlaxer.mapper.MappingGuard.prepare(token);
                    try { return operation.get(); }
                    catch (RuntimeException failure) { resetMappingMemos(); throw failure; }
                    finally { MAPPING_GUARD = null; }
                }

            """);
        sb.append("    private static MappedAst mapTokenTree(Token token, String preferredAstSimpleName) {\n");
        sb.append("        // Every public mapping call maps afresh: callers may rely on distinct AST instances and on\n");
        sb.append("        // a snapshot that resolves only the nodes of its own mapping.\n");
        sb.append("        Token selectedToken = findBestMappedToken(token, preferredAstSimpleName);\n");
        sb.append("        if (selectedToken == null) {\n");
        sb.append("            throw new IllegalArgumentException(\"No mapped node found in token tree\");\n");
        sb.append("        }\n");
        sb.append("        ").append(astClass).append(" mapped = mapToken(selectedToken);\n");
        sb.append("        if (mapped == null) {\n");
        sb.append("            throw new IllegalArgumentException(\"Selected token could not be mapped\");\n");
        sb.append("        }\n");
        sb.append("        return new MappedAst(selectedToken, mapped);\n");
        sb.append("    }\n\n");
        sb.append("    public static ").append(rootClassName).append(" parse(String source) {\n");
        sb.append("        return parse(source, (String) null, ParseOptions.DEFAULT);\n");
        sb.append("    }\n\n");
        sb.append("    public static ").append(rootClassName).append(" parseWithOptions(String source, ParseOptions options) {\n");
        sb.append("        return parse(source, null, options);\n");
        sb.append("    }\n\n");
        sb.append("    public static synchronized ").append(rootClassName).append(" parse(String source, String preferredAstSimpleName) {\n");
        sb.append("        return parse(source, preferredAstSimpleName, ParseOptions.DEFAULT);\n");
        sb.append("    }\n\n");
        sb.append("    public static synchronized ").append(rootClassName).append(" parse(String source, String preferredAstSimpleName, ParseOptions options) {\n");
        sb.append("        resetMappingMemos();\n");
        sb.append("        options = options.resolveDiagnostics(DEFERRED_DIAGNOSTICS_SAFE);\n");
        sb.append("        Parser rootParser = ").append(parsersClass).append(".getRootParser();\n");
        sb.append("        ParseContext context = ParseContext.withOptions(createRootSourceCompat(source), options);\n");
        sb.append("        Parsed parsed = null;\n");
        sb.append("        Token rootToken = null;\n");
        if (mayRecover) sb.append("        boolean recovered = false;\n");
        sb.append("        try {\n");
        sb.append("            parsed = rootParser.parse(context);\n");
        if (mayRecover) sb.append("            recovered = !org.unlaxer.parser.combinator.RecoveryDiagnostic.from(context).isEmpty();\n");
        // ChoiceInterface returns its winning child's Parsed, while commit stores the
        // actual mapped choice wrapper in the context. Retain that root before closing.
        sb.append("            if (parsed.isSucceeded()) {\n");
        sb.append("                rootToken = parsed.getRootToken(false);\n");
        sb.append("                for (Token committed : context.getCurrent().getTokens()) {\n");
        sb.append("                    if (committed.parser == rootParser) {\n");
        sb.append("                        rootToken = committed;\n");
        sb.append("                        break;\n");
        sb.append("                    }\n");
        sb.append("                }\n");
        sb.append("            }\n");
        sb.append("        } catch (org.unlaxer.context.ParseLimitException limit) {\n");
        sb.append("            // Only a DETAILED pass knows the syntax failures found before the limit.\n");
        sb.append("            if (options.diagnostics() == ParseOptions.Diagnostics.DETAILED) throw limit;\n");
        sb.append("        } finally {\n");
        sb.append("            context.close();\n");
        sb.append("        }\n");
        sb.append("        if (parsed == null) {\n");
        sb.append("            return parse(source, preferredAstSimpleName, options.withDiagnostics(ParseOptions.Diagnostics.DETAILED));\n");
        sb.append("        }\n");
        sb.append("        int consumed = consumedLengthCompat(context, source);\n");
        if (mayRecover) sb.append("        if (recovered) throw new IllegalArgumentException(\"cannot map recovered syntax\");\n");
        sb.append("        if ((!parsed.isSucceeded() || consumed != source.length())\n");
        sb.append("                && options.diagnostics() == ParseOptions.Diagnostics.DETAILED_ON_FAILURE) {\n");
        sb.append("            return parse(source, preferredAstSimpleName, options.withDiagnostics(ParseOptions.Diagnostics.DETAILED));\n");
        sb.append("        }\n");
        sb.append("        if (!parsed.isSucceeded()) {\n");
        sb.append("            throw new IllegalArgumentException(\"Parse failed: \" + source + \"; \" + failureDiagnostic(source, context, parsed));\n");
        sb.append("        }\n");
        sb.append("        if (consumed != source.length()) {\n");
        sb.append("            throw new IllegalArgumentException(\"Parse failed at offset \" + consumed + \": \" + source + \"; \" + failureDiagnostic(source, context, parsed));\n");
        sb.append("        }\n");
        // Capture-site metadata includes successful zero-width matches. The generic reducer
        // drops empty children and mutates the CST, so typed mapping must use the original tree.

        sb.append("        final Token committedRoot = rootToken;\n");
        sb.append("        return guardedMapping(committedRoot, () -> {\n");
        if (rootRule.isPresent() && MapperElementUtil.getMappingAnnotation(rootRule.get()).isPresent()) {
            RuleDecl rr = rootRule.get();
            String rootParserClass = parsersClass + "." + rr.name() + "Parser.class";
            String rootMappingClass = MapperElementUtil.getMappingAnnotation(rr).orElseThrow().className();
            sb.append("        Token mappingRoot = committedRoot;\n");
            sb.append("        if (mappingRoot.parser.getClass() != ").append(rootParserClass).append(") {\n");
            sb.append("            mappingRoot = findFirstDescendant(mappingRoot, ").append(rootParserClass).append(");\n");
            sb.append("        }\n");
            sb.append("        if (mappingRoot == null) {\n");
            sb.append("            throw new IllegalArgumentException(\"Root mapping token not found for ").append(rr.name()).append("\");\n");
            sb.append("        }\n");
            sb.append("        return to").append(rootMappingClass).append("(mappingRoot);\n");
        } else if (rootRule.isPresent() && MapperElementUtil.isSkipped(rootRule.get())) {
            sb.append("        throw new IllegalArgumentException(\"No mapped node found in parse tree: @skip root\");\n");
        } else {
            sb.append("        Token bestMappedToken = findBestMappedToken(committedRoot, preferredAstSimpleName);\n");
            sb.append("        ").append(astClass).append(" mapped = mapToken(bestMappedToken);\n");
            sb.append("        if (mapped == null) {\n");
            sb.append("            throw new IllegalArgumentException(\"No mapped node found in parse tree\");\n");
            sb.append("        }\n");
            sb.append("        return (").append(rootClassName).append(") mapped;\n");
        }
        sb.append("        });\n");
        sb.append("    }\n\n");
    }


    private static String predicateEntryPoints(String astClass, String rootClassName, String parsersClass, boolean mayRecover) {
        return """
                /** Pure named postconditions; every diagnostic retry uses the same registry snapshot. */
                public static synchronized Optional<ParseDiagnostic> diagnoseWithPredicates(String source,
                        java.util.Map<String, java.util.function.Predicate<org.unlaxer.context.SemanticPredicateBindings.Candidate>> predicates,
                        ParseOptions options) {
                    var snapshot = java.util.Map.copyOf(predicates);
                    options = options.resolveDiagnostics(DEFERRED_DIAGNOSTICS_SAFE);
                    while (true) {
                        try (ParseContext context = ParseContext.withOptions(createRootSourceCompat(source), options)) {
                            org.unlaxer.context.SemanticPredicateBindings.install(context, snapshot);
                            Parsed parsed = %s.getRootParser().parse(context);
                            if (parsed.isSucceeded() && consumedLengthCompat(context, source) == source.length()) {
                                %s
                                return Optional.empty();
                            }
                            if (org.unlaxer.context.SemanticPredicateBindings.failure(context).isPresent()
                                    || options.diagnostics() == ParseOptions.Diagnostics.DETAILED)
                                return Optional.of(failureDiagnostic(source, context, parsed));
                        } catch (org.unlaxer.context.ParseLimitException limit) {
                            if (options.diagnostics() == ParseOptions.Diagnostics.DETAILED) throw limit;
                        }
                        options = options.withDiagnostics(ParseOptions.Diagnostics.DETAILED);
                    }
                }

                public static synchronized %s parseWithPredicates(String source,
                        java.util.Map<String, java.util.function.Predicate<org.unlaxer.context.SemanticPredicateBindings.Candidate>> predicates,
                        ParseOptions options) {
                    return (%s) parseWithPredicatesAndSourceMap(source, predicates, options).ast();
                }

                public static synchronized SourceMappedAst<%s> parseWithPredicatesAndSourceMap(String source,
                        java.util.Map<String, java.util.function.Predicate<org.unlaxer.context.SemanticPredicateBindings.Candidate>> predicates,
                        ParseOptions options) {
                    var snapshot = java.util.Map.copyOf(predicates);
                    options = options.resolveDiagnostics(DEFERRED_DIAGNOSTICS_SAFE);
                    while (true) {
                        try (ParseContext context = ParseContext.withOptions(createRootSourceCompat(source), options)) {
                            org.unlaxer.context.SemanticPredicateBindings.install(context, snapshot);
                            Parsed parsed = %s.getRootParser().parse(context);
                            if (parsed.isSucceeded() && consumedLengthCompat(context, source) == source.length()) {
                                Token root = parsed.getRootToken(false);
                                Parser syntaxRoot = %s.getRootSyntaxParser();
                                for (Token committed : context.getCurrent().getTokens()) if (committed.parser == syntaxRoot) { root = committed; break; }
                                return mapParsedTokenWithSourceMap(root);
                            }
                            if (org.unlaxer.context.SemanticPredicateBindings.failure(context).isPresent()
                                    || options.diagnostics() == ParseOptions.Diagnostics.DETAILED)
                                throw new IllegalArgumentException("Parse failed: " + failureDiagnostic(source, context, parsed));
                        } catch (org.unlaxer.context.ParseLimitException limit) {
                            if (options.diagnostics() == ParseOptions.Diagnostics.DETAILED) throw limit;
                        }
                        options = options.withDiagnostics(ParseOptions.Diagnostics.DETAILED);
                    }
                }

            """.formatted(parsersClass, mayRecover ? """
                    var recoveries = org.unlaxer.parser.combinator.RecoveryDiagnostic.from(context);
                    if (!recoveries.isEmpty()) {
                        var first = recoveries.get(0);
                        return Optional.of(new ParseDiagnostic("recovery", first.start(),
                            List.of(first.message()), first.end(), List.of()));
                    }
                    """ : "", rootClassName, rootClassName, astClass, parsersClass, parsersClass);
    }

    private static String nameSnapshotEntryPoints(String astClass, String rootClassName, String parsersClass, boolean mayRecover) {
        return """
                /** Explicit immutable names; every diagnostic retry uses the same snapshot values. */
                public static synchronized Optional<ParseDiagnostic> diagnoseWithNameSnapshots(String source,
                        List<org.unlaxer.context.NameSnapshot> snapshots, ParseOptions options) {
                    var bindings = org.unlaxer.context.NameSnapshot.bindingsOf(snapshots);
                    options = options.resolveDiagnostics(DEFERRED_DIAGNOSTICS_SAFE);
                    while (true) {
                        try (ParseContext context = ParseContext.withBindings(createRootSourceCompat(source), bindings, options)) {
                            Parsed parsed = %s.getRootParser().parse(context);
                            if (parsed.isSucceeded() && consumedLengthCompat(context, source) == source.length()) {
                                %s
                                return Optional.empty();
                            }
                            if (org.unlaxer.context.NameResolution.failure(context).isPresent()
                                    || options.diagnostics() == ParseOptions.Diagnostics.DETAILED)
                                return Optional.of(failureDiagnostic(source, context, parsed));
                        } catch (org.unlaxer.context.ParseLimitException limit) {
                            if (options.diagnostics() == ParseOptions.Diagnostics.DETAILED) throw limit;
                        }
                        options = options.withDiagnostics(ParseOptions.Diagnostics.DETAILED);
                    }
                }

                public static synchronized %s parseWithNameSnapshots(String source,
                        List<org.unlaxer.context.NameSnapshot> snapshots, ParseOptions options) {
                    return (%s) parseWithNameSnapshotsAndSourceMap(source, snapshots, options).ast();
                }
                public static synchronized SourceMappedAst<%s> parseWithNameSnapshotsAndSourceMap(String source,
                        List<org.unlaxer.context.NameSnapshot> snapshots, ParseOptions options) {
                    var bindings = org.unlaxer.context.NameSnapshot.bindingsOf(snapshots);
                    options = options.resolveDiagnostics(DEFERRED_DIAGNOSTICS_SAFE);
                    while (true) {
                        try (ParseContext context = ParseContext.withBindings(createRootSourceCompat(source), bindings, options)) {
                            Parsed parsed = %s.getRootParser().parse(context);
                            if (parsed.isSucceeded() && consumedLengthCompat(context, source) == source.length()) {
                                Token root = parsed.getRootToken(false);
                                Parser syntaxRoot = %s.getRootSyntaxParser();
                                for (Token committed : context.getCurrent().getTokens()) if (committed.parser == syntaxRoot) { root = committed; break; }
                                return mapParsedTokenWithSourceMap(root);
                            }
                            if (org.unlaxer.context.NameResolution.failure(context).isPresent()
                                    || options.diagnostics() == ParseOptions.Diagnostics.DETAILED)
                                throw new IllegalArgumentException("Parse failed: " + failureDiagnostic(source, context, parsed));
                        } catch (org.unlaxer.context.ParseLimitException limit) {
                            if (options.diagnostics() == ParseOptions.Diagnostics.DETAILED) throw limit;
                        }
                        options = options.withDiagnostics(ParseOptions.Diagnostics.DETAILED);
                    }
                }

            """.formatted(parsersClass, mayRecover ? """
                    var recoveries = org.unlaxer.parser.combinator.RecoveryDiagnostic.from(context);
                    if (!recoveries.isEmpty()) {
                        var first = recoveries.get(0);
                        return Optional.of(new ParseDiagnostic("recovery", first.start(),
                            List.of(first.message()), first.end(), List.of()));
                    }
                    """ : "", rootClassName,rootClassName,astClass,parsersClass,parsersClass);
    }

    /** External parsers/adapters and imports may recover even without a local annotation. */
    private static boolean mayRecover(GrammarDecl grammar) {
        return !grammar.imports().isEmpty()
            || grammar.tokens().stream().anyMatch(token -> token instanceof TokenDecl.Simple
                || token instanceof TokenDecl.Adapter)
            || grammar.rules().stream().anyMatch(rule ->
                ParserRuleEmitter.findRecoveryAnnotation(rule).isPresent());
    }

    private String getPackageName(GrammarDecl grammar) {
        return grammar.settings().stream()
            .filter(s -> "package".equals(s.key()))
            .map(s -> s.value() instanceof StringSettingValue sv ? sv.value() : "")
            .findFirst()
            .orElse("generated");
    }
}
