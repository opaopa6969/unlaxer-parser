package org.unlaxer.dsl.codegen;

import org.unlaxer.dsl.bootstrap.UBNFAST.AnnotatedElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.AtomicElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.BackrefAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.BoundedRepeatElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.ChoiceBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.DeclaresAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.DocAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.ErrorElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.GroupElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.TransparentElement;
import org.unlaxer.dsl.bootstrap.UBNFAST;
import org.unlaxer.dsl.bootstrap.UBNFAST.OwnedCaptureElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.ReplayElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.CaptureScopeElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.InterleaveAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.LongestChoiceAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.UniqueLongestChoiceAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.PredictiveChoiceAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.OneOrMoreElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.OptionalElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.RepeatElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.RightAssocAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleRefElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.ScopeTreeAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.SeparatedElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.SequenceBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.RecoveryAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RecoveryMode;
import org.unlaxer.dsl.bootstrap.UBNFAST.SkipAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.TerminalElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.TokenDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.WhitespaceAnnotation;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.stream.Collectors;

/**
 * ルールおよび要素のコード生成を担当する。
 */
class ParserRuleEmitter {

    private ParserRuleEmitter() {}

    // =========================================================================
    // HelperSpec: 分析フェーズで収集し、emission フェーズでコード生成する中間表現
    // =========================================================================

    sealed interface HelperSpec {
        record ChainHelper(String name, RuleBody body) implements HelperSpec {}
        record SepHelper(String bodyName, String outerName,
                         AtomicElement element, AtomicElement separator) implements HelperSpec {}
    }

    // =========================================================================
    // ElementModel: 解決フェーズの中間表現（副作用なしでレンダリング可能）
    // =========================================================================

    sealed interface ElementModel {
        // リーフ
        record WordMatch(String word) implements ElementModel {}
        record ClassRef(String className) implements ElementModel {}
        record ErrorExpected(String message) implements ElementModel {}
        // インライントークン（各種別を型で区別）
        record UntilParser(String terminator) implements ElementModel {}
        record LookaheadParser(String pattern) implements ElementModel {}
        record NegLookaheadParser(String pattern) implements ElementModel {}
        record AnyCharParser() implements ElementModel {}
        record EofParser() implements ElementModel {}
        record EmptyParser() implements ElementModel {}
        record IgnoreCaseWord(String word) implements ElementModel {}
        // コンビネータ
        record ZeroOrMoreOf(ElementModel inner) implements ElementModel {}
        record OneOrMoreOf(ElementModel inner) implements ElementModel {}
        record OptionalOf(ElementModel inner) implements ElementModel {}
        record BoundedRepeatOf(ElementModel inner, String min, String max) implements ElementModel {}
        record Captured(ElementModel inner, List<String> bindings) implements ElementModel {}
        record Boundary(String kind, ElementModel inner) implements ElementModel {}
        record NestedItem(ElementModel item, String chainClass) implements ElementModel {}
        /** One repeated token with the trivia of its rule around it (#1211). */
        record RepeatedToken(ElementModel item, String chainClass) implements ElementModel {}
        record NestedSeparated(ElementModel item, ElementModel separator, String chainClass) implements ElementModel {}
        record OwnedCapture(String name, ElementModel inner) implements ElementModel {}
        record Replay(String name) implements ElementModel {}
        record CaptureScope(ElementModel inner) implements ElementModel {}
        record Commit(ElementModel inner, java.util.Optional<String> message) implements ElementModel {}
        record Label(String label, ElementModel inner) implements ElementModel {}
        record CatchLabels(ElementModel child, ElementModel alternative, List<String> labels) implements ElementModel {}
    }

    // =========================================================================
    // Phase 1a: 分析 — AST を走査してヘルパー仕様を収集（コード生成なし）
    // =========================================================================

    static List<HelperSpec> analyzeHelpers(ParserGenerator.GenContext ctx, RuleDecl rule) {
        List<HelperSpec> specs = new ArrayList<>();
        analyzeHelpersInBody(ctx, rule.name(), rule.body(), specs);
        return specs;
    }

    static void analyzeHelpersInBody(ParserGenerator.GenContext ctx, String ruleName, AtomicElement body, List<HelperSpec> specs) {
        analyzeHelpersInElement(ctx, ruleName, body, specs);
    }

    static void analyzeHelpersInBody(ParserGenerator.GenContext ctx, String ruleName, RuleBody body, List<HelperSpec> specs) {
        if (body instanceof ChoiceBody choice) {
            for (SequenceBody alt : choice.alternatives()) {
                analyzeHelpersInSequence(ctx, ruleName, alt, specs);
            }
        } else if (body instanceof SequenceBody seq) {
            analyzeHelpersInSequence(ctx, ruleName, seq, specs);
        } else {
            throw new IllegalStateException("unhandled " + body);
        }
    }

    static void analyzeHelpersInSequence(ParserGenerator.GenContext ctx, String ruleName, SequenceBody seq, List<HelperSpec> specs) {
        for (AnnotatedElement ae : seq.elements()) {
            analyzeHelpersInElement(ctx, ruleName, ae.element(), specs);
        }
    }

    static void analyzeHelpersInElement(ParserGenerator.GenContext ctx, String ruleName, AtomicElement element, List<HelperSpec> specs) {
        if (element instanceof RepeatElement rep) {
            if (!isSingleRuleRef(rep.body())) {
                int n = ctx.nextRepeat(ruleName);
                String helperName = ruleName + "Repeat" + n + "Parser";
                ctx.registerHelper(ruleName, element, helperName);
                analyzeHelpersInBody(ctx, ruleName, rep.body(), specs);
                specs.add(new HelperSpec.ChainHelper(helperName, rep.body()));
            }
        } else if (element instanceof OptionalElement opt) {
            if (!isSingleAtomicElement(opt.body())
                    || !(getSingleAtomicElementFrom(opt.body()) instanceof RuleRefElement
                        || getSingleAtomicElementFrom(opt.body()) instanceof TerminalElement)) {
                int n = ctx.nextOpt(ruleName);
                String helperName = ruleName + "Opt" + n + "Parser";
                ctx.registerHelper(ruleName, element, helperName);
                analyzeHelpersInBody(ctx, ruleName, opt.body(), specs);
                specs.add(new HelperSpec.ChainHelper(helperName, opt.body()));
            }
        } else if (element instanceof OneOrMoreElement one) {
            if (!isSingleRuleRef(one.body())) {
                int n = ctx.nextRepeat(ruleName);
                String helperName = ruleName + "OneOrMore" + n + "Parser";
                ctx.registerHelper(ruleName, element, helperName);
                analyzeHelpersInBody(ctx, ruleName, one.body(), specs);
                specs.add(new HelperSpec.ChainHelper(helperName, atomicAsRuleBody(one.body())));
            }
        } else if (element instanceof BoundedRepeatElement bounded) {
            if (!isSingleRuleRef(bounded.body())) {
                int n = ctx.nextRepeat(ruleName);
                String helperName = ruleName + "Bounded" + n + "Parser";
                ctx.registerHelper(ruleName, element, helperName);
                analyzeHelpersInBody(ctx, ruleName, bounded.body(), specs);
                specs.add(new HelperSpec.ChainHelper(helperName, atomicAsRuleBody(bounded.body())));
            }
        } else if (element instanceof UBNFAST.CatchElement caught) {
            // Each operand is an ordinary group with its own helper; the CATCH itself has none.
            analyzeHelpersInElement(ctx, ruleName, caught.child(), specs);
            analyzeHelpersInElement(ctx, ruleName, caught.alternative(), specs);
        } else if ((element instanceof UBNFAST.CommitElement || element instanceof UBNFAST.LabelElement)
                && isSingleRuleRef(((TransparentElement) element).body())) {
            // COMMIT / LABEL around one reference wrap it inline (resolveFlatElement), so a helper
            // would be unused and would shift the numbers of the following groups (#702).
        } else if (element instanceof TransparentElement g) {
            int n = ctx.nextGroup(ruleName);
            String helperName = ruleName + "Group" + n + "Parser";
            ctx.registerHelper(ruleName, element, helperName);
            analyzeHelpersInBody(ctx, ruleName, g.body(), specs);
            specs.add(new HelperSpec.ChainHelper(helperName, g.body()));
        } else if (element instanceof SeparatedElement sep) {
            int n = ctx.nextSep(ruleName);
            String bodyHelperName = ruleName + "Sep" + n + "BodyParser";
            String outerHelperName = ruleName + "Sep" + n + "Parser";
            ctx.registerHelper(ruleName, element, outerHelperName);
            analyzeHelpersInElement(ctx, ruleName, sep.element(), specs);
            analyzeHelpersInElement(ctx, ruleName, sep.separator(), specs);
            specs.add(new HelperSpec.SepHelper(bodyHelperName, outerHelperName, sep.element(), sep.separator()));
        } else {

        }
    }

    // =========================================================================
    // Phase 1b: emission — 各 HelperSpec からコードを生成
    // =========================================================================

    static void emitAnalyzedHelpers(ParserGenerator.GenContext ctx, String ruleName, List<HelperSpec> specs) {
        for (HelperSpec spec : specs) {
            if (spec instanceof HelperSpec.ChainHelper chain) {
                String helperCode = generateHelperCode(ctx, ruleName, chain.name(), chain.body());
                ctx.addHelper(ruleName, helperCode);
            } else if (spec instanceof HelperSpec.SepHelper sep) {
                generateSepHelperCode(ctx, ruleName, sep);
            } else {
                throw new IllegalStateException("unhandled " + spec);
            }
        }
    }

