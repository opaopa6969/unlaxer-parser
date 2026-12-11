package org.unlaxer.dsl.codegen;

import org.unlaxer.dsl.bootstrap.UBNFAST.EvalAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.StringSettingValue;

import java.util.Map;
import java.util.Optional;
import java.util.Set;

/**
 * GrammarDecl から XxxEvaluator.java を生成する。
 *
 * <p>Java 21 sealed switch（{@code --java-release 17} では instanceof 連鎖）で dispatch する abstract class を生成する。
 * DebugStrategy インターフェースと StepCounterStrategy / NOOP 実装を内包する。</p>
 *
 * <p>{@code @eval} アノテーションが付与されたルールに対しては、{@code strategy} と
 * {@code kind} に応じて具象メソッドを生成する。アノテーションが無いか
 * {@code strategy='manual'} の場合は従来どおり abstract メソッドを生成する。</p>
 */
public class EvaluatorGenerator implements CodeGenerator {

    /** Java release from which the exhaustive sealed pattern {@code switch} dispatch is emitted. */
    static final int SEALED_SWITCH_RELEASE = 21;

    private final int javaRelease;

    /** Historical output: {@code evalInternal} is an exhaustive sealed pattern {@code switch} (Java 21+). */
    public EvaluatorGenerator() {
        this(SEALED_SWITCH_RELEASE);
    }

    /**
     * @param javaRelease Java release the generated source targets. Below 21 (i.e. 17) the dispatch is an
     *     {@code instanceof} chain in the same order, which compiles with {@code --release 17}; a node
     *     type the dispatch does not know then fails at run time ({@link IllegalStateException}) instead
     *     of at compile time ({@code not.exhaustive}). Handwritten semantics are still checked at compile
     *     time through the generated abstract {@code evalXxx} methods (#311).
     */
    public EvaluatorGenerator(int javaRelease) {
        if (javaRelease < 17) {
            throw new IllegalArgumentException("javaRelease must be >= 17: " + javaRelease);
        }
        this.javaRelease = javaRelease;
    }