    /**
     * ヘルパークラスのコードを生成する。
     * body が複数代替 ChoiceBody なら LazyChoice、
     * それ以外なら {GrammarName}LazyChain を継承する。
     */
    static String generateHelperCode(ParserGenerator.GenContext ctx, String ruleName, String helperName, RuleBody body) {
        boolean isChoice = isMultiChoice(body);
        String baseClass = isChoice ? "LazyChoice" : getChainClassName(ctx, ruleName);
        IndentedWriter w = new IndentedWriter(1);

        List<String> bindings = ctx.captureBindings.get(ruleName).bindings(body);
        String helperInterfaces = "org.unlaxer.context.DiagnosticsAgnostic"
            + (bindings.isEmpty() ? "" : ", __CaptureBinding");
        boolean successSafe = ParserGenerator.isSafeSuccessBody(ctx, body);
        if (successSafe || Boolean.TRUE.equals(ctx.safeFailureMemoByRule.get(ruleName))) {
            helperInterfaces += (helperInterfaces.isEmpty() ? "" : ", ")
                + "org.unlaxer.context.SafeFailureMemoizable";
        }
        if (successSafe) {
            helperInterfaces += ", org.unlaxer.context.SafeSuccessMemoizable";
        }
        w.line("public static class " + helperName + " extends " + baseClass
            + (helperInterfaces.isEmpty() ? "" : " implements " + helperInterfaces) + " {");
        w.indent();
        w.line("private static final long serialVersionUID = 1L;");
        if (!bindings.isEmpty()) {
            w.line("@Override public java.util.List<String> captureBindings() { return java.util.List.of("
                + bindingArguments(bindings) + "); }");
        }
        w.line("@Override");
        w.line("public Parsers getLazyParsers() {");
        w.indent();
        w.line("return new Parsers(");
        w.raw(generateBodyElements(ctx, ruleName, body, "    ".repeat(4)));
        w.line(");");
        w.dedent();
        w.line("}");
        if (isChoice) {
            w.line("@Override");
            w.line("public java.util.Optional<RecursiveMode> getNotAstNodeSpecifier() { return java.util.Optional.empty(); }");
        }
        w.dedent();
        w.line("}");
        w.blankLine();

        return w.build();
    }

    /**
     * SeparatedElement 用ヘルパー2クラス（body + outer）のコードを生成して ctx に追加する。
     * ChainHelper の generateHelperCode と対称的な役割。
     */
    static void generateSepHelperCode(ParserGenerator.GenContext ctx, String ruleName, HelperSpec.SepHelper sep) {
        String elemCode = generateElementCode(ctx, ruleName, sep.element());
        String sepCode  = generateElementCode(ctx, ruleName, sep.separator());
        String chainClass = getChainClassName(ctx, ruleName);

        IndentedWriter bw = new IndentedWriter(1);
        boolean successSafe = ParserGenerator.isSafeSuccessElements(ctx, sep.element(), sep.separator());
        String memoMarker = successSafe || Boolean.TRUE.equals(ctx.safeFailureMemoByRule.get(ruleName))
            ? " implements org.unlaxer.context.SafeFailureMemoizable" : "";
        if (successSafe) {
            memoMarker += ", org.unlaxer.context.SafeSuccessMemoizable";
        }
        bw.line("public static class " + sep.bodyName() + " extends " + chainClass + memoMarker + " {");
        bw.indent();
        bw.line("private static final long serialVersionUID = 1L;");
        bw.line("@Override");
        bw.line("public Parsers getLazyParsers() {");
        bw.indent();
        bw.line("return new Parsers(");
        bw.indent();
        bw.line(sepCode + ",");
        bw.line(elemCode);
        bw.dedent();
        bw.line(");");
        bw.dedent();
        bw.line("}");
        bw.dedent();
        bw.line("}");
        bw.blankLine();
        ctx.addHelper(ruleName, bw.build());

        IndentedWriter ow = new IndentedWriter(1);
        ow.line("public static class " + sep.outerName() + " extends " + chainClass + memoMarker + " {");
        ow.indent();
        ow.line("private static final long serialVersionUID = 1L;");
        ow.line("@Override");
        ow.line("public Parsers getLazyParsers() {");
        ow.indent();
        ow.line("return new Parsers(");
        ow.indent();
        ow.line(elemCode + ",");
        ow.line("new ZeroOrMore(" + sep.bodyName() + ".class)");
        ow.dedent();
        ow.line(");");
        ow.dedent();
        ow.line("}");
        ow.dedent();
        ow.line("}");
        ow.blankLine();
        ctx.addHelper(ruleName, ow.build());
    }

    /**
     * Computes FOLLOW tokens for a rule by scanning the grammar for all references
     * to the rule and collecting terminal elements that appear immediately after.
     * When the element following a rule reference is itself a rule reference, the
     * FIRST set of that rule is computed recursively.
     */
    static List<String> computeFollowTokens(ParserGenerator.GenContext ctx, String ruleName) {
        LinkedHashSet<String> tokens = new LinkedHashSet<>();
        for (RuleDecl rule : ctx.grammar.rules()) {
            collectFollowFromBody(ctx, rule.body(), ruleName, tokens);
        }
        return new ArrayList<>(tokens);
    }

    private static void collectFollowFromBody(
            ParserGenerator.GenContext ctx, AtomicElement body, String targetRule, LinkedHashSet<String> tokens) {
        // Single AtomicElement has no internal sequence follow tokens
    }

    private static void collectFollowFromBody(
            ParserGenerator.GenContext ctx, RuleBody body, String targetRule, LinkedHashSet<String> tokens) {
        if (body instanceof ChoiceBody choice) {
            for (SequenceBody alt : choice.alternatives()) {
                collectFollowFromSequence(ctx, alt, targetRule, tokens);
            }
        } else if (body instanceof SequenceBody seq) {
            collectFollowFromSequence(ctx, seq, targetRule, tokens);
        } else {
            throw new IllegalStateException("unhandled " + body);
        }
    }

    private static void collectFollowFromSequence(
            ParserGenerator.GenContext ctx, SequenceBody seq, String targetRule, LinkedHashSet<String> tokens) {
        List<AnnotatedElement> elements = seq.elements();
        for (int i = 0; i < elements.size(); i++) {
            AtomicElement elem = elements.get(i).element();
            // Direct reference: look at what follows
            if (elem instanceof RuleRefElement ref && ref.name().equals(targetRule)) {
                if (i + 1 < elements.size()) {
                    collectFirstTerminals(ctx, elements.get(i + 1).element(), tokens, new HashSet<>());
                }
            }
            // Reference inside a repeat: { TargetRule } — look at what follows the repeat
            if (elem instanceof RepeatElement rep) {
                if (containsRuleRef(rep.body(), targetRule)) {
                    if (i + 1 < elements.size()) {
                        collectFirstTerminals(ctx, elements.get(i + 1).element(), tokens, new HashSet<>());
                    }
                }
                collectFollowFromBody(ctx, rep.body(), targetRule, tokens);
            }
            if (elem instanceof OneOrMoreElement oneOrMore) {
                if (containsRuleRef(oneOrMore.body(), targetRule)) {
                    if (i + 1 < elements.size()) {
                        collectFirstTerminals(ctx, elements.get(i + 1).element(), tokens, new HashSet<>());
                    }
                }
                collectFollowFromBody(ctx, oneOrMore.body(), targetRule, tokens);
            }
            if (elem instanceof BoundedRepeatElement bounded) {
                if (containsRuleRef(bounded.body(), targetRule)) {
                    if (i + 1 < elements.size()) {
                        collectFirstTerminals(ctx, elements.get(i + 1).element(), tokens, new HashSet<>());
                    }
                }
                collectFollowFromBody(ctx, bounded.body(), targetRule, tokens);
            }
            if (elem instanceof TransparentElement g) {
                collectFollowFromBody(ctx, g.body(), targetRule, tokens);
            }
            if (elem instanceof OptionalElement opt) {
                collectFollowFromBody(ctx, opt.body(), targetRule, tokens);
            }
        }
    }

    /**
     * Collects the FIRST set of terminals that can start parsing of the given element.
     * When a RuleRefElement is encountered, the referenced rule is resolved from the
     * grammar and its FIRST set is computed recursively. The visited set prevents
     * infinite recursion for left-recursive grammars.
     */
    private static void collectFirstTerminals(
            ParserGenerator.GenContext ctx, AtomicElement elem, LinkedHashSet<String> tokens, Set<String> visited) {
        if (elem instanceof TerminalElement t) {
            tokens.add(t.value());
        } else if (elem instanceof TransparentElement g) {
            collectFirstTerminalsFromBody(ctx, g.body(), tokens, visited);
        } else if (elem instanceof OptionalElement opt) {
            collectFirstTerminalsFromBody(ctx, opt.body(), tokens, visited);
        } else if (elem instanceof RepeatElement rep) {
            collectFirstTerminalsFromBody(ctx, rep.body(), tokens, visited);
        } else if (elem instanceof OneOrMoreElement oneOrMore) {
            collectFirstTerminalsFromBody(ctx, oneOrMore.body(), tokens, visited);
        } else if (elem instanceof BoundedRepeatElement bounded) {
            collectFirstTerminalsFromBody(ctx, bounded.body(), tokens, visited);
        } else if (elem instanceof SeparatedElement sep) {
            collectFirstTerminals(ctx, sep.element(), tokens, visited);
        } else if (elem instanceof RuleRefElement ref) {
            String refName = ref.name();
            if (false == visited.contains(refName)) {
                visited.add(refName);
                Optional<RuleDecl> resolved = findRuleByName(ctx, refName);
                resolved.ifPresent(ruleDecl ->
                    collectFirstTerminalsFromBody(ctx, ruleDecl.body(), tokens, visited));
            }
        } else {

        }
    }