    @Override
    public GeneratedSource generate(GrammarDecl grammar) {
        org.unlaxer.dsl.bootstrap.RegexRetirement.requireValid(grammar);
        NestedCaptures.requireValid(grammar);
        GrammarValidator.requireValidBoundedRepeatElements(grammar);
        org.unlaxer.dsl.bootstrap.PrecedenceLevels.requireNoOverflow(grammar);
        LeftRecursionAnalysis.requireValid(grammar);
        CommonFieldSchema.build(grammar);
        EnumSchema.validate(grammar);
        TypeofConstraints.validate(grammar);
        var evaluations = EvalSchema.specifications(grammar);
        String packageName = getPackageName(grammar);
        String grammarName = grammar.name();
        String astClass = grammarName + "AST";
        String evalClass = grammarName + "Evaluator";

        // A semantic method is required for each emitted concrete record, not for
        // intermediate sum interfaces. Keep declaration order and flat API names.
        Map<String, RuleDecl> mappedRules = new java.util.LinkedHashMap<>(MappingShape.astMappings(grammar));
        var rootEnums = EnumSchema.rootEnums(grammar);
        for (var rule : grammar.rules()) if (rootEnums.containsKey(rule.name())) {
            mappedRules.put(rootEnums.get(rule.name()), EnumSchema.projection(rule,rootEnums.get(rule.name())));
        }
        Set<String> sumTypes = MappingShape.sumTypeNames(grammar);
        for (var entry : mappedRules.entrySet()) {
            if (sumTypes.contains(entry.getKey()) && Optional.ofNullable(evaluations.get(entry.getKey()))
                    .filter(EvalSchema::automatic).isPresent()) {
                throw new IllegalArgumentException("Automatic @eval requires a concrete mapping, not sum "
                    + entry.getKey() + "; annotate its variants instead");
            }
        }

        // 具象メソッドが1つでもあるかチェック（追加 abstract ヘルパーの生成判定用）
        boolean needsEvalLeaf = false;
        boolean needsApplyBinary = false;
        boolean needsResolveVariable = false;
        boolean needsConvertValue = false;

        StringBuilder sb = new StringBuilder();
        sb.append("package ").append(packageName).append(";\n\n");
        sb.append(CodeGenerator.generatedAnnotation("org.unlaxer.dsl.codegen.EvaluatorGenerator"));
        sb.append("public abstract class ").append(evalClass).append("<T> {\n\n");

        // DebugStrategy フィールドとセッター
        sb.append("    private DebugStrategy debugStrategy = DebugStrategy.NOOP;\n\n");
        sb.append("    public void setDebugStrategy(DebugStrategy strategy) {\n");
        sb.append("        this.debugStrategy = strategy;\n");
        sb.append("    }\n\n");

        // eval メソッド（public エントリーポイント）
        sb.append("    public T eval(").append(astClass).append(" node) {\n");
        sb.append("        debugStrategy.onEnter(node);\n");
        sb.append("        T result = evalInternal(node);\n");
        sb.append("        debugStrategy.onExit(node, result);\n");
        sb.append("        return result;\n");
        sb.append("    }\n\n");

        // evalInternal（sealed switch dispatch）
        if (mappedRules.isEmpty()) {
            sb.append("    private T evalInternal(").append(astClass).append(" node) {\n");
            sb.append("        throw new UnsupportedOperationException(\"No mapping classes for evaluation\");\n");
            sb.append("    }\n\n");
        } else {
            // evalInternal: Java 21+ は網羅性をコンパイラが検査する sealed switch（従来出力）。
            // --java-release 17 では switch のパターンマッチが使えないため instanceof 連鎖 (#311)。
            sb.append("    private T evalInternal(").append(astClass).append(" node) {\n");
            boolean sealedSwitch = javaRelease >= SEALED_SWITCH_RELEASE;
            if (sealedSwitch) sb.append("        return switch (node) {\n");
            for (String name : mappedRules.keySet()) {
                if (sumTypes.contains(name)) continue;
                String methodName = "eval" + MapperElementUtil.methodNameFor(name);
                if (sealedSwitch) {
                    sb.append("            case ").append(astClass).append(".").append(name)
                      .append(" n -> ").append(methodName).append("(n);\n");
                } else {
                    sb.append("        if (node instanceof ").append(astClass).append(".").append(name)
                      .append(" n) return ").append(methodName).append("(n);\n");
                }
            }
            if (sealedSwitch) {
                sb.append("        };\n");
            } else {
                sb.append("        throw new IllegalStateException(\"unhandled node: \" + node);\n");
            }
            sb.append("    }\n\n");

            // メソッド群（abstract or concrete）
            StringBuilder methodsSb = new StringBuilder();
            for (Map.Entry<String, RuleDecl> entry : mappedRules.entrySet()) {
                String name = entry.getKey();
                RuleDecl rule = entry.getValue();
                String methodName = "eval" + MapperElementUtil.methodNameFor(name);
                if (sumTypes.contains(name)) {
                    // Existing handwritten @Override methods remain source-compatible,
                    // but normal dispatch never invokes a broad parent callback.
                    methodsSb.append("    /** Compatibility adapter; dispatch uses concrete variants. */\n");
                    methodsSb.append("    protected T ").append(methodName).append("(")
                        .append(astClass).append(".").append(name).append(" node) {\n");
                    methodsSb.append("        return evalInternal(node);\n");
                    methodsSb.append("    }\n");
                    continue;
                }
                Optional<EvalAnnotation> evalOpt = Optional.ofNullable(evaluations.get(name));

                if (evalOpt.isPresent() && !"manual".equals(evalOpt.get().strategy())) {
                    EvalAnnotation eval = evalOpt.get();
                    String kind = eval.kind();
                    switch (kind) {
                        case "binary_arithmetic" -> {
                            generateBinaryArithmeticMethod(methodsSb, astClass, name, methodName, eval);
                            needsEvalLeaf = true;
                            needsApplyBinary = true;
                        }
                        case "variable_ref" -> {
                            generateVariableRefMethod(methodsSb, astClass, name, methodName, eval);
                            needsResolveVariable = true;
                        }
                        case "conditional" -> {
                            generateConditionalMethod(methodsSb, astClass, name, methodName, eval);
                        }
                        case "passthrough" -> {
                            needsConvertValue = true;
                            generatePassthroughMethod(methodsSb, astClass, name, methodName, grammarName, nestedMixedValue(grammar, rule));
                        }
                        case "literal" -> {
                            needsConvertValue = true;
                            generateLiteralMethod(methodsSb, astClass, name, methodName, eval);
                        }
                        default -> {
                            // Unknown kind with non-manual strategy — generate abstract
                            methodsSb.append("    protected abstract T ").append(methodName).append("(")
                              .append(astClass).append(".").append(name).append(" node);\n");
                        }
                    }
                } else {
                    // No @eval or strategy='manual' → abstract
                    methodsSb.append("    protected abstract T ").append(methodName).append("(")
                      .append(astClass).append(".").append(name).append(" node);\n");
                }
            }
            sb.append(methodsSb);
            sb.append("\n");

            // 追加の abstract ヘルパーメソッド
            if (needsConvertValue) {
                sb.append("    /** Explicit conversion into T; no unchecked generic cast is generated. */\n");
                sb.append("    protected abstract T convertValue(Object value);\n");
            }
            if (needsEvalLeaf) {
                sb.append("    protected abstract T evalLeaf(String literal);\n");
                sb.append("    private T evalBinaryOperand(Object value) {\n");
                sb.append("        if (value instanceof ").append(astClass).append(" ast) return eval(ast);\n");
                if (grammar.rules().stream().anyMatch(EnumSchema::isEnum)) sb.append("        if (value instanceof ").append(astClass).append(".EnumValue occurrence) value = occurrence.value();\n");
                sb.append("        return evalLeaf(java.util.Objects.requireNonNull(value).toString());\n    }\n");
            }
            if (needsApplyBinary) {
                sb.append("    protected abstract T applyBinary(String op, T left, T right);\n");
            }
            if (needsResolveVariable) {
                sb.append("    protected abstract T resolveVariable(String name);\n");
            }
            if (needsEvalLeaf || needsApplyBinary || needsResolveVariable) {
                sb.append("\n");
            }
        }

        // DebugStrategy inner interface
        sb.append("    // =========================================================================\n");
        sb.append("    // DebugStrategy\n");
        sb.append("    // =========================================================================\n\n");
        sb.append("    public interface DebugStrategy {\n");
        sb.append("        void onEnter(").append(astClass).append(" node);\n");
        sb.append("        void onExit(").append(astClass).append(" node, Object result);\n\n");
        sb.append("        DebugStrategy NOOP = new DebugStrategy() {\n");
        sb.append("            public void onEnter(").append(astClass).append(" node) {}\n");
        sb.append("            public void onExit(").append(astClass).append(" node, Object result) {}\n");
        sb.append("        };\n");
        sb.append("    }\n\n");

        // StepCounterStrategy inner class
        sb.append("    public static class StepCounterStrategy implements DebugStrategy {\n");
        sb.append("        private int step = 0;\n");
        sb.append("        private final java.util.function.BiConsumer<Integer, ").append(astClass)
          .append("> onStep;\n\n");
        sb.append("        public StepCounterStrategy(\n");
        sb.append("            java.util.function.BiConsumer<Integer, ").append(astClass)
          .append("> onStep\n");
        sb.append("        ) {\n");
        sb.append("            this.onStep = onStep;\n");
        sb.append("        }\n\n");
        sb.append("        @Override\n");
        sb.append("        public void onEnter(").append(astClass).append(" node) {\n");
        sb.append("            onStep.accept(step++, node);\n");
        sb.append("        }\n\n");
        sb.append("        @Override\n");
        sb.append("        public void onExit(").append(astClass)
          .append(" node, Object result) {}\n");
        sb.append("    }\n");

        sb.append("}\n");

        return new GeneratedSource(packageName, evalClass, sb.toString());
    }