    /**
     * Collects FIRST set terminals from a rule body. For sequences, if the first element
     * is nullable (optional or repeat), continues to the next element's FIRST set.
     */
    private static void collectFirstTerminalsFromBody(
            ParserGenerator.GenContext ctx, AtomicElement body, LinkedHashSet<String> tokens, Set<String> visited) {
        collectFirstTerminals(ctx, body, tokens, visited);
    }

    private static void collectFirstTerminalsFromBody(
            ParserGenerator.GenContext ctx, RuleBody body, LinkedHashSet<String> tokens, Set<String> visited) {
        if (body instanceof ChoiceBody choice) {
            for (SequenceBody alt : choice.alternatives()) {
                if (false == alt.elements().isEmpty()) {
                    collectFirstFromSequenceElements(ctx, alt.elements(), 0, tokens, visited);
                }
            }
        } else if (body instanceof SequenceBody seq) {
            if (false == seq.elements().isEmpty()) {
                collectFirstFromSequenceElements(ctx, seq.elements(), 0, tokens, visited);
            }
        } else {
            throw new IllegalStateException("unhandled " + body);
        }
    }

    /**
     * Collects FIRST terminals starting from the given index in a sequence.
     * If the element at the current index is nullable (optional or repeat),
     * its FIRST set is collected and then processing continues to the next element.
     */
    private static void collectFirstFromSequenceElements(
            ParserGenerator.GenContext ctx, List<AnnotatedElement> elements, int startIndex,
            LinkedHashSet<String> tokens, Set<String> visited) {
        for (int i = startIndex; i < elements.size(); i++) {
            AtomicElement elem = elements.get(i).element();
            collectFirstTerminals(ctx, elem, tokens, visited);
            // If the element is nullable, also look at what follows
            if (false == isNullableElement(elem)) {
                break;
            }
        }
    }

    /**
     * Returns true if the given element can match the empty string (is nullable).
     * Optional elements, repeat elements (zero-or-more), and bounded repeat elements
     * with min == 0 are nullable.
     */
    private static boolean isNullableElement(AtomicElement elem) {
        if (elem instanceof OptionalElement || elem instanceof RepeatElement) {
            return true;
        }
        if (elem instanceof BoundedRepeatElement bounded) {
            return bounded.min() == 0;
        }
        return false;
    }

    /**
     * Looks up a rule by name from the grammar in the given context.
     */
    private static Optional<RuleDecl> findRuleByName(ParserGenerator.GenContext ctx, String ruleName) {
        return ctx.grammar.rules().stream()
            .filter(rule -> rule.name().equals(ruleName))
            .findFirst();
    }

    private static boolean containsRuleRef(AtomicElement body, String targetRule) {
        return body instanceof RuleRefElement ref && ref.name().equals(targetRule);
    }

    private static boolean containsRuleRef(RuleBody body, String targetRule) {
        if (body instanceof ChoiceBody choice) {
            return choice.alternatives().stream()
                .anyMatch(alt -> alt.elements().stream()
                    .anyMatch(ae -> ae.element() instanceof RuleRefElement ref && ref.name().equals(targetRule)));
        }
        if (body instanceof SequenceBody seq) {
            return seq.elements().stream()
                .anyMatch(ae -> ae.element() instanceof RuleRefElement ref && ref.name().equals(targetRule));
        }
        throw new IllegalStateException("unhandled " + body);
    }

    /**
     * Returns the RecoveryAnnotation for the given rule, if present.
     */
    static Optional<RecoveryAnnotation> findRecoveryAnnotation(RuleDecl rule) {
        return rule.annotations().stream()
            .filter(a -> a instanceof RecoveryAnnotation)
            .map(a -> (RecoveryAnnotation) a)
            .findFirst();
    }

    /**
     * Generates a recovery wrapper class for a rule with @recovery annotation.
     * For SYNC mode, wraps the rule parser with SyncPointRecoveryParser.
     * AUTO stops before a known FOLLOW token, otherwise uses inclusive ";" sync.
     * SKIP stops before a known FOLLOW token and always makes progress.
     */
    static String generateRecoveryWrapper(ParserGenerator.GenContext ctx, RuleDecl rule, RecoveryAnnotation recovery) {
        String ruleName = rule.name();
        String className = ruleName + "Parser";
        String wrapperName = ruleName + "RecoveryParser";
        IndentedWriter w = new IndentedWriter(1);

        RecoveryMode mode = recovery.mode();
        List<String> tokens = mode == RecoveryMode.SYNC
            ? (recovery.syncTokens().isEmpty() ? List.of(";") : recovery.syncTokens())
            : computeFollowTokens(ctx, ruleName);
        tokens = RecoverySupport.validateSyncTokens(tokens);
        String runtimeMode;
        if (mode == RecoveryMode.SYNC) {
            runtimeMode = "SYNC";
        } else if (mode == RecoveryMode.AUTO && tokens.isEmpty()) {
            runtimeMode = "SYNC";
            tokens = List.of(";");
        } else if (mode == RecoveryMode.AUTO) {
            runtimeMode = "BEFORE_SYNC";
        } else {
            runtimeMode = "SKIP";
        }
        String syncArgs = tokens.stream()
            .map(t -> "\"" + ParserCodegenUtil.escapeString(t) + "\"")
            .collect(Collectors.joining(", "));
        w.line("public static class " + wrapperName + " extends org.unlaxer.parser.combinator.SyncPointRecoveryParser implements org.unlaxer.context.DiagnosticsAgnostic {");
        w.indent();
        w.line("private static final long serialVersionUID = 1L;");
        w.line("public " + wrapperName + "() {");
        w.indent();
        w.line("super(Parser.get(" + className + ".class), org.unlaxer.parser.combinator.SyncPointRecoveryParser.Mode."
            + runtimeMode + (syncArgs.isEmpty() ? "" : ", " + syncArgs) + ");");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blankLine();

        return w.build();
    }

    static String generateRuleClass(ParserGenerator.GenContext ctx, RuleDecl rule) {
        String ruleName = rule.name();
        String className = ruleName + "Parser";
        ParserGenerator.RightAssocShape rightAssocShape = getRightAssocShape(rule);
        boolean isChoice = rightAssocShape != null || isMultiChoice(rule.body());

        IndentedWriter w = new IndentedWriter(1);

        // @doc annotation → Javadoc comment
        rule.annotations().stream()
            .filter(a -> a instanceof DocAnnotation)
            .map(a -> ((DocAnnotation) a).text())
            .findFirst()
            .ifPresent(docText -> {
                w.line("/** " + docText + " */");
            });

        boolean hasScopeTreeDecl = rule.annotations().stream().anyMatch(a -> a instanceof ScopeTreeAnnotation);
        boolean hasDeclaresDecl  = rule.annotations().stream().anyMatch(a -> a instanceof DeclaresAnnotation);
        // @backref: 文法内に @scopeTree があればスコープ参照モード → TransactionListener が必要
        boolean hasBackrefDecl = rule.annotations().stream().anyMatch(a -> a instanceof BackrefAnnotation);
        boolean grammarHasScopeTree = ctx.grammar.rules().stream()
            .anyMatch(r -> r.annotations().stream().anyMatch(a -> a instanceof ScopeTreeAnnotation));
        boolean backrefScopeMode    = hasBackrefDecl && grammarHasScopeTree;
        boolean backrefBackrefMode  = hasBackrefDecl && !grammarHasScopeTree;
        boolean needsTransactionListener = needsTransactionListener(rule);
        java.util.List<String> interfaces = new java.util.ArrayList<>();
        if (needsTransactionListener) interfaces.add("org.unlaxer.listener.TransactionListener");
        if (Boolean.TRUE.equals(ctx.safeFailureMemoByRule.get(ruleName))) {
            interfaces.add("org.unlaxer.context.SafeFailureMemoizable");
        }
        if (Boolean.TRUE.equals(ctx.safeSuccessMemoByRule.get(ruleName))) {
            interfaces.add("org.unlaxer.context.SafeSuccessMemoizable");
        }
        interfaces.add("org.unlaxer.context.DiagnosticsAgnostic");
        // Rule frames of the failure rule stack (#703); helper classes stay unmarked.
        interfaces.add("org.unlaxer.parser.GrammarRule");
        String implSuffix = interfaces.isEmpty() ? "" : " implements " + String.join(", ", interfaces);
        boolean longestChoice = rule.annotations().stream().anyMatch(a -> a instanceof LongestChoiceAnnotation);
        boolean predictiveChoice = rule.annotations().stream().anyMatch(a -> a instanceof PredictiveChoiceAnnotation);
        boolean uniqueLongestChoice = rule.annotations().stream().anyMatch(a -> a instanceof UniqueLongestChoiceAnnotation);
        String baseClass = uniqueLongestChoice ? "LazyUniqueLongestChoice"
            : longestChoice ? "LazyLongestChoice"
            : predictiveChoice ? "LazyPredictiveChoice"
            : isChoice ? "LazyChoice" : getChainClassName(ctx, ruleName);
        w.line("public static class " + className + " extends " + baseClass + implSuffix + " {");
        w.indent();
        w.line("private static final long serialVersionUID = 1L;");
        // The rule name itself (#703), which subclasses and anonymous subclasses keep.
        w.line("@Override public String grammarRuleName() { return \"" + ParserCodegenUtil.escapeString(ruleName) + "\"; }");
        boolean hasSkip = rule.annotations().stream().anyMatch(a -> a instanceof SkipAnnotation);
        if (hasSkip) {
            w.line("public " + className + "() { addTag(org.unlaxer.reducer.TagBasedReducer.NodeKind.notNode.getTag()); }");
        }
        for (var annotation : rule.annotations()) if (annotation instanceof org.unlaxer.dsl.bootstrap.UBNFAST.LexicalContextAnnotation lexicalContext) {
            w.line("private static final java.util.List<org.unlaxer.dsl.runtime.Lexing.Terminal> __LEXICAL_CONTEXT = " + LexicalContexts.javaTerminals(ctx.grammar, lexicalContext) + ";");
            w.line("@Override public org.unlaxer.Parsed parse(org.unlaxer.context.ParseContext context, org.unlaxer.TokenKind kind, boolean invert) {");
            w.line("    return org.unlaxer.dsl.runtime.Lexing.withContext(context, __LEXICAL_CONTEXT, () -> super.parse(context, kind, invert));");
            w.line("}");
        }
        if (Indentations.isBlock(ctx.grammar, rule)) {
            // The INDENT marker opens a level; any exit restores the caller's indentation stack (#1113).
            w.line("@Override public org.unlaxer.Parsed parse(org.unlaxer.context.ParseContext context, org.unlaxer.TokenKind kind, boolean invert) {");
            w.line("    return org.unlaxer.dsl.runtime.Indentation.block(context, () -> super.parse(context, kind, invert));");
            w.line("}");
        }
        if (predictiveChoice) {
            w.line("private static final java.util.List<ChoicePredictor> __CHOICE_PREDICTORS = java.util.List.of("
                + generateChoicePredictors(ctx, rule) + ");");
        }
        w.line("@Override");
        w.line("public Parsers getLazyParsers() {");
        w.indent();
        w.line("return new Parsers(");
        if (rightAssocShape != null) {
            w.raw(generateRightAssocElements(ctx, ruleName, className, rightAssocShape, "    ".repeat(4)));
        } else {
            w.raw(generateBodyElements(ctx, ruleName, rule.body(), "    ".repeat(4)));
        }
        w.line(");");
        w.dedent();
        w.line("}");
        if (predictiveChoice) {
            w.line("@Override");
            w.line("public java.util.List<ChoicePredictor> getChoicePredictors() {");
            w.indent();
            w.line("return __CHOICE_PREDICTORS;");
            w.dedent();
            w.line("}");
        }
        if (isChoice || hasSkip) {
            w.line("@Override");
            w.line("public java.util.Optional<RecursiveMode> getNotAstNodeSpecifier() { return java.util.Optional.empty(); }");
        }
        // @scopeTree / @declares / @backref → TransactionListener 実装を生成
        boolean hasScopeTree = rule.annotations().stream().anyMatch(a -> a instanceof ScopeTreeAnnotation);
        boolean hasDeclares  = rule.annotations().stream().anyMatch(a -> a instanceof DeclaresAnnotation);
        if (hasScopeTree || hasDeclares || backrefScopeMode || backrefBackrefMode) {
            w.raw(generateTransactionListenerMethods(ctx, rule, hasScopeTree, hasDeclares, backrefScopeMode, backrefBackrefMode));
        }
        w.dedent();
        w.line("}");
        w.blankLine();

        return w.build();
    }

    /** Keep the safety analysis and listener emission tied to the same annotation predicate. */
    static boolean needsTransactionListener(RuleDecl rule) {
        return rule.annotations().stream().anyMatch(annotation -> annotation instanceof ScopeTreeAnnotation
            || annotation instanceof DeclaresAnnotation || annotation instanceof BackrefAnnotation);
    }

    private static final int MAX_PREDICTOR_ATOMS = 64;

    private record PredictorSpec(boolean any, LinkedHashSet<String> atoms) {
        private PredictorSpec {
            atoms = new LinkedHashSet<>(atoms);
        }

        static PredictorSpec unknown() { return new PredictorSpec(true, new LinkedHashSet<>()); }
        static PredictorSpec atom(String expression) {
            return new PredictorSpec(false, new LinkedHashSet<>(List.of(expression)));
        }

        static PredictorSpec union(List<PredictorSpec> specs) {
            LinkedHashSet<String> atoms = new LinkedHashSet<>();
            for (PredictorSpec spec : specs) {
                if (spec.any) return unknown();
                atoms.addAll(spec.atoms);
                if (atoms.size() > MAX_PREDICTOR_ATOMS) return unknown();
            }
            return atoms.isEmpty() ? unknown() : new PredictorSpec(false, atoms);
        }

        String expression() {
            if (any || atoms.isEmpty()) return "ChoicePredictor.any()";
            if (atoms.size() == 1) return atoms.iterator().next();
            return "ChoicePredictor.anyOf(" + String.join(", ", atoms) + ")";
        }
    }

    private static String generateChoicePredictors(ParserGenerator.GenContext ctx, RuleDecl rule) {
        if (!(rule.body() instanceof ChoiceBody choice)) return "ChoicePredictor.any()";
        Map<String, PredictorSpec> memo = new HashMap<>();
        return choice.alternatives().stream()
            .map(sequence -> predictorSpec(ctx, sequence, new HashSet<>(), memo).expression())
            .collect(Collectors.joining(", "));
    }

    /**
     * Computes only FIRST prefixes that are provably necessary. Anything nullable,
     * recursive, imported, or custom deliberately becomes Any.
     */
    private static PredictorSpec predictorSpec(
        ParserGenerator.GenContext ctx, SequenceBody sequence, Set<String> visiting,
        Map<String, PredictorSpec> memo
    ) {
        if (sequence.elements().isEmpty()) return PredictorSpec.unknown();
        return predictorSpec(ctx, sequence.elements().get(0).element(), visiting, memo);
    }

    private static PredictorSpec predictorSpec(
        ParserGenerator.GenContext ctx, RuleBody body, Set<String> visiting,
        Map<String, PredictorSpec> memo
    ) {
        if (body instanceof SequenceBody sequence) {
            return predictorSpec(ctx, sequence, visiting, memo);
        }
        if (body instanceof ChoiceBody choice) {
            return PredictorSpec.union(choice.alternatives().stream()
                .map(sequence -> predictorSpec(ctx, sequence, new HashSet<>(visiting), memo))
                .toList());
        }
        throw new IllegalStateException("unhandled " + body);
    }

    private static PredictorSpec predictorSpec(
        ParserGenerator.GenContext ctx, AtomicElement element, Set<String> visiting,
        Map<String, PredictorSpec> memo
    ) {
        if (element instanceof TerminalElement terminal) {
            return terminal.value().isEmpty()
                ? PredictorSpec.unknown()
                : PredictorSpec.atom("ChoicePredictor.literal(\""
                    + ParserCodegenUtil.escapeString(terminal.value()) + "\")");
        }
        if (element instanceof TransparentElement group) {
            return predictorSpec(ctx, group.body(), visiting, memo);
        }
        if (element instanceof OneOrMoreElement one) {
            return predictorSpec(ctx, one.body(), visiting, memo);
        }
        if (element instanceof BoundedRepeatElement bounded) {
            return bounded.min() > 0
                ? predictorSpec(ctx, bounded.body(), visiting, memo)
                : PredictorSpec.unknown();
        }
        if (element instanceof SeparatedElement separated) {
            return predictorSpec(ctx, separated.element(), visiting, memo);
        }
        if (element instanceof RuleRefElement ref) {
            return predictorForReference(ctx, ref, visiting, memo);
        }
        return PredictorSpec.unknown();
    }

    private static PredictorSpec predictorForReference(
        ParserGenerator.GenContext ctx, RuleRefElement ref, Set<String> visiting,
        Map<String, PredictorSpec> memo
    ) {
        if (ref.namespace().isPresent()) return PredictorSpec.unknown();
        String name = ref.name();
        if (ctx.grammar.tokens().stream().anyMatch(token -> token.name().equals(name)
                && token instanceof TokenDecl.Declarative)) return PredictorSpec.unknown();
        String tokenParser = ctx.tokenParserMap.get(name);
        if (tokenParser != null) return predictorForTokenParser(tokenParser);
        if (!ctx.ruleNames.contains(name)) return PredictorSpec.unknown();
        PredictorSpec cached = memo.get(name);
        if (cached != null) return cached;
        if (!visiting.add(name)) return PredictorSpec.unknown();
        RuleDecl target = ctx.grammar.rules().stream()
            .filter(rule -> rule.name().equals(name))
            .findFirst().orElse(null);
        PredictorSpec result;
        if (target == null || target.annotations().stream()
                .anyMatch(annotation -> annotation instanceof RecoveryAnnotation)) {
            result = PredictorSpec.unknown();
        } else {
            result = predictorSpec(ctx, target.body(), visiting, memo);
        }
        visiting.remove(name);
        memo.put(name, result);
        return result;
    }