    // =========================================================================
    // @eval concrete method generators
    // =========================================================================

    private void generateBinaryArithmeticMethod(StringBuilder sb, String astClass, String name,
            String methodName, EvalAnnotation eval) {
        sb.append("    protected T ").append(methodName).append("(")
          .append(astClass).append(".").append(name).append(" node) {\n");
        sb.append("        Object left = node.left();\n");
        sb.append("        if (left == null && node.right().isEmpty() && node.op().size() == 1) {\n");
        sb.append("            return evalLeaf(node.op().get(0));\n");
        sb.append("        }\n");
        sb.append("        if (left != null && node.op().isEmpty() && node.right().isEmpty()) {\n");
        sb.append("            return evalBinaryOperand(left);\n");
        sb.append("        }\n");
        sb.append("        if (node.op().size() != node.right().size()) throw new IllegalArgumentException(\"binary operator/operand count mismatch\");\n");
        sb.append("        T current = evalBinaryOperand(left);\n");
        sb.append("        for (int i = 0; i < node.op().size(); i++) {\n");
        sb.append("            current = applyBinary(node.op().get(i), current, evalBinaryOperand(node.right().get(i)));\n");
        sb.append("        }\n");
        sb.append("        return current;\n");
        sb.append("    }\n");
    }

    private void generateVariableRefMethod(StringBuilder sb, String astClass, String name,
            String methodName, EvalAnnotation eval) {
        String stripPrefix = eval.params().getOrDefault("strip_prefix", "");
        sb.append("    protected T ").append(methodName).append("(")
          .append(astClass).append(".").append(name).append(" node) {\n");
        sb.append("        String name = node.name();\n");
        if (!stripPrefix.isEmpty()) {
            sb.append("        if (name != null && name.startsWith(\"")
              .append(escapeJavaString(stripPrefix)).append("\")) name = name.substring(")
              .append(stripPrefix.length()).append(");\n");
        }
        sb.append("        return resolveVariable(name);\n");
        sb.append("    }\n");
    }