    private static PredictorSpec predictorForTokenParser(String parserClass) {
        return switch (parserClass) {
            case "NumberParser", "org.unlaxer.parser.elementary.NumberParser" ->
                PredictorSpec.atom("ChoicePredictor.number()");
            case "IdentifierParser", "org.unlaxer.parser.clang.IdentifierParser" ->
                PredictorSpec.atom("ChoicePredictor.identifier()");
            case "SingleQuotedParser", "org.unlaxer.parser.elementary.SingleQuotedParser" ->
                PredictorSpec.atom("ChoicePredictor.quoted('\\'')");
            case "DoubleQuotedParser", "org.unlaxer.parser.elementary.DoubleQuotedParser" ->
                PredictorSpec.atom("ChoicePredictor.quoted('\\\"')");
            case "org.unlaxer.tinyexpression.parser.StringLiteralParser" ->
                PredictorSpec.union(List.of(
                    PredictorSpec.atom("ChoicePredictor.quoted('\\\"')"),
                    PredictorSpec.atom("ChoicePredictor.quoted('\\'')")));
            default -> PredictorSpec.unknown();
        };
    }

    /**
     * @scopeTree / @declares アノテーション付きルールの TransactionListener メソッドを生成する。
     */
    static String generateTransactionListenerMethods(
        ParserGenerator.GenContext ctx, RuleDecl rule,
        boolean hasScopeTree, boolean hasDeclares, boolean backrefScopeMode, boolean backrefBackrefMode) {

        IndentedWriter w = new IndentedWriter(2);

        // setLevel (no-op)
        w.line("@Override");
        w.line("public void setLevel(org.unlaxer.listener.OutputLevel level) {}");

        // onOpen (no-op)
        w.line("@Override");
        w.line("public void onOpen(org.unlaxer.context.ParseContext ctx) {}");

        // onBegin
        w.line("@Override");
        w.line("public void onBegin(org.unlaxer.context.ParseContext ctx, org.unlaxer.parser.Parser p) {");
        if (hasScopeTree) {
            w.indent();
            w.line("org.unlaxer.dsl.runtime.ScopeStore.enter(ctx);");
            w.dedent();
        }
        w.line("}");

        // onCommit
        w.line("@Override");
        w.line("public void onCommit(org.unlaxer.context.ParseContext ctx, org.unlaxer.parser.Parser p, org.unlaxer.TokenList tokens) {");
        w.indent();
        if (hasScopeTree) {
            w.line("org.unlaxer.dsl.runtime.ScopeStore.leave(ctx);");
        }
        if (hasDeclares) {
            String symbolCapture = rule.annotations().stream()
                .filter(a -> a instanceof DeclaresAnnotation)
                .map(a -> ((DeclaresAnnotation) a).symbolCapture())
                .findFirst().orElse("");
            w.raw(ParserScopeEmitter.action(ctx, rule, symbolCapture, true));
        }
        if (backrefScopeMode) {
            String backrefCapture = rule.annotations().stream()
                .filter(a -> a instanceof BackrefAnnotation)
                .map(a -> ((BackrefAnnotation) a).name())
                .findFirst().orElse("");
            w.raw(ParserScopeEmitter.action(ctx, rule, backrefCapture, false));
        }
        if (backrefBackrefMode) {
            String backrefCapture = rule.annotations().stream()
                .filter(a -> a instanceof BackrefAnnotation)
                .map(a -> ((BackrefAnnotation) a).name())
                .findFirst().orElse("");
            w.raw(ParserScopeEmitter.equalityAction(ctx, rule, backrefCapture));
        }
        w.dedent();
        w.line("}");

        // onRollback
        w.line("@Override");
        w.line("public void onRollback(org.unlaxer.context.ParseContext ctx, org.unlaxer.parser.Parser p, org.unlaxer.TokenList tokens) {");
        if (hasScopeTree) {
            w.indent();
            w.line("org.unlaxer.dsl.runtime.ScopeStore.leave(ctx);");
            w.dedent();
        }
        w.line("}");

        // onClose (no-op)
        w.line("@Override");
        w.line("public void onClose(org.unlaxer.context.ParseContext ctx) {}");

        return w.build();
    }

    static String generateRightAssocElements(
        ParserGenerator.GenContext ctx,
        String ruleName,
        String className,
        ParserGenerator.RightAssocShape shape,
        String indent
    ) {
        String baseCode = generateElementCode(ctx, ruleName, shape.base());
        String opCode = generateElementCode(ctx, ruleName, shape.op());
        String rightCode = generateElementCode(ctx, ruleName, shape.right());
        String chainClass = getChainClassName(ctx, ruleName);
        int level = indent.length() / 4;
        IndentedWriter w = new IndentedWriter(level);

        w.line("new " + chainClass + "() {");
        w.indent();
        w.line("private static final long serialVersionUID = 1L;");
        w.line("@Override");
        w.line("public Parsers getLazyParsers() {");
        w.indent();
        w.line("return new Parsers(");
        w.indent();
        w.line(baseCode + ",");
        w.line(opCode + ",");
        w.line(rightCode);
        w.dedent();
        w.line(");");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("},");
        w.line(baseCode);

        return w.build();
    }

    /**
     * RuleBody から getLazyParsers() の中身（カンマ区切り要素リスト）を生成する。
     */
    static String generateBodyElements(ParserGenerator.GenContext ctx, String ruleName, RuleBody body, String indent) {
        List<String> elementCodes = new ArrayList<>();

        if (body instanceof ChoiceBody choice) {
            if (choice.alternatives().size() == 1) {
                // 単一代替 → SequenceBody として扱う
                for (AnnotatedElement ae : choice.alternatives().get(0).elements()) {
                    elementCodes.add(generateElementCode(ctx, ruleName, ae.element()));
                }
            } else {
                // 複数代替 → 各代替を1エントリに
                for (SequenceBody alt : choice.alternatives()) {
                    elementCodes.add(generateAlternativeCode(ctx, ruleName, alt, indent));
                }
            }
        } else if (body instanceof SequenceBody seq) {
            for (AnnotatedElement ae : seq.elements()) {
                elementCodes.add(generateElementCode(ctx, ruleName, ae.element()));
            }
        } else {
            throw new IllegalStateException("unhandled " + body);
        }

        return elementCodes.stream()
            .map(c -> indent + c)
            .collect(Collectors.joining(",\n")) + "\n";
    }

    /**
     * ChoiceBody の1つの代替（SequenceBody）をコードに変換する。
     */
    static String generateAlternativeCode(ParserGenerator.GenContext ctx, String ruleName, SequenceBody alt, String baseIndent) {
        List<AnnotatedElement> elements = alt.elements();

        if (elements.size() == 1) {
            return generateElementCode(ctx, ruleName, elements.get(0).element());
        }

        // 複数要素 → 匿名 TinyCalcLazyChain
        String chainClass = getChainClassName(ctx, ruleName);
        int innerLevel = baseIndent.length() / 4 + 1;
        IndentedWriter w = new IndentedWriter(innerLevel);

        List<String> elemCodes = new ArrayList<>();
        for (AnnotatedElement ae : elements) {
            elemCodes.add(generateElementCode(ctx, ruleName, ae.element()));
        }

        // First line has no leading indent (caller adds it via indent + c)
        w.raw("new " + chainClass + "() {\n");
        w.line("private static final long serialVersionUID = 1L;");
        w.line("@Override");
        w.line("public Parsers getLazyParsers() {");
        w.indent();
        w.line("return new Parsers(");
        String elemIndent = "    ".repeat(innerLevel + 2);
        String elemsJoined = elemCodes.stream()
            .map(c -> elemIndent + c)
            .collect(Collectors.joining(",\n"));
        w.raw(elemsJoined + "\n");
        w.line(");");
        w.dedent();
        w.line("}");
        w.raw(baseIndent + "}");

        List<String> bindings = ctx.captureBindings.get(ruleName).bindings(alt);
        return bindings.isEmpty() ? w.build() : "new __CaptureSite(" + w.build() + ", " + bindingArguments(bindings) + ")";
    }

    /**
     * 単一の AtomicElement をコードに変換する。
     * 内部的に resolveElement（解決）と renderElement（レンダリング）に分離。
     */
    static String generateElementCode(ParserGenerator.GenContext ctx, String ruleName, AtomicElement element) {
        return renderElement(resolveElement(ctx, ruleName, element), ctx.adapterShadowsWordParser, ctx.tokenStream);
    }

    // =========================================================================
    // resolveElement: AtomicElement → ElementModel（分析済みの文法位置から解決、採番しない）
    // =========================================================================

    static ElementModel resolveElement(ParserGenerator.GenContext ctx, String ruleName, AtomicElement element) {
        var plan=ctx.captureBindings.get(ruleName);
        var bindings=plan.bindings(element);
        if (plan.nested && plan.outerCapture(element)) return new ElementModel.Captured(resolveNested(ctx,ruleName,element,null),bindings);
        // A container alternative of a mixed choice keeps its boundaries; its scalar leaves are marked (#693).
        if (plan.nestedContainer(element)) return resolveNested(ctx,ruleName,element,nestedLeafBinding(ctx.grammar,element));
        return resolveFlatElement(ctx,ruleName,element);
    }
    private static String nestedLeafBinding(UBNFAST.GrammarDecl grammar, AtomicElement element) {
        return switch (NestedCaptures.shape(grammar,element,0).leaf()) {
            case TEXT -> CaptureBindingPlan.NESTED_TEXT;
            case INTEGER -> CaptureBindingPlan.NESTED_INTEGER;
            default -> null;
        };
    }
    private static ElementModel nestedLeaf(ElementModel model, String binding) {
        return new ElementModel.Boundary("VALUE",binding==null?model:new ElementModel.Captured(model,List.of(binding)));
    }
    /** {@code leaf} marks each scalar leaf of a mixed container alternative, else null. */
    private static ElementModel resolveNested(ParserGenerator.GenContext ctx,String ruleName,AtomicElement element,String leaf) {
        if (element instanceof OptionalElement e) return new ElementModel.Boundary("OPTIONAL",new ElementModel.OptionalOf(nestedBody(ctx,ruleName,e.body(),element,leaf)));
        if (element instanceof RepeatElement e) return new ElementModel.Boundary("LIST",new ElementModel.ZeroOrMoreOf(nestedItem(ctx,ruleName,repeatsRule(ctx,e.body()),nestedBody(ctx,ruleName,e.body(),element,leaf))));
        if (element instanceof OneOrMoreElement e) return new ElementModel.Boundary("LIST",new ElementModel.OneOrMoreOf(nestedItem(ctx,ruleName,repeatsRule(ctx,e.body()),resolveNested(ctx,ruleName,e.body(),leaf))));
        if (element instanceof BoundedRepeatElement e) return new ElementModel.Boundary("LIST",new ElementModel.BoundedRepeatOf(nestedItem(ctx,ruleName,repeatsRule(ctx,e.body()),resolveNested(ctx,ruleName,e.body(),leaf)),Integer.toString(e.min()),e.max()==BoundedRepeatElement.UNBOUNDED?"Integer.MAX_VALUE":Integer.toString(e.max())));
        if (element instanceof TransparentElement e && !(element instanceof UBNFAST.CatchElement)) {
            var boundary=(ElementModel.Boundary)nestedBody(ctx,ruleName,e.body(),element,leaf);
            ElementModel child=boundary.inner();
            if (element instanceof OwnedCaptureElement capture) child=new ElementModel.OwnedCapture(capture.name(),child);
            else if (element instanceof CaptureScopeElement) child=new ElementModel.CaptureScope(child);
            else child=raising(element,child);
            return new ElementModel.Boundary(boundary.kind(),child);
        }
        if (element instanceof SeparatedElement e) return new ElementModel.Boundary("LIST",new ElementModel.NestedSeparated(resolveNested(ctx,ruleName,e.element(),leaf),new ElementModel.Boundary("SEPARATOR",resolveFlatElement(ctx,ruleName,e.separator())),getChainClassName(ctx,ruleName)));
        // A transparent alias stands for its single body element; its helpers stay registered under the alias rule.
        var alias=NestedCaptures.inlinedAlias(ctx.grammar,element);
        if (alias.isPresent()) return resolveNested(ctx,alias.get().name(),NestedCaptures.aliasElement(alias.get()),leaf);
        var plain=resolveFlatElement(ctx,ruleName,element);
        if (plain instanceof ElementModel.Captured c) plain=c.inner();
        return nestedLeaf(plain,leaf);
    }
    /** A repeated body other than one reference to a rule reads trivia between items, like its flat helper chain. */
    private static ElementModel nestedItem(ParserGenerator.GenContext ctx,String ruleName,boolean reference,ElementModel item) {
        String chain=getChainClassName(ctx,ruleName);
        return reference || chain.equals(ctx.grammarName + "PlainLazyChain") ? item : new ElementModel.NestedItem(item,chain);
    }
    private static ElementModel nestedBody(ParserGenerator.GenContext ctx,String ruleName,RuleBody body,AtomicElement owner,String leaf) {
        if (isSingleAtomicElement(body)) return resolveNested(ctx,ruleName,getSingleAtomicElementFrom(body),leaf);
        return nestedLeaf(new ElementModel.ClassRef(ctx.helperName(ruleName,owner)+".class"),leaf);
    }
    /** A repeated reference: a rule reads trivia in its own chain, a token needs one around it (#1211). */
    private static ElementModel resolveRepeated(ParserGenerator.GenContext ctx, String ruleName, AtomicElement reference) {
        ElementModel item = resolveElement(ctx, ruleName, reference);
        String chain = getChainClassName(ctx, ruleName);
        return !isToken(ctx, reference) || chain.equals(ctx.grammarName + "PlainLazyChain")
            ? item : new ElementModel.RepeatedToken(item, chain);
    }
    private static boolean repeatsRule(ParserGenerator.GenContext ctx, RuleBody body) {
        return isSingleRuleRef(body) && !isToken(ctx, getSingleAtomicElementFrom(body));
    }
    private static boolean repeatsRule(ParserGenerator.GenContext ctx, AtomicElement element) {
        return isSingleRuleRef(element) && !isToken(ctx, element);
    }
    private static boolean isToken(ParserGenerator.GenContext ctx, AtomicElement element) {
        return element instanceof RuleRefElement reference && reference.namespace().isEmpty()
            && ctx.grammar.tokens().stream().anyMatch(token -> token.name().equals(reference.name()));
    }
    private static ElementModel resolveFlatElement(ParserGenerator.GenContext ctx, String ruleName, AtomicElement element) {
        final ElementModel model;
        if (element instanceof TerminalElement t) {
            model = new ElementModel.WordMatch(t.value());
        } else if (element instanceof RuleRefElement r) {
            model = resolveRuleRefModel(ctx, r.name());
        } else if (element instanceof RepeatElement rep) {
            if (isSingleRuleRef(rep.body())) {
                AtomicElement single = getSingleAtomicElementFrom(rep.body());
                model = new ElementModel.ZeroOrMoreOf(resolveRepeated(ctx, ruleName, single));
            } else {
                String helperName = ctx.helperName(ruleName, element);
                model = new ElementModel.ZeroOrMoreOf(new ElementModel.ClassRef(helperName + ".class"));
            }
        } else if (element instanceof OptionalElement opt) {
            if (isSingleAtomicElement(opt.body())) {
                AtomicElement inner = getSingleAtomicElementFrom(opt.body());
                if (inner instanceof RuleRefElement || inner instanceof TerminalElement) {
                    model = new ElementModel.OptionalOf(resolveElement(ctx, ruleName, inner));
                } else {
                    String helperName = ctx.helperName(ruleName, element);
                    model = new ElementModel.OptionalOf(new ElementModel.ClassRef(helperName + ".class"));
                }
            } else {
                String helperName = ctx.helperName(ruleName, element);
                model = new ElementModel.OptionalOf(new ElementModel.ClassRef(helperName + ".class"));
            }
        } else if (element instanceof OneOrMoreElement one) {
            if (isSingleRuleRef(one.body())) {
                AtomicElement single = getSingleAtomicElementFrom(one.body());
                model = new ElementModel.OneOrMoreOf(resolveRepeated(ctx, ruleName, single));
            } else {
                String helperName = ctx.helperName(ruleName, element);
                model = new ElementModel.OneOrMoreOf(new ElementModel.ClassRef(helperName + ".class"));
            }
        } else if (element instanceof BoundedRepeatElement bounded) {
            String minStr = String.valueOf(bounded.min());
            String maxStr = bounded.max() == BoundedRepeatElement.UNBOUNDED
                ? "Integer.MAX_VALUE"
                : String.valueOf(bounded.max());
            if (isSingleRuleRef(bounded.body())) {
                AtomicElement single = getSingleAtomicElementFrom(bounded.body());
                model = new ElementModel.BoundedRepeatOf(
                    resolveRepeated(ctx, ruleName, single), minStr, maxStr);
            } else {
                String helperName = ctx.helperName(ruleName, element);
                model = new ElementModel.BoundedRepeatOf(
                    new ElementModel.ClassRef(helperName + ".class"), minStr, maxStr);
            }
        } else if (element instanceof ReplayElement replay) {
            model = new ElementModel.Replay(replay.name());
        } else if (element instanceof UBNFAST.CatchElement caught) {
            model = new ElementModel.CatchLabels(resolveElement(ctx, ruleName, caught.child()),
                resolveElement(ctx, ruleName, caught.alternative()), caught.labels());
        } else if (element instanceof TransparentElement g) {
            // A bare reference must reach the owned boundary directly: collecting
            // it through a Chain would discard a virtual generated/projected result.
            ElementModel child = !(element instanceof GroupElement) && isSingleRuleRef(g.body())
                ? resolveElement(ctx,ruleName,getSingleAtomicElementFrom(g.body()))
                : new ElementModel.ClassRef(ctx.helperName(ruleName, element) + ".class");
            model = element instanceof OwnedCaptureElement capture
                ? new ElementModel.OwnedCapture(capture.name(), child)
                : element instanceof CaptureScopeElement ? new ElementModel.CaptureScope(child) : raising(element, child);
        } else if (element instanceof SeparatedElement sep) {
            String outerHelperName = ctx.helperName(ruleName, element);
            model = new ElementModel.ClassRef(outerHelperName + ".class");
        } else if (element instanceof ErrorElement err) {
            model = new ElementModel.ErrorExpected(err.message());
        } else {
            throw new IllegalStateException("unhandled " + element);
        }
        List<String> bindings = ctx.captureBindings.get(ruleName).bindings(element);
        return bindings.isEmpty() ? model : new ElementModel.Captured(model, bindings);
    }

    /** COMMIT / LABEL wrap their group child (#700); other transparent elements pass through. */
    private static ElementModel raising(AtomicElement element, ElementModel child) {
        if (element instanceof UBNFAST.CommitElement commit) return new ElementModel.Commit(child, commit.message());
        if (element instanceof UBNFAST.LabelElement label) return new ElementModel.Label(label.label(), child);
        return child;
    }