    private void generateConditionalMethod(StringBuilder sb, String astClass, String name,
            String methodName, EvalAnnotation eval) {
        sb.append("    protected T ").append(methodName).append("(")
          .append(astClass).append(".").append(name).append(" node) {\n");
        sb.append("        Object cond = eval((").append(astClass).append(") node.condition());\n");
        sb.append("        boolean condBool = Boolean.TRUE.equals(cond) || \"true\".equalsIgnoreCase(String.valueOf(cond));\n");
        sb.append("        return condBool ? eval((").append(astClass).append(") node.thenExpr()) : eval((").append(astClass).append(") node.elseExpr());\n");
        sb.append("    }\n");
    }

    private void generatePassthroughMethod(StringBuilder sb, String astClass, String name,
            String methodName, String grammarName, boolean nestedMixed) {
        String p4AstClass = grammarName + "AST";
        sb.append("    protected T ").append(methodName).append("(")
          .append(astClass).append(".").append(name).append(" node) {\n");
        sb.append("        Object value = node.value();\n");
        sb.append("        if (value instanceof ").append(p4AstClass).append(" ast) return eval(ast);\n");
        if (nestedMixed) sb.append("        if (value instanceof ").append(p4AstClass).append(".NestedValue.Node mapped) return eval(mapped.value());\n");
        sb.append("        return convertValue(value);\n");
        sb.append("    }\n");
    }

    /** A nested mixed choice without an outer container wraps its mapped node in the typed sum. */
    private static boolean nestedMixedValue(GrammarDecl grammar, RuleDecl rule) {
        if (!NestedCaptures.enabled(rule)) return false;
        var shape = NestedCaptures.field(grammar, rule, "value");
        return shape.leaf() == org.unlaxer.dsl.codegen.rust.GrammarIR.Kind.VALUE && shape.containers().isEmpty();
    }

    private void generateLiteralMethod(StringBuilder sb, String astClass, String name,
            String methodName, EvalAnnotation eval) {
        sb.append("    protected T ").append(methodName).append("(")
          .append(astClass).append(".").append(name).append(" node) {\n");
        sb.append("        return convertValue(node.value());\n");
        sb.append("    }\n");
    }

    // =========================================================================
    // Utilities
    // =========================================================================

    private Optional<EvalAnnotation> getEvalAnnotation(RuleDecl rule) {
        return rule.annotations().stream()
            .filter(a -> a instanceof EvalAnnotation)
            .map(a -> (EvalAnnotation) a)
            .findFirst();
    }

    private String getPackageName(GrammarDecl grammar) {
        return grammar.settings().stream()
            .filter(s -> "package".equals(s.key()))
            .map(s -> s.value() instanceof StringSettingValue sv ? sv.value() : "")
            .findFirst()
            .orElse("generated");
    }

    private static String escapeJavaString(String s) {
        return org.unlaxer.dsl.codegen.ParserCodegenUtil.escapeString(s);
    }
}