    private static String bindingArguments(List<String> bindings) {
        return bindings.stream().map(binding -> "\"" + ParserCodegenUtil.escapeString(binding) + "\"")
            .collect(Collectors.joining(", "));
    }

    // =========================================================================
    // resolveRuleRefModel: ルール参照名 → ElementModel（副作用なし）
    // =========================================================================

    static ElementModel resolveRuleRefModel(ParserGenerator.GenContext ctx, String name) {
        String terminator = ctx.tokenUntilMap.get(name);
        if (terminator != null) {
            return new ElementModel.UntilParser(terminator);
        }
        String laPattern = ctx.tokenLookaheadMap.get(name);
        if (laPattern != null) {
            return new ElementModel.LookaheadParser(laPattern);
        }
        String nlaPattern = ctx.tokenNegLookaheadMap.get(name);
        if (nlaPattern != null) {
            return new ElementModel.NegLookaheadParser(nlaPattern);
        }
        if (ctx.tokenAnySet.contains(name)) {
            return new ElementModel.AnyCharParser();
        }
        if (ctx.tokenEofSet.contains(name)) {
            return new ElementModel.EofParser();
        }
        if (ctx.tokenEmptySet.contains(name)) {
            return new ElementModel.EmptyParser();
        }
        String ciWord = ctx.tokenCIMap.get(name);
        if (ciWord != null) {
            return new ElementModel.IgnoreCaseWord(ciWord);
        }
        return new ElementModel.ClassRef(resolveParserClass(ctx, name));
    }

    // =========================================================================
    // renderElement / renderInner: ElementModel → String（純粋レンダリング）
    // =========================================================================

    static String renderElement(ElementModel model, boolean adapterShadowsWordParser) {
        return renderElement(model, adapterShadowsWordParser, false);
    }
    static String renderElement(ElementModel model, boolean adapterShadowsWordParser, boolean tokenStream) {
        String wordParser = tokenStream ? "org.unlaxer.dsl.runtime.Lexing.LiteralParser" : adapterShadowsWordParser
            ? "org.unlaxer.parser.elementary.WordParser" : "WordParser";
        if (model instanceof ElementModel.WordMatch m) {
            return "new " + wordParser + "(\"" + ParserCodegenUtil.escapeString(m.word()) + "\")";
        }
        if (model instanceof ElementModel.ClassRef m) {
            return "Parser.get(" + m.className() + ")";
        }
        if (model instanceof ElementModel.ErrorExpected m) {
            return "org.unlaxer.parser.ErrorMessageParser.expected(\""
                + ParserCodegenUtil.escapeString(m.message()) + "\")";
        }
        if (model instanceof ElementModel.UntilParser m) {
            return "new org.unlaxer.parser.elementary.WildCardStringTerminatorParser(\""
                + ParserCodegenUtil.escapeString(m.terminator()) + "\")";
        }
        if (model instanceof ElementModel.LookaheadParser m) {
            return "new MatchOnly(new " + wordParser + "(\"" + ParserCodegenUtil.escapeString(m.pattern()) + "\"))";
        }
        if (model instanceof ElementModel.NegLookaheadParser m) {
            return "new Not(new " + wordParser + "(\"" + ParserCodegenUtil.escapeString(m.pattern()) + "\"))";
        }
        if (model instanceof ElementModel.AnyCharParser m) {
            return "new org.unlaxer.parser.elementary.WildCardCharacterParser()";
        }
        if (model instanceof ElementModel.EofParser m) {
            return tokenStream ? "new org.unlaxer.dsl.runtime.Lexing.EofParser()" : "new org.unlaxer.parser.elementary.EndOfSourceParser()";
        }
        if (model instanceof ElementModel.EmptyParser m) {
            return tokenStream ? "new org.unlaxer.dsl.runtime.Lexing.LiteralParser(\"\")" : "new org.unlaxer.parser.elementary.EmptyParser()";
        }
        if (model instanceof ElementModel.IgnoreCaseWord m) {
            return "new org.unlaxer.parser.elementary.UnicodeIgnoreCaseWordParser(\""
                + ParserCodegenUtil.escapeString(m.word()) + "\")";
        }
        if (model instanceof ElementModel.ZeroOrMoreOf m) {
            return "new ZeroOrMore(" + renderInner(m.inner(), adapterShadowsWordParser, tokenStream) + ")";
        }
        if (model instanceof ElementModel.OneOrMoreOf m) {
            return "new OneOrMore(" + renderInner(m.inner(), adapterShadowsWordParser, tokenStream) + ")";
        }
        if (model instanceof ElementModel.OptionalOf m) {
            return "new Optional(" + renderInner(m.inner(), adapterShadowsWordParser, tokenStream) + ")";
        }
        if (model instanceof ElementModel.BoundedRepeatOf m) {
            return "new Repeat(" + renderInner(m.inner(), adapterShadowsWordParser, tokenStream) + ", " + m.min() + ", " + m.max() + ")";
        }
        if (model instanceof ElementModel.NestedItem m)
            return "new __NestedItem"+m.chainClass()+"() { @Override public Parsers getLazyParsers() { return new Parsers("+renderElement(m.item(),adapterShadowsWordParser,tokenStream)+"); } }";
        if (model instanceof ElementModel.RepeatedToken m)
            return "new "+m.chainClass()+"() { @Override public Parsers getLazyParsers() { return new Parsers("+renderElement(m.item(),adapterShadowsWordParser,tokenStream)+"); } }";
        if (model instanceof ElementModel.NestedSeparated m) {
            String item=renderElement(m.item(),adapterShadowsWordParser,tokenStream);
            String separator=renderElement(m.separator(),adapterShadowsWordParser,tokenStream);
            return "new "+m.chainClass()+"() { @Override public Parsers getLazyParsers() { return new Parsers("+item+", new ZeroOrMore(new "+m.chainClass()+"() { @Override public Parsers getLazyParsers() { return new Parsers("+separator+", "+item+"); } })); } }";
        }
        if (model instanceof ElementModel.Boundary m) return "org.unlaxer.parser.combinator.CaptureBoundaryParser."+(m.kind().equals("SEPARATOR")?"wrap":"input")+"(org.unlaxer.parser.combinator.CaptureBoundaryParser.Kind."+m.kind()+", "+renderElement(m.inner(),adapterShadowsWordParser,tokenStream)+")";
        if (model instanceof ElementModel.OwnedCapture m) {
            return "new org.unlaxer.parser.combinator.NamedCapture(\"" + ParserCodegenUtil.escapeString(m.name())
                + "\", " + renderElement(m.inner(), adapterShadowsWordParser, tokenStream) + ")";
        }
        if (model instanceof ElementModel.Replay m) {
            return "new org.unlaxer.parser.elementary.ReplayParser(\"" + ParserCodegenUtil.escapeString(m.name()) + "\")";
        }
        if (model instanceof ElementModel.CaptureScope m) {
            return "new org.unlaxer.parser.combinator.CaptureScope(" + renderElement(m.inner(), adapterShadowsWordParser, tokenStream) + ")";
        }
        if (model instanceof ElementModel.Commit m) {
            return "new org.unlaxer.parser.combinator.Commit(" + renderElement(m.inner(), adapterShadowsWordParser, tokenStream)
                + m.message().map(message -> ", \"" + ParserCodegenUtil.escapeString(message) + "\"").orElse("") + ")";
        }
        if (model instanceof ElementModel.Label m) {
            return "new org.unlaxer.parser.combinator.Label(\"" + ParserCodegenUtil.escapeString(m.label()) + "\", "
                + renderElement(m.inner(), adapterShadowsWordParser, tokenStream) + ")";
        }
        if (model instanceof ElementModel.CatchLabels m) {
            return "new org.unlaxer.parser.combinator.CatchLabels(" + renderElement(m.child(), adapterShadowsWordParser, tokenStream)
                + ", " + renderElement(m.alternative(), adapterShadowsWordParser, tokenStream) + ", "
                + m.labels().stream().map(label -> "\"" + ParserCodegenUtil.escapeString(label) + "\"")
                    .collect(java.util.stream.Collectors.joining(", ")) + ")";
        }
        if (model instanceof ElementModel.Captured m) {
            return "new __CaptureSite(" + renderElement(m.inner(), adapterShadowsWordParser, tokenStream) + ", " + bindingArguments(m.bindings()) + ")";
        }
        throw new IllegalStateException("unhandled " + model);
    }

    static String renderInner(ElementModel model, boolean adapterShadowsWordParser) {
        return renderInner(model, adapterShadowsWordParser, false);
    }
    static String renderInner(ElementModel model, boolean adapterShadowsWordParser, boolean tokenStream) {
        if (model instanceof ElementModel.ClassRef m) {
            return m.className();
        }
        return renderElement(model, adapterShadowsWordParser, tokenStream);
    }

    /** body が複数代替の ChoiceBody かどうか */
    static boolean isMultiChoice(RuleBody body) {
        return body instanceof ChoiceBody choice && choice.alternatives().size() > 1;
    }

    /** body が単一の RuleRefElement だけを含むか */
    static boolean isSingleRuleRef(RuleBody body) {
        AtomicElement single = getSingleAtomicElementFrom(body);
        return single instanceof RuleRefElement;
    }

    /** AtomicElement を単一要素の SequenceBody に包む */
    static RuleBody atomicAsRuleBody(AtomicElement element) {
        return new SequenceBody(List.of(new AnnotatedElement(element, Optional.empty(), Optional.empty())));
    }

    /** AtomicElement overload: body が直接 RuleRefElement か */
    static boolean isSingleRuleRef(AtomicElement body) {
        return body instanceof RuleRefElement;
    }

    /** body が単一の AtomicElement だけを含むか */
    static boolean isSingleAtomicElement(RuleBody body) {
        return getSingleAtomicElementFrom(body) != null;
    }

    /** AtomicElement overload: body IS the element */
    static AtomicElement getSingleAtomicElementFrom(AtomicElement body) {
        return body;
    }

    /** body から単一の AtomicElement を取り出す（なければ null） */
    static AtomicElement getSingleAtomicElementFrom(RuleBody body) {
        if (body instanceof SequenceBody seq && seq.elements().size() == 1) {
            return seq.elements().get(0).element();
        }
        if (body instanceof ChoiceBody choice && choice.alternatives().size() == 1) {
            SequenceBody seq = choice.alternatives().get(0);
            return seq.elements().size() == 1 ? seq.elements().get(0).element() : null;
        }
        return null;
    }

    /** 単一 RuleRef body からパーサークラス参照を取り出す */
    static String getSingleRuleRefClass(ParserGenerator.GenContext ctx, RuleBody body) {
        AtomicElement single = getSingleAtomicElementFrom(body);
        if (single instanceof RuleRefElement ref) {
            return resolveParserClass(ctx, ref.name());
        }
        throw new IllegalStateException("Expected single RuleRef body");
    }

    /** AtomicElement overload: element が直接 RuleRefElement のとき */
    static String getSingleRuleRefClass(ParserGenerator.GenContext ctx, AtomicElement body) {
        if (body instanceof RuleRefElement ref) {
            return resolveParserClass(ctx, ref.name());
        }
        throw new IllegalStateException("Expected RuleRefElement body");
    }

    /**
     * ルール参照名をパーサークラス参照文字列に変換する。
     * @recovery アノテーション付きルールを参照する場合は RecoveryWrapper クラスを返す。
     */
    static String resolveParserClass(ParserGenerator.GenContext ctx, String name) {
        // Reserved only by @indentation: enabled (#1113); validation rejects same-named rules and tokens.
        if (Indentations.isMarker(ctx.grammar, name)) {
            return Indentations.parserClass(name) + ".class";
        }
        // Negation / CharRange tokens → generated inner class name
        if (ctx.tokenNegationMap.containsKey(name)) {
            return ParserCodegenUtil.toParserClassName(name) + ".class";
        }
        if (ctx.tokenCharRangeMap.containsKey(name)) {
            return ParserCodegenUtil.toParserClassName(name) + ".class";
        }
        String tokenClass = ctx.tokenParserMap.get(name);
        if (tokenClass != null) {
            // 完全修飾名は wrapper inner class 経由で参照（Plan S: findDescendants 互換）
            // 短いクラス名はそのまま参照
            if (tokenClass.contains(".")) {
                return ParserCodegenUtil.toParserClassName(name) + ".class";
            }
            return tokenClass + ".class";
        }
        String semanticPredicate = ctx.semanticPredicateWrappers.get(name);
        if (semanticPredicate != null) return semanticPredicate + ".class";
        if (ctx.grammar.rules().stream().anyMatch(rule -> rule.name().equals(name) && NamePredicates.annotation(rule).isPresent()))
            return name + "NamePredicateParser.class";
        // @recovery: return recovery wrapper class if the referenced rule has @recovery
        if (ctx.recoveryRules.containsKey(name)) {
            return name + "RecoveryParser.class";
        }
        return name + "Parser.class";
    }

    /**
     * ルール参照名をパーサー生成式（完全な Java 式）に変換する。
     */
    static String resolveParserExpression(ParserGenerator.GenContext ctx, String name) {
        String terminator = ctx.tokenUntilMap.get(name);
        if (terminator != null) {
            return "new org.unlaxer.parser.elementary.WildCardStringTerminatorParser(\""
                + ParserCodegenUtil.escapeString(terminator) + "\")";
        }
        String laPattern = ctx.tokenLookaheadMap.get(name);
        if (laPattern != null) {
            String wordParser = ctx.adapterShadowsWordParser
                ? "org.unlaxer.parser.elementary.WordParser" : "WordParser";
            return "new MatchOnly(new " + wordParser + "(\"" + ParserCodegenUtil.escapeString(laPattern) + "\"))";
        }
        String nlaPattern = ctx.tokenNegLookaheadMap.get(name);
        if (nlaPattern != null) {
            String wordParser = ctx.adapterShadowsWordParser
                ? "org.unlaxer.parser.elementary.WordParser" : "WordParser";
            return "new Not(new " + wordParser + "(\"" + ParserCodegenUtil.escapeString(nlaPattern) + "\"))";
        }
        if (ctx.tokenAnySet.contains(name)) {
            return "new org.unlaxer.parser.elementary.WildCardCharacterParser()";
        }
        if (ctx.tokenEofSet.contains(name)) {
            return ctx.tokenStream ? "new org.unlaxer.dsl.runtime.Lexing.EofParser()" : "new org.unlaxer.parser.elementary.EndOfSourceParser()";
        }
        if (ctx.tokenEmptySet.contains(name)) {
            return ctx.tokenStream ? "new org.unlaxer.dsl.runtime.Lexing.LiteralParser(\"\")" : "new org.unlaxer.parser.elementary.EmptyParser()";
        }
        String ciWord = ctx.tokenCIMap.get(name);
        if (ciWord != null) {
            return "new org.unlaxer.parser.elementary.UnicodeIgnoreCaseWordParser(\""
                + ParserCodegenUtil.escapeString(ciWord) + "\")";
        }
        return "Parser.get(" + resolveParserClass(ctx, name) + ")";
    }

    /** 指定名がインライン生成式トークン（クラス参照を持たない）かどうか */
    static boolean isInlineToken(ParserGenerator.GenContext ctx, String name) {
        return ctx.tokenUntilMap.containsKey(name)
            || ctx.tokenLookaheadMap.containsKey(name)
            || ctx.tokenNegLookaheadMap.containsKey(name)
            || ctx.tokenAnySet.contains(name)
            || ctx.tokenEofSet.contains(name)
            || ctx.tokenEmptySet.contains(name)
            || ctx.tokenCIMap.containsKey(name);
        // Note: Regex / Negation / CharRange tokens generate named inner classes — NOT inline
    }

    static String getChainClassName(ParserGenerator.GenContext ctx, String ruleName) {
        if (ctx.namedWhitespaceByRule.containsKey(ruleName)) return ctx.grammarName + ctx.namedWhitespaceByRule.get(ruleName) + "LazyChain";
        if (ctx.lineCommentRules.contains(ruleName)) return ctx.grammarName + "LineCommentLazyChain";
        boolean useDelimited = ctx.useDelimitedChainByRule.getOrDefault(ruleName, false);
        if (useDelimited && ctx.hasDelimitedChain) {
            return ctx.grammarName + "LazyChain";
        }
        return ctx.grammarName + "PlainLazyChain";
    }

    static String getRuleWhitespaceStyle(RuleDecl rule) {
        return rule.annotations().stream()
            .filter(a -> a instanceof WhitespaceAnnotation)
            .map(a -> (WhitespaceAnnotation) a)
            .reduce((first, second) -> second)
            .map(w -> org.unlaxer.dsl.bootstrap.WhitespaceDefinitions.normalize(w.style().orElse("javaStyle")))
            .orElse(null);
    }

    static String getRuleInterleaveProfile(RuleDecl rule) {
        return rule.annotations().stream()
            .filter(a -> a instanceof InterleaveAnnotation)
            .map(a -> (InterleaveAnnotation) a)
            .map(InterleaveAnnotation::profile)
            .reduce((first, second) -> second)
            .map(v -> v.trim().toLowerCase())
            .orElse(null);
    }

    static ParserGenerator.RightAssocShape getRightAssocShape(RuleDecl rule) {
        boolean rightAssoc = rule.annotations().stream().anyMatch(a -> a instanceof RightAssocAnnotation);
        if (!rightAssoc) {
            return null;
        }
        SequenceBody seq = getSingleSequenceFrom(rule.body());
        if (seq == null || seq.elements().size() != 2) {
            return null;
        }
        AtomicElement base = seq.elements().get(0).element();
        AtomicElement second = seq.elements().get(1).element();
        if (!(second instanceof RepeatElement repeat)) {
            return null;
        }
        SequenceBody repeatSeq = getSingleSequenceFrom(repeat.body());
        if (repeatSeq == null || repeatSeq.elements().size() != 2) {
            return null;
        }
        AtomicElement op = repeatSeq.elements().get(0).element();
        AtomicElement right = repeatSeq.elements().get(1).element();
        if (!(right instanceof RuleRefElement rightRef) || !rule.name().equals(rightRef.name())) {
            // Canonical right-assoc shape only: Base { Op Self }.
            return null;
        }
        return new ParserGenerator.RightAssocShape(base, op, right);
    }

    static SequenceBody getSingleSequenceFrom(RuleBody body) {
        if (body instanceof SequenceBody seq) {
            return seq;
        }
        if (body instanceof ChoiceBody choice && choice.alternatives().size() == 1) {
            return choice.alternatives().get(0);
        }
        return null;
    }

}
