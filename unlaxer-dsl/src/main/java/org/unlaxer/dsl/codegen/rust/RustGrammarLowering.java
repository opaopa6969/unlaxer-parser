package org.unlaxer.dsl.codegen.rust;

import org.unlaxer.dsl.bootstrap.UBNFAST;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;
import org.unlaxer.dsl.bootstrap.TokenAdapterRegistry;
import org.unlaxer.dsl.codegen.RecoverySupport;
import org.unlaxer.dsl.codegen.EnumSchema;
import org.unlaxer.dsl.codegen.CommonFieldSchema;
import org.unlaxer.dsl.codegen.rust.GrammarIR.*;

/** Validates the entire input before emitting anything; unsupported syntax never silently degrades. */
public final class RustGrammarLowering {
    private static final int MAX_PREDICTOR_ATOMS = 64;
    private static final int MAX_ANALYSIS_DEPTH = 256;
    private final GrammarDecl grammar;
    private final TokenAdapterRegistry adapters;
    private final Map<String, Integer> ruleIds = new LinkedHashMap<>();
    private final Map<String, Expression> tokens = new LinkedHashMap<>();
    private final List<Expression> bodies = new ArrayList<>();
    private final List<MappingAnnotation> mappings = new ArrayList<>();
    private final List<Boolean> skips = new ArrayList<>();
    private final List<String> comparisons = new ArrayList<>();
    private final List<Operator> operators = new ArrayList<>();
    private final List<String> catalogs = new ArrayList<>();
    private final List<Boolean> longestChoices = new ArrayList<>();
    private final List<Boolean> uniqueLongestChoices = new ArrayList<>();
    private final List<Boolean> predictiveChoices = new ArrayList<>();
    private final List<RecoveryAnnotation> recoveries = new ArrayList<>();
    private final Set<Integer> nullableRules = new HashSet<>();
    private int analysisDepth;
    private boolean nestedRule;
    /** Whether the rule being lowered reads trivia between the elements of a sequence. */
    private boolean ruleTrivia;
    /** Lowering the inside of a nested capture, where container alternatives keep their boundaries (#693). */
    private boolean nestedCaptured;
    private String deferredAssocError;
    /** Solved recursive rule shapes, without and with enum nodes; null until the first revisit. */
    private final Shape[][] recursiveShapes = new Shape[2][];
    /** The Empty state of lowering.rs FixedShape; null is Unknown, any other shape is a Value. */
    private static final Shape FIXED_EMPTY = new Shape(null, null);
    private static final Shape TEXT_SHAPE = new Shape(Kind.TEXT, Cardinality.ONE);
    private record Shape(Kind kind, Cardinality cardinality, String enumName) {
        Shape(Kind kind,Cardinality cardinality) { this(kind,cardinality,null); }
    }

    private RustGrammarLowering(GrammarDecl grammar) {
        this.grammar = grammar;
        this.adapters = TokenAdapterRegistry.requireValid(grammar);
    }

    private void enterAnalysis() {
        if (analysisDepth >= MAX_ANALYSIS_DEPTH) throw unsupported("structural analysis depth exceeds 256");
        analysisDepth++;
    }

    private void leaveAnalysis() { analysisDepth--; }

    public static GrammarIR lower(GrammarDecl grammar) {
        org.unlaxer.dsl.codegen.GrammarValidator.requireValidBoundedRepeatElements(grammar);
        org.unlaxer.dsl.bootstrap.PrecedenceLevels.requireNoOverflow(grammar);
        org.unlaxer.dsl.bootstrap.RegexRetirement.requireValid(grammar);
        org.unlaxer.dsl.codegen.NestedCaptures.requireValid(grammar);
        org.unlaxer.dsl.codegen.RaisingOperators.requireValid(grammar);
        var commonFields = CommonFieldEmitter.families(grammar);
        EnumSchema.validate(grammar);
        org.unlaxer.dsl.codegen.TypeofConstraints.validate(grammar);
        org.unlaxer.dsl.codegen.EvalSchema.specifications(grammar);
        org.unlaxer.dsl.codegen.EmbeddedGrammarEmitter.declarations(grammar);
        var ir = new RustGrammarLowering(grammar).run();
        CommonFieldEmitter.validate(commonFields, ir);
        RustEvalEmitter.apply(grammar, ir, "");
        return ir;
    }

    private void requireValidDeclarations() {
        var issues = org.unlaxer.dsl.codegen.GrammarValidator.validateRustDeclarations(grammar);
        if (issues.isEmpty()) return;
        var issue = issues.get(0);
        var rule = grammar.rules().stream().filter(r -> r.name().equals(issue.rule())).findFirst().orElse(null);
        String detail;
        switch (issue.code()) {
            case "E-MAPPING-DUPLICATE-PARAM", "E-MAPPING-MISSING-CAPTURE", "E-MAPPING-UNLISTED-CAPTURE" ->
                detail = "@mapping params must match capture names on " + issue.rule();
            case "E-WHITESPACE-GLOBAL-DUPLICATE" -> detail = "duplicate setting whitespace";
            case "E-WHITESPACE-GLOBAL-STYLE", "E-WHITESPACE-RULE-STYLE" -> {
                var lexical = org.unlaxer.dsl.bootstrap.LexicalCompiler.compile(grammar);
                var styles = new ArrayList<String>();
                if (rule == null) {
                    for (var setting : grammar.settings()) if (setting.key().equals("whitespace")) {
                        if (!(setting.value() instanceof StringSettingValue value)) {
                            throw new IllegalArgumentException(issue.code() + ": Rust subset: block setting whitespace");
                        }
                        styles.add(value.value());
                    }
                } else for (var annotation : rule.annotations()) if (annotation instanceof WhitespaceAnnotation value)
                    styles.add(value.style().orElse("javaStyle"));
                for (String style : styles) {
                    try { org.unlaxer.dsl.bootstrap.WhitespaceDefinitions.resolve(style, lexical); }
                    catch (IllegalArgumentException error) {
                        String message = error.getMessage();
                        // Replace the old generic code; keep the original explanation.
                        if (message.startsWith("E-WHITESPACE: ")) message = message.substring("E-WHITESPACE: ".length());
                        throw new IllegalArgumentException(issue.code() + ": " + message);
                    }
                }
                throw new IllegalStateException("whitespace diagnostic without invalid style");
            }
            case "E-WHITESPACE-RULE-DUPLICATE" -> detail = "duplicate @whitespace on " + issue.rule();
            case "E-PRECEDENCE-DUPLICATE" -> detail = "duplicate @precedence on " + issue.rule();
            case "E-PRECEDENCE-NO-ASSOC", "E-ASSOC-NO-PRECEDENCE" ->
                detail = "associativity and @precedence must occur together on " + issue.rule();
            case "E-ASSOC-BOTH" -> detail = "duplicate/conflicting associativity on " + issue.rule();
            case "E-ANNOTATION-INTERLEAVE-PROFILE" -> detail = "interleave profile " + rule.annotations().stream()
                .filter(InterleaveAnnotation.class::isInstance).map(InterleaveAnnotation.class::cast).findFirst().orElseThrow().profile();
            case "E-ANNOTATION-SCOPETREE-MODE" -> detail = "scopeTree mode " + rule.annotations().stream()
                .filter(ScopeTreeAnnotation.class::isInstance).map(ScopeTreeAnnotation.class::cast).findFirst().orElseThrow().mode();
            case "E-ANNOTATION-DUPLICATE-INTERLEAVE" -> detail = "duplicate @interleave on " + issue.rule();
            case "E-ANNOTATION-DUPLICATE-SCOPETREE" -> detail = "duplicate @scopeTree on " + issue.rule();
            case "E-ANNOTATION-RECOVERY-SYNC" -> detail = "@recovery(sync=...) has no sync token on " + issue.rule();
            case "E-LONGEST-CHOICE-SHAPE" -> detail = "@longestChoice requires multiple alternatives on " + issue.rule();
            case "E-ASSOC-NO-MAPPING", "E-ASSOC-MAPPING-PARAM", "E-ASSOC-MISSING-CAPTURE", "E-ASSOC-NO-REPEAT",
                 "E-RIGHTASSOC-NONCANONICAL" -> {
                boolean right = rule.annotations().stream().anyMatch(RightAssocAnnotation.class::isInstance);
                detail = right ? "@rightAssoc requires left { op Self } with scalar base and params=[left, op, right] on " + issue.rule()
                    : "@leftAssoc requires left { op right } with scalar operands and params=[left, op, right] on " + issue.rule();
            }
            case "E-RULE-UNDEFINED" -> detail = issue.message();
            default -> throw new IllegalStateException("unhandled declaration diagnostic " + issue.code());
        }
        if (issue.code().equals("E-ASSOC-NO-MAPPING")) {
            // Root projection can fail before assoc rewriting; preserve that explanation.
            deferredAssocError = issue.code() + ": Rust subset: " + detail;
            return;
        }
        // Keep the host label in the explanation, with the stable code first like other E-* errors.
        throw new IllegalArgumentException(issue.code() + ": Rust subset: " + detail);
    }

    private GrammarIR run() {
        try {
            return runWithDeclarations();
        } catch (IllegalArgumentException error) {
            if (deferredAssocError == null) throw error;
            if (error.getMessage().equals("Rust subset: root must resolve to exactly one AST node"))
                throw new IllegalArgumentException("E-ASSOC-NO-MAPPING: " + error.getMessage());
            throw new IllegalArgumentException(deferredAssocError);
        }
    }

    private GrammarIR runWithDeclarations() {
        if (!grammar.imports().isEmpty()) throw unsupported("imports");
        // Match GenContext's lexical profile refusal before a semantic combination error (#1006).
        if (org.unlaxer.dsl.codegen.SemanticPredicates.enabled(grammar)) {
            org.unlaxer.dsl.codegen.TokenStreamGrammar.requireValid(grammar);
            org.unlaxer.dsl.codegen.GlobalComment.requireValid(grammar);
        }
        org.unlaxer.dsl.codegen.LexicalContexts.requireValid(grammar);
        org.unlaxer.dsl.codegen.Indentations.requireValid(grammar);
        org.unlaxer.dsl.codegen.NamePredicates.requireValid(grammar);
        org.unlaxer.dsl.codegen.SemanticPredicates.requireValid(grammar);
        var lexical = org.unlaxer.dsl.bootstrap.LexicalCompiler.compile(grammar);
        org.unlaxer.dsl.codegen.TokenStreamGrammar.requireValid(grammar);
        org.unlaxer.dsl.codegen.GlobalComment.requireValid(grammar);
        requireValidDeclarations();
        boolean lineComments = org.unlaxer.dsl.codegen.GlobalComment.lineComments(grammar);
        boolean whitespace = false;
        String globalStyle = "none";
        Set<String> settings = new HashSet<>();
        Set<String> memoSafeTokens = new HashSet<>();
        for (var setting : grammar.settings()) {
            if (Set.of("tokenAdapter", "tokenContract", "embedded", "embedding", "comment").contains(setting.key())) continue;
            if (setting.key().equals("feature")) {
                if (!org.unlaxer.dsl.bootstrap.UBNFFeatures.validate(grammar).isEmpty()) throw unsupported("invalid feature");
                continue;
            }
            if (!setting.key().equals("memoSafeToken") && !settings.add(setting.key())) {
                throw unsupported("duplicate setting " + setting.key());
            }
            if (!(setting.value() instanceof StringSettingValue value)) {
                if (setting.key().equals("memoSafeToken")) {
                    throw unsupported("memoSafeToken requires token alias string");
                }
                throw unsupported("block setting " + setting.key());
            }
            if (setting.key().equals("whitespace")) {
                globalStyle = value.value();
                org.unlaxer.dsl.bootstrap.WhitespaceDefinitions.resolve(globalStyle, lexical);
                whitespace = globalStyle.trim().equalsIgnoreCase("javaStyle");
            } else if (setting.key().equals("memoSafeToken")) {
                String alias = value.value().trim();
                if (!memoSafeTokens.add(alias)) {
                    throw unsupported("duplicate memoSafeToken alias " + alias);
                }
                TokenDecl token = grammar.tokens().stream()
                    .filter(candidate -> candidate.name().equals(alias))
                    .findFirst().orElseThrow(() -> unsupported("memoSafeToken undefined token alias " + alias));
                if (!(token instanceof TokenDecl.Simple)
                    && !(token instanceof TokenDecl.Declarative)
                    && !(token instanceof TokenDecl.Adapter adapter
                        && TokenAdapterRegistry.isBuiltin(adapter.id(), Integer.parseInt(adapter.version())))) {
                    throw unsupported(token instanceof TokenDecl.Adapter
                        ? "memoSafeToken alias must name a Simple or built-in Adapter token " + alias
                        : "memoSafeToken alias must name a Simple token " + alias);
                }
            } else if (setting.key().equals("literalBoundary")) {
                if (!value.value().equals("none")) throw unsupported("literalBoundary must be none");
            } else if (!setting.key().equals("tokenStream") && !setting.key().equals("package") && !setting.key().equals("indentation") && !setting.key().equals("automaticSemicolon")
                && !(setting.key().equals("ubnf") && value.value().matches("v[12]"))) {
                throw unsupported("setting " + setting.key());
            }
        }
        for (var token : grammar.tokens()) {
            Expression value = token instanceof TokenDecl.Declarative
                ? new LexicalToken(token.name(), lexical.get(token.name())) : token(token);
            if (tokens.putIfAbsent(token.name(), value) != null) throw unsupported("duplicate token " + token.name());
        }
        // Reserved only when opted in; validation rejects same-named rules and tokens (#1113).
        for (String marker : org.unlaxer.dsl.codegen.Indentations.reserved(grammar)) tokens.put(marker, new IndentationToken(marker));
        int root = -1;
        boolean hasScope = grammar.rules().stream().flatMap(rule -> rule.annotations().stream())
            .anyMatch(annotation -> annotation instanceof ScopeTreeAnnotation);
        List<Effects> ruleEffects = new ArrayList<>();
        List<Boolean> ruleWhitespace = new ArrayList<>();
        boolean hasLocalTrivia = false;
        Map<String, String> methods = new LinkedHashMap<>();
        for (int i = 0; i < grammar.rules().size(); i++) {
            var rule = grammar.rules().get(i);
            if (ruleIds.putIfAbsent(rule.name(), i) != null || tokens.containsKey(rule.name())) {
                throw unsupported("duplicate rule/token " + rule.name());
            }
            MappingAnnotation mapping = null;
            boolean skip = rule.annotations().stream().anyMatch(SkipAnnotation.class::isInstance);
            boolean leftAssoc = false;
            boolean rightAssoc = false;
            boolean longestChoice = false;
            boolean uniqueLongestChoice = false;
            boolean predictiveChoice = false;
            RecoveryAnnotation recovery = null;
            Integer precedence = null;
            Boolean localWhitespace = null;
            boolean interleave = false;
            String catalog = null;
            ScopeMode scopeMode = null;
            Declaration declares = null;
            String backref = null;
            for (var annotation : rule.annotations()) {
                if (annotation instanceof RootAnnotation) {
                    if (root != -1) throw unsupported("multiple @root annotations");
                    root = i;
                } else if (annotation instanceof MappingAnnotation value) {
                    if (mapping != null) throw unsupported("multiple @mapping on " + rule.name());
                    boolean projectsMapping = !skip && !EnumSchema.isEnum(rule);
                    if (projectsMapping) identifier(CommonFieldSchema.rustName(value.className()));
                    String previous = projectsMapping
                        ? methods.putIfAbsent(methodName(CommonFieldSchema.rustName(value.className())), value.className()) : null;
                    if (previous != null && !previous.equals(value.className())) {
                        throw unsupported("mapping method collision " + previous + " / " + value.className());
                    }
                    mapping = new MappingAnnotation(CommonFieldSchema.rustName(value.className()), value.paramNames());
                } else if (annotation instanceof NamePredicateAnnotation || annotation instanceof PredicateAnnotation) {
                    // Applied around this rule body after structural lowering.
                } else if (annotation instanceof LexicalContextAnnotation) {
                    // Applied around this rule body after structural lowering.
                } else if (annotation instanceof EnumAnnotation || annotation instanceof CommonFieldAnnotation) {
                    // Typed value schema is lowered separately from recognition.
                } else if (annotation instanceof EvalAnnotation) {
                    // Evaluator defaults are generated separately from parser IR.
                } else if (annotation instanceof DocAnnotation) {
                    // Preserved as ordered tooling metadata on the lowered rule below.
                } else if (annotation instanceof SkipAnnotation) {
                    // The complete projection boundary is carried separately from syntax.
                } else if (annotation instanceof LeftAssocAnnotation) {
                    if (leftAssoc || rightAssoc) throw unsupported("duplicate/conflicting associativity on " + rule.name());
                    leftAssoc = true;
                } else if (annotation instanceof RightAssocAnnotation) {
                    if (leftAssoc || rightAssoc) throw unsupported("duplicate/conflicting associativity on " + rule.name());
                    rightAssoc = true;
                } else if (annotation instanceof LongestChoiceAnnotation) {
                    if (longestChoice) throw unsupported("duplicate @longestChoice on " + rule.name());
                    longestChoice = true;
                } else if (annotation instanceof UniqueLongestChoiceAnnotation) {
                    if (uniqueLongestChoice) throw unsupported("duplicate @uniqueLongestChoice on " + rule.name());
                    uniqueLongestChoice = true;
                } else if (annotation instanceof PredictiveChoiceAnnotation) {
                    if (predictiveChoice) throw unsupported("duplicate @predictiveChoice on " + rule.name());
                    predictiveChoice = true;
                } else if (annotation instanceof RecoveryAnnotation value) {
                    if (recovery != null) throw unsupported("duplicate @recovery on " + rule.name());
                    recovery = value;
                } else if (annotation instanceof PrecedenceAnnotation value) {
                    if (precedence != null) throw unsupported("duplicate @precedence on " + rule.name());
                    precedence = value.level();
                } else if (annotation instanceof WhitespaceAnnotation value) {
                    if (localWhitespace != null) throw unsupported("duplicate @whitespace on " + rule.name());
                    String style = value.style().orElse("javaStyle");
                    org.unlaxer.dsl.bootstrap.WhitespaceDefinitions.resolve(style, lexical);
                    localWhitespace = style.trim().equalsIgnoreCase("javaStyle");
                } else if (annotation instanceof InterleaveAnnotation value) {
                    if (interleave) throw unsupported("duplicate @interleave on " + rule.name());
                    String profile = value.profile().trim();
                    if (!profile.equals("javaStyle") && !profile.equals("commentsAndSpaces")) {
                        throw unsupported("interleave profile " + value.profile());
                    }
                    interleave = true;
                } else if (annotation instanceof ScopeTreeAnnotation value) {
                    if (scopeMode != null) throw unsupported("duplicate @scopeTree on " + rule.name());
                    scopeMode = switch (value.mode().trim()) {
                        case "lexical" -> ScopeMode.LEXICAL;
                        case "dynamic" -> ScopeMode.DYNAMIC;
                        default -> throw unsupported("scopeTree mode " + value.mode());
                    };
                } else if (annotation instanceof DeclaresAnnotation value) {
                    if (declares != null) throw unsupported("duplicate @declares on " + rule.name());
                    declares = new Declaration(value.symbolCapture(), value.description());
                } else if (annotation instanceof BackrefAnnotation value) {
                    if (backref != null) throw unsupported("duplicate @backref on " + rule.name());
                    backref = value.name();
                } else if (annotation instanceof CatalogAnnotation value) {
                    if (catalog != null) throw unsupported("duplicate @catalog on " + rule.name());
                    catalog = value.context();
                } else if (annotation instanceof SimpleAnnotation) {
                    // Retained metadata, generated as if absent like Java; reported as
                    // W-ANNOTATION-IGNORED by SimpleAnnotations.warnings (#715).
                } else throw unsupported("annotation " + annotation + " on " + rule.name());
            }
            comparisons.add(hasScope ? null : backref);
            String scopedBackref = hasScope ? backref : null;
            ruleEffects.add(scopeMode == null && declares == null && scopedBackref == null ? null
                : new Effects(scopeMode, declares, scopedBackref));
            if (longestChoice && (!(rule.body() instanceof ChoiceBody choice)
                || choice.alternatives().size() < 2)) {
                throw unsupported("@longestChoice requires multiple alternatives on " + rule.name());
            }
            if (longestChoice && (leftAssoc || rightAssoc)) {
                throw unsupported("@longestChoice conflicts with associativity on " + rule.name());
            }
            if (predictiveChoice && (!(rule.body() instanceof ChoiceBody choice)
                || choice.alternatives().size() < 2)) {
                throw unsupported("@predictiveChoice requires multiple alternatives on " + rule.name());
            }
            if (predictiveChoice && (leftAssoc || rightAssoc || longestChoice)) {
                throw unsupported("@predictiveChoice conflicts with associativity/@longestChoice on " + rule.name());
            }
            if (uniqueLongestChoice) {
                if (!(rule.body() instanceof ChoiceBody choice) || choice.alternatives().size() < 2
                    || choice.alternatives().size() > 64)
                    throw unsupported("@uniqueLongestChoice requires 2 to 64 alternatives on " + rule.name());
                if (leftAssoc || rightAssoc || longestChoice || predictiveChoice)
                    throw unsupported("conflicting @uniqueLongestChoice on " + rule.name());
            }
            uniqueLongestChoices.add(uniqueLongestChoice);
            longestChoices.add(longestChoice);
            predictiveChoices.add(predictiveChoice);
            recoveries.add(recovery);
            hasLocalTrivia |= localWhitespace != null || interleave;
            ruleWhitespace.add(localWhitespace == null ? whitespace || interleave : localWhitespace);
            mappings.add(EnumSchema.isEnum(rule) || CommonFieldSchema.isSum(grammar, rule) ? null : mapping);
            skips.add(skip);
            operators.add(leftAssoc || rightAssoc || precedence != null
                ? new Operator(leftAssoc ? Associativity.LEFT : rightAssoc ? Associativity.RIGHT : Associativity.NONE, precedence == null ? -1 : precedence)
                : null);
            catalogs.add(catalog);
        }
        if (root == -1) throw unsupported("exactly one @root is required");
        for (var rule : grammar.rules()) {
            nestedRule=org.unlaxer.dsl.codegen.NestedCaptures.enabled(rule);
            ruleTrivia=lineComments && inheritsTrivia(rule) || !ruleStyle(rule, globalStyle).trim().equalsIgnoreCase("none");
            bodies.add(body(rule.body()));
        }
        nestedRule=false;
        ruleTrivia=false;
        boolean changed;
        do {
            changed = false;
            for (int i = 0; i < bodies.size(); i++) if (nullable(bodies.get(i))) changed |= nullableRules.add(i);
        } while (changed);
        bodies.forEach(this::checkRepetition);
        for (int i = 0; i < bodies.size(); i++) checkLeftRecursion(i, new HashSet<>(), new HashSet<>());
        if (!skippedProjection(new Reference(root), new HashSet<>())) {
            Shape rootShape = shape(root, new HashSet<>(), true);
            if (rootShape.cardinality() != Cardinality.ONE
                || (rootShape.kind() != Kind.NODE && rootShape.kind() != Kind.ENUM)) {
                throw unsupported("root must resolve to exactly one AST node");
        }
        }
        var enumRoots = EnumSchema.rootEnums(grammar);
        List<Rule> rules = new ArrayList<>();
        Map<String, Mapping> variants = new LinkedHashMap<>();
        for (int i = 0; i < bodies.size(); i++) {
            Map<String, Shape> captures = captures(bodies.get(i));
            if (comparisons.get(i) != null && !captures.containsKey(comparisons.get(i))) {
                throw unsupported("missing rule-effect capture " + comparisons.get(i));
            }
            Effects effects = ruleEffects.get(i);
            if (effects != null) {
                if (effects.declares() != null && !captures.containsKey(effects.declares().symbolCapture())) {
                    throw unsupported("missing rule-effect capture " + effects.declares().symbolCapture());
                }
                if (effects.backref() != null && !captures.containsKey(effects.backref())) {
                    throw unsupported("missing rule-effect capture " + effects.backref());
                }
            }
            var annotation = mappings.get(i);
            Catalog catalog = null;
            if (catalogs.get(i) != null) {
                if (captures.isEmpty()) throw unsupported("@catalog requires at least one capture on " + grammar.rules().get(i).name());
                catalog = new Catalog(catalogs.get(i), captures.keySet().stream().sorted().toList());
            }
            Mapping mapping = null;
            if (enumRoots.containsKey(grammar.rules().get(i).name())) {
                String name = grammar.rules().get(i).name();
                mapping = new Mapping(enumRoots.get(name),
                    List.of(new Field("value", Kind.ENUM, Cardinality.ONE, name)));
            } else if (annotation == null) {
                // Helper-local captures remain CST metadata; only a mapping publishes AST fields.
            } else {
                if (new HashSet<>(annotation.paramNames()).size() != annotation.paramNames().size()
                    || (!captures.keySet().containsAll(annotation.paramNames())
                        || !java.util.stream.Stream.concat(annotation.paramNames().stream(), org.unlaxer.dsl.codegen.TypeofConstraints.captures(grammar.rules().get(i)).stream()).collect(java.util.stream.Collectors.toSet()).containsAll(captures.keySet()))) {
                    throw unsupported("@mapping params must match capture names on " + grammar.rules().get(i).name());
                }
                List<Field> fields = new ArrayList<>();
                for (String name : annotation.paramNames()) {
                    if (!skips.get(i)) {
                        identifier(name);
                        if (Set.of("span", "semantics").contains(name)) throw unsupported("capture name " + name + " is reserved");
                    }
                    Shape shape = captures.get(name);
                    fields.add(org.unlaxer.dsl.codegen.NestedCaptures.enabled(grammar.rules().get(i))
                        ? new Field(name,Kind.NESTED,Cardinality.ONE,null,org.unlaxer.dsl.codegen.NestedCaptures.field(grammar,grammar.rules().get(i),name))
                        : new Field(name, shape.kind(), shape.cardinality(),shape.enumName()));
                }
                mapping = new Mapping(annotation.className(), fields);
            }
            // NestedCaptures has already checked the fold of a nested owner.
            boolean flat = !org.unlaxer.dsl.codegen.NestedCaptures.enabled(grammar.rules().get(i));
            if (flat && operators.get(i) != null && operators.get(i).associativity() == Associativity.LEFT) {
                checkLeftAssoc(i, mapping);
            }
            if (flat && operators.get(i) != null && operators.get(i).associativity() == Associativity.RIGHT) {
                lowerRightAssoc(i, mapping);
            }
            if (skips.get(i)) mapping = null;
            if (mapping != null) variants.merge(mapping.name(), mapping, this::mergeMappings);
            Expression ruleBody = bodies.get(i);
            if (uniqueLongestChoices.get(i)) {
                ruleBody = new UniqueLongestChoice(((Choice) ruleBody).alternatives());
            } else if (longestChoices.get(i)) {
                ruleBody = new LongestChoice(((Choice) ruleBody).alternatives());
            } else if (predictiveChoices.get(i)) {
                List<Expression> alternatives = ((Choice) ruleBody).alternatives();
                Map<Integer, Predictor> predictorCache = new LinkedHashMap<>();
                ruleBody = new PredictiveChoice(alternatives, alternatives.stream()
                    .map(alternative -> firstPredictor(alternative, new HashSet<>(), predictorCache)).toList());
            }
            var documentation = grammar.rules().get(i).annotations().stream()
                .filter(DocAnnotation.class::isInstance).map(DocAnnotation.class::cast)
                .map(DocAnnotation::text).toList();
            final int ruleIndex = i;
            rules.add(new Rule(grammar.rules().get(i).name(), ruleBody, mapping, operators.get(i), catalog, skips.get(i), documentation, EnumSchema.isEnum(grammar.rules().get(i)) ? EnumSchema.literals(grammar.rules().get(i)) : List.of(),
                org.unlaxer.dsl.codegen.TypeofConstraints.collect(grammar.rules().get(i)).stream()
                    .map(value -> new TypeConstraint(constraintField(value.capture(), captures, grammar.rules().get(ruleIndex)), constraintField(value.reference(), captures, grammar.rules().get(ruleIndex)))).toList()));
        }
        List<Rule> rewritten = new ArrayList<>();
        boolean hasValues = variants.values().stream().flatMap(mapping -> mapping.fields().stream())
            .anyMatch(field -> field.kind() == Kind.VALUE) || rules.stream().flatMap(rule -> rule.typeConstraints().stream())
                .anyMatch(value -> value.capture().kind() == Kind.VALUE || value.reference().kind() == Kind.VALUE);
        for (int i = 0; i < rules.size(); i++) {
            Rule rule = rules.get(i);
            Mapping mapping = rule.mapping() == null ? null : variants.get(rule.mapping().name());
            if (mapping != null) {
                var declared = grammar.rules().get(i);
                mapping = new Mapping(mapping.name(), mapping.fields().stream().map(field ->
                    field.kind()!=Kind.NESTED && org.unlaxer.dsl.codegen.NumericFields.isInteger(grammar, declared, field.name())
                        ? new Field(field.name(), Kind.INTEGER, field.cardinality()) : field).toList());
            }
            Expression expression = hasValues && !rule.skip()
                ? mapping == null ? retainHelperValue(rule.body()) : retainTextValues(rule.body(), projectionMapping(mapping, rule.typeConstraints()))
                : rule.body();
            // Rewrite only after source-level shapes have been analyzed: this synthetic choice
            // is not a heterogeneous source choice and must not introduce text sentinels.
            if (rule.operator() != null && rule.operator().associativity() == Associativity.RIGHT) {
                expression = rightAssocBody(expression);
            }
            // Every rule resolves against the grammar default, never against its caller.
            String style = ruleStyle(grammar.rules().get(i), globalStyle);
            var definition = org.unlaxer.dsl.bootstrap.WhitespaceDefinitions.resolve(style, lexical);
            if (definition != null) expression = new LexicalTriviaScope(expression, definition);
            else if (hasLocalTrivia || lineComments || !globalStyle.equalsIgnoreCase("none") && !globalStyle.equalsIgnoreCase("javaStyle"))
                expression = new TriviaScope(expression, ruleWhitespace.get(i), lineComments && inheritsTrivia(grammar.rules().get(i)));
            for (var annotation : grammar.rules().get(i).annotations()) if (annotation instanceof LexicalContextAnnotation context)
                expression = new LexicalContextScope(expression, org.unlaxer.dsl.codegen.LexicalContexts.terminals(grammar, context));
            if (org.unlaxer.dsl.codegen.Indentations.isBlock(grammar, grammar.rules().get(i))) expression = new IndentationScope(expression);
            if (ruleEffects.get(i) != null) expression = new RuleEffects(expression, ruleEffects.get(i));
            if (comparisons.get(i) != null) expression = new CaptureEquality(expression, comparisons.get(i));
            if (recoveries.get(i) != null) {
                RecoveryAnnotation recovery = recoveries.get(i);
                List<String> tokens = recovery.mode() == org.unlaxer.dsl.bootstrap.UBNFAST.RecoveryMode.SYNC
                    ? RecoverySupport.syncTokens(rule.name(), recovery)
                    : RecoverySupport.followTokens(grammar, rule.name());
                GrammarIR.RecoveryMode mode = switch (recovery.mode()) {
                    case SYNC -> GrammarIR.RecoveryMode.SYNC;
                    case AUTO -> tokens.isEmpty() ? GrammarIR.RecoveryMode.SYNC : GrammarIR.RecoveryMode.BEFORE_SYNC;
                    case SKIP -> GrammarIR.RecoveryMode.SKIP;
                };
                if (recovery.mode() == org.unlaxer.dsl.bootstrap.UBNFAST.RecoveryMode.AUTO && tokens.isEmpty()) {
                    tokens = List.of(";");
                }
                expression = new Recovery(expression, mode, RecoverySupport.validateSyncTokens(tokens),
                    "syntax error: skipped to sync point");
            }
            var predicate=org.unlaxer.dsl.codegen.NamePredicates.annotation(grammar.rules().get(i));
            if(predicate.isPresent()) {
                var value=predicate.get(); expression=new NamePredicate(expression,value.snapshot(),value.version(),value.name(),value.kind());
            }
            if(i==root && org.unlaxer.dsl.codegen.NamePredicates.enabled(grammar)) expression=new NameResolutionScope(expression,
                org.unlaxer.dsl.codegen.NamePredicates.requirements(grammar).stream().map(value->new NameRequirement(value.id(),value.version())).toList());
            var semanticPredicate = org.unlaxer.dsl.codegen.SemanticPredicates.annotation(grammar.rules().get(i));
            if (semanticPredicate.isPresent()) expression = new SemanticPredicate(expression, semanticPredicate.get().name());
            if (i == root && org.unlaxer.dsl.codegen.SemanticPredicates.enabled(grammar)) expression = new SemanticPredicateScope(
                expression, org.unlaxer.dsl.codegen.SemanticPredicates.requirements(grammar));
            var sourceRule = grammar.rules().get(i);
            var effectiveMapping = mapping;
            rewritten.add(new Rule(rule.name(), expression, mapping, rule.operator(), rule.catalog(), rule.skip(), rule.documentation(),rule.enumLiterals(), rule.typeConstraints().stream().map(value ->
                    new TypeConstraint(boundConstraintField(value.capture(), effectiveMapping, sourceRule), boundConstraintField(value.reference(), effectiveMapping, sourceRule))).toList()));
        }
        return AssociativeSpines.refine(grammar, new GrammarIR(rewritten, root, whitespace));
    }

    private static Mapping projectionMapping(Mapping mapping, List<TypeConstraint> constraints) {
        var fields = new LinkedHashMap<String, Field>();
        for (Field field : mapping.fields()) fields.put(field.name(), field);
        for (TypeConstraint value : constraints) {
            fields.putIfAbsent(value.capture().name(), value.capture());
            fields.putIfAbsent(value.reference().name(), value.reference());
        }
        return new Mapping(mapping.name(), List.copyOf(fields.values()));
    }

    private Field constraintField(String name, Map<String, Shape> captures, RuleDecl rule) {
        if (org.unlaxer.dsl.codegen.NestedCaptures.enabled(rule)) return new Field(name, Kind.NESTED, Cardinality.ONE, null, org.unlaxer.dsl.codegen.NestedCaptures.field(grammar, rule, name));
        Shape shape = captures.get(name);
        if (shape == null) throw unsupported("E-TYPEOF-UNKNOWN-CAPTURE: " + name);
        return new Field(name, shape.kind(), shape.cardinality(), shape.enumName());
    }
    private static boolean integerConstraint(GrammarDecl grammar, RuleDecl rule, String name) {
        if (org.unlaxer.dsl.codegen.NestedCaptures.enabled(rule)) {
            String type = org.unlaxer.dsl.codegen.TypeofConstraints.valueType(grammar, rule, name);
            return type.equals("int") || type.equals("Optional<Integer>") || type.equals("List<Integer>");
        }
        // Same capture rule as numeric_fields.rs, without Java's whole-grammar AST inference (#758).
        return org.unlaxer.dsl.codegen.NumericFields.isConstraintInteger(grammar, rule, name);
    }

    private Field boundConstraintField(Field field, Mapping mapping, RuleDecl sourceRule) {
        Field bound = mapping == null ? field : mapping.fields().stream()
            .filter(value -> value.name().equals(field.name())).findFirst().orElse(field);
        return bound.kind() != Kind.NESTED && integerConstraint(grammar, sourceRule, field.name())
            ? new Field(field.name(), Kind.INTEGER, field.cardinality()) : bound;
    }

    /** The whitespace style of {@code rule}: its own annotation, then {@code @interleave}, then the grammar's. */
    private static String ruleStyle(UBNFAST.RuleDecl rule, String globalStyle) {
        return rule.annotations().stream().filter(WhitespaceAnnotation.class::isInstance)
            .map(WhitespaceAnnotation.class::cast).map(a -> a.style().orElse("javaStyle")).findFirst()
            .orElse(inheritsTrivia(rule) ? globalStyle : "javaStyle");
    }
    private static boolean inheritsTrivia(UBNFAST.RuleDecl rule) {
        return rule.annotations().stream().noneMatch(a -> a instanceof WhitespaceAnnotation || a instanceof InterleaveAnnotation);
    }

    private static boolean whitespaceStyle(String style) {
        String normalized = style.trim();
        if (normalized.equalsIgnoreCase("javaStyle")) return true;
        if (normalized.equalsIgnoreCase("none")) return false;
        throw unsupported("whitespace " + style);
    }

    private Mapping mergeMappings(Mapping left, Mapping right) {
        if (left.fields().size() != right.fields().size()) {
            throw unsupported("incompatible shared mapping schema " + left.name());
        }
        List<Field> fields = new ArrayList<>();
        for (int i = 0; i < left.fields().size(); i++) {
            Field a = left.fields().get(i);
            Field b = right.fields().get(i);
            if (!a.name().equals(b.name()) || a.cardinality() != b.cardinality()) {
                throw unsupported("incompatible shared mapping schema " + left.name());
            }
            if (a.kind() == Kind.NESTED || b.kind() == Kind.NESTED) {
                if (!a.equals(b)) throw unsupported("E-NESTED-SHAPE: incompatible shared mapping schema " + left.name());
                fields.add(a);
                continue;
            }
            Kind kind = a.kind() == b.kind() && java.util.Objects.equals(a.enumName(),b.enumName()) ? a.kind() : Kind.VALUE;
            fields.add(new Field(a.name(), kind, a.cardinality(),kind == Kind.ENUM ? a.enumName() : null));
        }
        return new Mapping(left.name(), fields);
    }

    /** Keep scalar helper/item delimiters, without collapsing a many-valued helper. */
    private Expression retainHelperValue(Expression expression) {
        Expression projected = retainTextValues(expression, null);
        Shape shape = shape(expression, new HashSet<>());
        return shape.kind() == Kind.VALUE && shape.cardinality() != Cardinality.MANY
            ? new ValueBoundary(projected) : projected;
    }

    private Expression retainTextValues(Expression expression, Mapping mapping) {
        enterAnalysis();
        try {
            if (expression instanceof TextValue ignored) {
                return expression;
            }
            if (expression instanceof GeneralBody general) return general.withChild(retainTextValues(general.child(), mapping));
            if (expression instanceof CatchLabels caught) return new CatchLabels(retainTextValues(caught.child(), mapping),
                retainTextValues(caught.alternative(), mapping), caught.labels());
            if (expression instanceof Capture capture) {
                Expression child = retainTextValues(capture.expression(), mapping);
                if (mapping != null && mapping.fields().stream().anyMatch(field ->
                        field.name().equals(capture.name()) && field.kind() == Kind.VALUE)) {
                    Shape shape = shape(capture.expression(), new HashSet<>());
                    if (shape.kind() == Kind.TEXT) child = new TextValue(child);
                    else if (shape.kind() == Kind.VALUE && shape.cardinality() != Cardinality.MANY) {
                        child = new ValueBoundary(child);
                    }
                }
                return new Capture(capture.name(), child);
            }
            if (expression instanceof Choice choice) {
                boolean mixed = shape(choice, new HashSet<>()).kind() == Kind.VALUE;
                return new Choice(choice.alternatives().stream().map(alternative -> {
                    Expression child = retainTextValues(alternative, mapping);
                    return mixed && shape(alternative, new HashSet<>()).kind() == Kind.TEXT
                        ? new TextValue(child) : child;
                }).toList());
            }
            if (expression instanceof LongestChoice choice) {
                boolean mixed = shape(new Choice(choice.alternatives()), new HashSet<>()).kind() == Kind.VALUE;
                return new LongestChoice(choice.alternatives().stream().map(alternative -> {
                    Expression child = retainTextValues(alternative, mapping);
                    return mixed && shape(alternative, new HashSet<>()).kind() == Kind.TEXT
                        ? new TextValue(child) : child;
                }).toList());
            }
            if (expression instanceof UniqueLongestChoice choice) {
                boolean mixed = shape(new Choice(choice.alternatives()), new HashSet<>()).kind() == Kind.VALUE;
                return new UniqueLongestChoice(choice.alternatives().stream().map(alternative -> {
                    Expression child = retainTextValues(alternative, mapping);
                    return mixed && shape(alternative, new HashSet<>()).kind() == Kind.TEXT
                        ? new TextValue(child) : child;
                }).toList());
            }
            if (expression instanceof PredictiveChoice choice) {
                boolean mixed = shape(new Choice(choice.alternatives()), new HashSet<>()).kind() == Kind.VALUE;
                return new PredictiveChoice(choice.alternatives().stream().map(alternative -> {
                    Expression child = retainTextValues(alternative, mapping);
                    return mixed && shape(alternative, new HashSet<>()).kind() == Kind.TEXT
                        ? new TextValue(child) : child;
                }).toList(), choice.predictors());
            }
            if (expression instanceof Sequence sequence) {
                return new Sequence(sequence.elements().stream()
                    .map(child -> retainTextValues(child, mapping)).toList());
            }
            if (expression instanceof Delimited delimited) {
                return new Delimited(retainTextValues(delimited.child(), mapping));
            }
            if (expression instanceof OptionalExpr optional) {
                return new OptionalExpr(mapping == null
                    ? retainHelperValue(optional.child()) : retainTextValues(optional.child(), mapping));
            }
            if (expression instanceof Repeat repeat) {
                return new Repeat(mapping == null
                    ? retainHelperValue(repeat.child()) : retainTextValues(repeat.child(), mapping), repeat.min(), repeat.max());
            }
            if (expression instanceof Separated separated) {
                return new Separated(mapping == null
                    ? retainHelperValue(separated.child()) : retainTextValues(separated.child(), mapping),
                    retainTextValues(separated.separator(), mapping));
            }
            return expression;
        } finally {
            leaveAnalysis();
        }
    }

    private Expression rightAssocBody(Expression expression) {
        Sequence sequence = (Sequence) expression;
        Expression left = sequence.elements().get(0);
        Sequence tail = (Sequence) ((Repeat) sequence.elements().get(1)).child();
        return new Choice(List.of(new Sequence(List.of(left, tail.elements().get(0), tail.elements().get(1))), left));
    }

    /** Validate only the semantic skeleton; retain every delimiter in the emitted body. */
    private static List<Expression> assocSkeleton(Expression expression) {
        if (!(expression instanceof Sequence sequence)) return List.of();
        return sequence.elements().stream()
            .filter(element -> !assocDelimiter(element))
            .toList();
    }

    private static boolean assocDelimiter(Expression expression) {
        if (expression instanceof Literal || expression instanceof LexicalLiteral || expression instanceof EmptyWordToken) return true;
        if (expression instanceof OptionalExpr optional) return literalDelimiterBody(optional.child());
        if (expression instanceof Repeat repeat)
            return repeat.min() == 0 && repeat.max() == null && literalDelimiterBody(repeat.child());
        return false;
    }

    // Only one Optional/Repeat around a literal sequence: no recursive semantic inference.
    private static boolean literalDelimiterBody(Expression expression) {
        if (expression instanceof Literal || expression instanceof LexicalLiteral || expression instanceof EmptyWordToken) return true;
        return expression instanceof Sequence sequence && !sequence.elements().isEmpty()
            && sequence.elements().stream().allMatch(element ->
                element instanceof Literal || element instanceof LexicalLiteral || element instanceof EmptyWordToken);
    }

    private void checkLeftAssoc(int rule, Mapping mapping) {
        List<Expression> sequence = assocSkeleton(bodies.get(rule));
        List<Expression> tail = sequence.size() == 2 && sequence.get(1) instanceof Repeat repeat
            ? assocSkeleton(repeat.child()) : List.of();
        if (mapping == null || !mapping.fields().stream().map(Field::name).toList().equals(List.of("left", "op", "right"))
            || sequence.size() != 2
            || !(sequence.get(0) instanceof Capture left) || !left.name().equals("left")
            || !(sequence.get(1) instanceof Repeat repeat) || repeat.min() != 0 || repeat.max() != null
            || tail.size() != 2
            || !(tail.get(0) instanceof Capture op) || !op.name().equals("op")
            || !(tail.get(1) instanceof Capture right) || !right.name().equals("right")
            || !captures(left.expression()).isEmpty() || !captures(op.expression()).isEmpty()
            || !captures(right.expression()).isEmpty()
            || mapping.fields().get(0).cardinality() != Cardinality.ONE
            || !mapping.fields().get(1).equals(new Field("op", Kind.TEXT, Cardinality.MANY))
            || mapping.fields().get(2).cardinality() != Cardinality.MANY
            || mapping.fields().get(0).kind() != mapping.fields().get(2).kind()
            || shape(right.expression(), new HashSet<>()).cardinality() != Cardinality.ONE) {
            throw unsupported(
                    "@leftAssoc requires left { op right } with scalar operands and params=[left,"
                        + " op, right] on "
                            + grammar.rules().get(rule).name());
        }
    }

    /** Preserve the declared vector fields, but parse at most one recursive right operand. */
    private Expression lowerRightAssoc(int rule, Mapping mapping) {
        // Preserve the syntax boundary used by Java's canonical parser rewrite.
        final SequenceBody declared;
        var switchSubject = grammar.rules().get(rule).body();
        if (switchSubject instanceof SequenceBody sequence) {
            declared = sequence;
        } else if (switchSubject instanceof ChoiceBody choice && choice.alternatives().size() == 1) {
            declared = choice.alternatives().get(0);
        } else {
            declared = null;
        }
        if (declared == null || declared.elements().size() != 2
            || !(declared.elements().get(1).element() instanceof RepeatElement)
            || mapping == null || !mapping.fields().stream().map(Field::name).toList().equals(List.of("left", "op", "right"))
            || !(bodies.get(rule) instanceof Sequence sequence) || sequence.elements().size() != 2
            || !(sequence.elements().get(0) instanceof Capture left) || !left.name().equals("left")
            || !(sequence.elements().get(1) instanceof Repeat repeat) || repeat.min() != 0 || repeat.max() != null
            || !(repeat.child() instanceof Sequence tail) || tail.elements().size() != 2
            || !(tail.elements().get(0) instanceof Capture op) || !op.name().equals("op")
            || !(tail.elements().get(1) instanceof Capture right) || !right.name().equals("right")
            || !(right.expression() instanceof Reference self) || self.rule() != rule
            || !captures(left.expression()).isEmpty() || !captures(op.expression()).isEmpty()
            || mapping.fields().get(0).cardinality() != Cardinality.ONE
            || !mapping.fields().get(1).equals(new Field("op", Kind.TEXT, Cardinality.MANY))
            || !mapping.fields().get(2).equals(new Field("right", skips.get(rule) ? Kind.TEXT : Kind.NODE, Cardinality.MANY))) {
            throw unsupported(
                    "@rightAssoc requires left { op Self } with scalar base and params=[left, op,"
                        + " right] on "
                            + grammar.rules().get(rule).name());
        }
        return new Choice(List.of(new Sequence(List.of(left, op, right)), left));
    }

    private boolean nestedMixed(RuleBody body) {
        if(!nestedRule)return false;
        return org.unlaxer.dsl.codegen.NestedCaptures.mixed(grammar,body,nestedCaptured);
    }
    private Expression body(RuleBody body) {
        if (body instanceof ChoiceBody choice) {
            return choice.alternatives().size() == 1 ? body(choice.alternatives().get(0))
                : new Choice(choice.alternatives().stream().map(alt -> {
                    Expression lowered = body(alt);
                    Expression value=alt.elements().size() == 1 ? ((Sequence) lowered).elements().get(0) : lowered;
                    if (nestedMixed(body)) {
                        var shape=org.unlaxer.dsl.codegen.NestedCaptures.body(grammar,alt,0);
                        var leaf=shape.leaf();
                        if(!shape.containers().isEmpty())value=nestedBoundary(value,leaf);
                        else if(leaf==Kind.TEXT)value=new TextValue(value);
                        else if(leaf==Kind.INTEGER)value=new ValueBoundary(value);
                    }
                    return value;
                }).toList());
        }
        if (body instanceof SequenceBody sequence) {
            return new Sequence(sequence.elements().stream().map(element -> {
                if (element.captureName().isEmpty()) return atomic(element.element());
                // Nested captures lower transparent aliases as their single body element (see NestedCaptures.inlinedAlias).
                if (nestedRule) return new Capture(element.captureName().get(), nestedBoundary(captured(org.unlaxer.dsl.codegen.NestedCaptures.expandAliases(grammar,element.element()),true),null));
                return capture(element.captureName().get(), atomic(element.element()));
            }).toList());
        }
        throw new IllegalStateException("unhandled " + body);
    }

    private Expression captured(AtomicElement element, boolean inside) {
        boolean outer=nestedCaptured;
        nestedCaptured=inside;
        try { return atomic(element); } finally { nestedCaptured=outer; }
    }

    /** Java generates {@code Lexing.LiteralParser} for literals and {@code EMPTY} in these grammars. */
    private boolean lexicalLiterals() {
        return org.unlaxer.dsl.codegen.TokenStreamGrammar.enabled(grammar)
            || org.unlaxer.dsl.codegen.LexicalContexts.enabled(grammar);
    }

    private Expression atomic(AtomicElement element) {
        if (element instanceof TerminalElement terminal) {
            // Java emits WordParser(""), which never matches, unless lexical
            // literals are enabled; then its literal parser accepts zero width.
            if (terminal.value().isEmpty() && !lexicalLiterals()) return new EmptyWordToken();
            if (!terminal.value().isEmpty() && lexicalLiterals()) {
                return new LexicalLiteral(scalarText(terminal.value()));
            }
            return new Literal(scalarText(terminal.value()));
        }
        if (element instanceof ErrorElement error) {
            return new ErrorExpected(scalarText(error.message()));
        }
        if (element instanceof RuleRefElement reference) {
            if (reference.namespace().isPresent()) throw unsupported("qualified rule reference");
            if (tokens.containsKey(reference.name())) return tokens.get(reference.name());
            Integer id = ruleIds.get(reference.name());
            if (id == null) throw unsupported("unknown reference " + reference.name());
            return new Reference(id);
        }
        if (element instanceof UBNFAST.OwnedCaptureElement capture) {
            return new OwnedCapture(scalarText(capture.name()), singleBody(capture.body(), true));
        }
        if (element instanceof UBNFAST.ReplayElement replay) return new Replay(scalarText(replay.name()));
        if (element instanceof UBNFAST.CaptureScopeElement scope) return new CaptureScope(singleBody(scope.body(), true));
        if (element instanceof UBNFAST.CommitElement commit) {
            return new Commit(singleBody(commit.body(), true), commit.message().map(this::scalarText).orElse(null));
        }
        if (element instanceof UBNFAST.LabelElement label) return new Label(scalarText(label.label()), singleBody(label.body(), true));
        if (element instanceof UBNFAST.CatchElement caught) {
            return new CatchLabels(singleBody(caught.child().body(), true), singleBody(caught.alternative().body(), true),
                caught.labels().stream().map(this::scalarText).toList());
        }
        if (element instanceof GroupElement group) {
            return body(group.body());
        }
        if (element instanceof OptionalElement optional) {
            return new OptionalExpr(singleBody(optional.body(), false));
        }
        if (element instanceof RepeatElement repeat) {
            Expression child = singleBody(repeat.body(), true);
            return new Repeat(repeatsToken(repeat.body()) ? new Delimited(child) : child, 0, null);
        }
        if (element instanceof OneOrMoreElement repeat) {
            return new Repeat(repeatedAtom(repeat.body()), 1, null);
        }
        if (element instanceof BoundedRepeatElement repeat) {
            return new Repeat(repeatedAtom(repeat.body()), repeat.min(),
                repeat.max() == BoundedRepeatElement.UNBOUNDED ? null : repeat.max());
        }
        if (element instanceof SeparatedElement separated) {
            return new Separated(atomic(separated.element()), captured(separated.separator(),false));
        }
        throw unsupported(element.getClass().getSimpleName());
    }

    // Match the Java generator's direct optional/ref-repeat optimization, including trivia boundaries.
    private Expression singleBody(RuleBody body, boolean onlyReference) {
        Expression lowered = body(body);
        if (lowered instanceof Sequence sequence && sequence.elements().size() == 1) {
            Expression child = sequence.elements().get(0);
            Expression bare = child instanceof Capture capture ? capture.expression() : child;
            RuleBody sourceBody = body instanceof ChoiceBody choice && choice.alternatives().size() == 1
                ? choice.alternatives().get(0) : body;
            if (sourceBody instanceof SequenceBody source && source.elements().size() == 1
                && source.elements().get(0).element() instanceof RuleRefElement) return child;
            if (!onlyReference && (bare instanceof Literal || bare instanceof LexicalLiteral || bare instanceof EmptyWordToken)) return child;
        }
        return lowered;
    }

    /** Whether a repeat of {@code body} is one token whose items need the trivia of this rule (#1211). */
    private boolean repeatsToken(RuleBody body) {
        SequenceBody sequence = body instanceof ChoiceBody choice
            ? choice.alternatives().size() == 1 ? choice.alternatives().get(0) : null : (SequenceBody) body;
        return sequence != null && sequence.elements().size() == 1 && repeatsToken(sequence.elements().get(0).element());
    }
    private boolean repeatsToken(AtomicElement atom) {
        return ruleTrivia && atom instanceof RuleRefElement reference
            && grammar.tokens().stream().anyMatch(token -> token.name().equals(reference.name()));
    }

    private Expression repeatedAtom(AtomicElement atom) {
        Expression child = atomic(atom);
        // Java wraps repeated choices/literals/tokens in a DelimitedChain outside their capture site.
        if (repeatsToken(atom) || child instanceof Choice || child instanceof Literal || child instanceof LexicalLiteral || child instanceof EmptyWordToken) return new Delimited(child);
        return atom instanceof RuleRefElement || child instanceof Sequence
            ? child : new Sequence(List.of(child));
    }

    /** {@code leaf} marks each scalar leaf of a mixed container alternative, else null. */
    private Expression nestedBoundary(Expression expression, Kind leaf) {
        // Trivia of a one-element sequence or repeated item belongs around the value, as in Java's item chain.
        var whole=wholeBoundary(expression,leaf);
        if (whole.kind()!=BoundaryKind.VALUE || !org.unlaxer.dsl.codegen.NestedCaptures.readsTrivia(grammar)) return whole;
        if (expression instanceof Sequence s && s.elements().size()==1) return new Sequence(List.of(nestedBoundary(s.elements().get(0),leaf)));
        return expression instanceof Delimited d ? new Delimited(nestedBoundary(d.child(),leaf)) : whole;
    }
    private CaptureBoundary wholeBoundary(Expression expression, Kind leaf) {
        if (expression instanceof Sequence s && s.elements().size()==1) {
            var inner=wholeBoundary(s.elements().get(0),leaf);
            return new CaptureBoundary(inner.kind(),new Sequence(List.of(inner.child())));
        }
        if (expression instanceof GeneralBody general) {
            var inner=wholeBoundary(general.child(),leaf);
            return new CaptureBoundary(inner.kind(),general.withChild(inner.child()));
        }
        if (expression instanceof Delimited d) { var inner=wholeBoundary(d.child(),leaf); return new CaptureBoundary(inner.kind(),new Delimited(inner.child())); }
        if (expression instanceof OptionalExpr o) return new CaptureBoundary(BoundaryKind.OPTIONAL,new OptionalExpr(nestedBoundary(o.child(),leaf)));
        if (expression instanceof Repeat r) return new CaptureBoundary(BoundaryKind.LIST,new Repeat(nestedBoundary(r.child(),leaf),r.min(),r.max()));
        if (expression instanceof Separated s) return new CaptureBoundary(BoundaryKind.LIST,new Separated(nestedBoundary(s.child(),leaf),new CaptureBoundary(BoundaryKind.SEPARATOR,s.separator())));
        return new CaptureBoundary(BoundaryKind.VALUE,leaf==Kind.TEXT?new TextValue(expression):leaf==Kind.INTEGER?new ValueBoundary(expression):expression);
    }

    // A capture on a quantifier denotes its elements, not the concatenated text of the wrapper.
    // FlatContainerCaptures mirrors the rejection below on the source tree for the validator.
    private Expression capture(String name, Expression expression) {
        if (expression instanceof Sequence sequence && sequence.elements().size() == 1) {
            Expression inner = sequence.elements().get(0);
            while (inner instanceof Sequence nested && nested.elements().size() == 1) inner = nested.elements().get(0);
            if (inner instanceof OptionalExpr || inner instanceof Repeat || inner instanceof Separated) {
                // Not a Rust subset limit: every generator rejects it (#1155).
                throw new IllegalArgumentException(org.unlaxer.dsl.codegen.FlatContainerCaptures.message(name));
            }
        }
        if (expression instanceof Delimited delimited) {
            return new Delimited(capture(name, delimited.child()));
        }
        if (expression instanceof OptionalExpr optional) {
            return new OptionalExpr(capture(name, optional.child()));
        }
        if (expression instanceof Repeat repeat) {
            return new Repeat(capture(name, repeat.child()), repeat.min(), repeat.max());
        }
        if (expression instanceof Separated separated) {
            return new Separated(capture(name, separated.child()), separated.separator());
        }
        return new Capture(name, expression);
    }

    private Predictor firstPredictor(
        Expression expression, Set<Integer> visiting, Map<Integer, Predictor> cache
    ) {
        // A failing hint must still be tried so it can contribute its expected candidate.
        if (expression instanceof ErrorExpected ignored) return new AnyPredictor();
        if (nullable(expression)) return new AnyPredictor();
        if (expression instanceof LexicalLiteral literal) return new LiteralPredictor(literal.text());
        if (expression instanceof Literal literal && !literal.text().isEmpty()) {
            return new LiteralPredictor(literal.text());
        }
        if (expression instanceof NumberToken ignored) {
            return new NumberPredictor();
        }
        if (expression instanceof IdentifierToken ignored) {
            return new IdentifierPredictor();
        }
        if (expression instanceof QuotedToken quoted) {
            return new QuotedPredictor(quoted.quote());
        }
        if (expression instanceof Reference reference) {
            if (recoveries.get(reference.rule()) != null || nullableRules.contains(reference.rule())
                || !visiting.add(reference.rule())) {
                return new AnyPredictor();
            }
            Predictor result = cache.get(reference.rule());
            if (result == null) {
                result = firstPredictor(bodies.get(reference.rule()), visiting, cache);
                cache.put(reference.rule(), result);
            }
            visiting.remove(reference.rule());
            return result;
        }
        if (expression instanceof Sequence sequence) {
            return sequence.elements().isEmpty() || nullable(sequence.elements().get(0))
                ? new AnyPredictor() : firstPredictor(sequence.elements().get(0), visiting, cache);
        }
        if (expression instanceof Choice choice) {
            return combinePredictors(choice.alternatives(), visiting, cache);
        }
        if (expression instanceof LongestChoice choice) {
            return combinePredictors(choice.alternatives(), visiting, cache);
        }
        if (expression instanceof UniqueLongestChoice choice) {
            return combinePredictors(choice.alternatives(), visiting, cache);
        }
        // A raising operator can fail at any code point, so no predictor may skip it (#700).
        if (expression instanceof Commit || expression instanceof Label || expression instanceof CatchLabels) {
            return new AnyPredictor();
        }
        if (expression instanceof GeneralBody general) return firstPredictor(general.child(), visiting, cache);
        if (expression instanceof Capture capture) {
            return firstPredictor(capture.expression(), visiting, cache);
        }
        if (expression instanceof Delimited delimited) {
            return firstPredictor(delimited.child(), visiting, cache);
        }
        if (expression instanceof TextValue text) {
            return firstPredictor(text.child(), visiting, cache);
        }
        if (expression instanceof CaptureBoundary boundary) return firstPredictor(boundary.child(),visiting,cache);
        if (expression instanceof ValueBoundary boundary) {
            return firstPredictor(boundary.child(), visiting, cache);
        }
        if (expression instanceof RuleEffects effects) {
            return firstPredictor(effects.child(), visiting, cache);
        }
        if (expression instanceof CaptureEquality equality) {
            return firstPredictor(equality.child(), visiting, cache);
        }
        if (expression instanceof Repeat repeat && repeat.min() > 0) {
            return firstPredictor(repeat.child(), visiting, cache);
        }
        if (expression instanceof Separated separated) {
            return firstPredictor(separated.child(), visiting, cache);
        }
        return new AnyPredictor();
    }

    private Predictor combinePredictors(
        List<Expression> alternatives, Set<Integer> visiting, Map<Integer, Predictor> cache
    ) {
        List<Predictor> predictors = new ArrayList<>();
        for (Expression alternative : alternatives) {
            Predictor predictor = firstPredictor(alternative, new HashSet<>(visiting), cache);
            if (!appendPredictorAtoms(predictors, predictor)) return new AnyPredictor();
        }
        return predictors.size() == 1 ? predictors.get(0) : new AnyOfPredictor(predictors);
    }

    private boolean appendPredictorAtoms(List<Predictor> predictors, Predictor predictor) {
        if (predictor instanceof AnyPredictor) return false;
        if (predictor instanceof AnyOfPredictor anyOf) {
            for (Predictor nested : anyOf.alternatives()) {
                if (!appendPredictorAtoms(predictors, nested)) return false;
            }
            return true;
        }
        if (!predictors.contains(predictor)) {
            if (predictors.size() == MAX_PREDICTOR_ATOMS) return false;
            predictors.add(predictor);
        }
        return true;
    }

    private boolean nullable(Expression expression) {
        if (expression instanceof Replay) return true;
        if (expression instanceof GeneralBody general) return nullable(general.child());
        if (expression instanceof CatchLabels caught) return nullable(caught.asChoice());
        if (expression instanceof CaptureBoundary b) { return nullable(b.child()); }
        if (expression instanceof LexicalToken token) return token.expression().nullable();
        if (expression instanceof Literal literal) return literal.text().isEmpty();
        if (expression instanceof ErrorExpected ignored) {
            return false;
        }
        if (expression instanceof CustomToken ignored) {
            // An external function can succeed without consuming; neither host may assume otherwise.
            return true;
        }
        if (expression instanceof EmptyToken || expression instanceof EmptyLiteralToken) {
            return true;
        }
        if (expression instanceof EofToken ignored) {
            return true;
        }
        // Layout markers may consume nothing when a delimiter already skipped the line break (#1113).
        if (expression instanceof IndentationToken ignored) return true;
        if (expression instanceof IndentationScope scope) return nullable(scope.child());
        if (expression instanceof LookaheadToken ignored) {
            return true;
        }
        if (expression instanceof UntilToken ignored) {
            return true;
        }
        if (expression instanceof Reference reference) {
            return nullableRules.contains(reference.rule());
        }
        if (expression instanceof Capture capture) {
            return nullable(capture.expression());
        }
        if (expression instanceof Delimited delimited) {
            return nullable(delimited.child());
        }
        if (expression instanceof Sequence sequence) {
            return sequence.elements().stream().allMatch(this::nullable);
        }
        if (expression instanceof Choice choice) {
            return choice.alternatives().stream().anyMatch(this::nullable);
        }
        if (expression instanceof PredictiveChoice choice) {
            return choice.alternatives().stream().anyMatch(this::nullable);
        }
        if (expression instanceof OptionalExpr ignored) {
            return true;
        }
        if (expression instanceof Repeat repeat) {
            return repeat.min() == 0 || nullable(repeat.child());
        }
        if (expression instanceof Separated separated) {
            return nullable(separated.child());
        }
        return false;
    }

    private Expression token(TokenDecl token) {
        if (token instanceof TokenDecl.Adapter adapter) {
            var descriptor = adapters.find(adapter.id(), Integer.parseInt(adapter.version())).orElseThrow();
            if (!descriptor.builtin()) return new CustomToken(descriptor.rustPath());
            return switch (descriptor.id()) {
                case "tinyexpression.string" -> new Choice(List.of(new QuotedToken('"'), new QuotedToken('\'')));
                case "tinyexpression.code-start" -> new CodeStartToken();
                case "tinyexpression.code-end" -> new CodeEndToken();
                case "tinyexpression.long-code-block" -> new LongCodeBlockToken();
                default -> throw unsupported("unknown builtin adapter " + descriptor.id());
            };
        }
        if (token instanceof TokenDecl.Simple simple) {
            Expression supported = simpleToken(simple.parserClass());
            if (supported == null) throw unsupported("external token " + simple.parserClass());
            return supported;
        }
        if (token instanceof TokenDecl.Any ignored) {
            return new AnyToken();
        }
        if (token instanceof TokenDecl.Eof ignored) {
            return new EofToken();
        }
        if (token instanceof TokenDecl.Empty ignored) {
            return lexicalLiterals() ? new EmptyLiteralToken() : new EmptyToken();
        }
        if (token instanceof TokenDecl.CaseInsensitive ci) {
            if (ci.word().isEmpty()) throw unsupported("empty CI literal " + ci.name());
            return new CaseInsensitiveToken(scalarText(ci.word()));
        }
        if (token instanceof TokenDecl.CharRange range) {
            if (range.min() > range.max() || Character.isSurrogate(range.min()) || Character.isSurrogate(range.max())) {
                throw unsupported("invalid character range " + range.name());
            }
            return new CharRangeToken(range.min(), range.max());
        }
        if (token instanceof TokenDecl.Negation negation) {
            return new ExceptToken(scalarText(negation.excludedChars()));
        }
        if (token instanceof TokenDecl.Until until) {
            return new UntilToken(scalarText(until.terminator()));
        }
        if (token instanceof TokenDecl.Lookahead lookahead) {
            return new LookaheadToken(scalarText(lookahead.pattern()), true);
        }
        if (token instanceof TokenDecl.NegativeLookahead lookahead) {
            return new LookaheadToken(scalarText(lookahead.pattern()), false);
        }
        throw unsupported("token " + token.name() + " (" + token.getClass().getSimpleName() + ")");
    }

    /** Uses exactly the same table as lowering, without loading a parser class. */
    public static boolean supportsSimpleToken(String parserClass) {
        return simpleToken(parserClass) != null;
    }

    private static Expression simpleToken(String parserClass) {
        if (parserClass == null) return null;
        return switch (parserClass) {
                case "GraphemeParser", "org.unlaxer.parser.elementary.GraphemeParser" -> new GraphemeToken();
                case "NumberParser", "org.unlaxer.parser.elementary.NumberParser" -> new NumberToken();
                case "DigitParser", "org.unlaxer.parser.posix.DigitParser" -> new CharRangeToken('0', '9');
                case "IdentifierParser", "org.unlaxer.parser.clang.IdentifierParser" -> new IdentifierToken();
                case "SingleQuotedParser", "org.unlaxer.parser.elementary.SingleQuotedParser" -> new QuotedToken('\'');
                case "DoubleQuotedParser", "org.unlaxer.parser.elementary.DoubleQuotedParser" -> new QuotedToken('"');
                case "org.unlaxer.tinyexpression.parser.StringLiteralParser" ->
                    new Choice(List.of(new QuotedToken('"'), new QuotedToken('\'')));
                case "org.unlaxer.tinyexpression.parser.javalang.CodeStartParser" -> new CodeStartToken();
                case "org.unlaxer.tinyexpression.parser.javalang.CodeEndParser" -> new CodeEndToken();
                case "org.unlaxer.tinyexpression.parser.javalang.LongCodeBlockParser" -> new LongCodeBlockToken();
                case "EndOfSourceParser", "org.unlaxer.parser.elementary.EndOfSourceParser" -> new EofToken();
                default -> null;
            };
    }

    private String scalarText(String text) {
        if (text.codePoints().anyMatch(c -> c >= Character.MIN_SURROGATE && c <= Character.MAX_SURROGATE)) {
            throw unsupported("unpaired surrogate in token/literal text");
        }
        return text;
    }

    private void checkRepetition(Expression expression) {
        if (expression instanceof GeneralBody general) { checkRepetition(general.child()); return; }
        if (expression instanceof CatchLabels caught) { checkRepetition(caught.asChoice()); return; }
        if (expression instanceof CaptureBoundary b) { checkRepetition(b.child()); return; }
        if (expression instanceof Repeat repeat) {
            // Generated repeats use JavaRepeat: one successful zero-progress iteration stops.
            // Nullable bodies are safe here; source left-recursion analysis remains separate.
            checkRepetition(repeat.child());
        } else if (expression instanceof Separated separated) {
            if (shape(separated.separator(), new HashSet<>()).kind() != Kind.TEXT) throw unsupported("mapped separator");
            checkRepetition(separated.child()); checkRepetition(separated.separator());
        } else if (expression instanceof OptionalExpr optional) {
            checkRepetition(optional.child());
        } else if (expression instanceof Capture capture) {
            checkRepetition(capture.expression());
        } else if (expression instanceof Delimited delimited) {
            checkRepetition(delimited.child());
        } else if (expression instanceof Sequence sequence) {
            sequence.elements().forEach(this::checkRepetition);
        } else if (expression instanceof Choice choice) {
            choice.alternatives().forEach(this::checkRepetition);
        } else {

        }
    }

    private void checkLeftRecursion(int rule, Set<Integer> visiting, Set<Integer> done) {
        if (done.contains(rule)) return;
        if (!visiting.add(rule)) throw unsupported("E-LEFT-RECURSION: left recursion at " + grammar.rules().get(rule).name());
        if (visiting.size() > MAX_ANALYSIS_DEPTH) throw unsupported("rule analysis depth exceeds 256");
        for (int child : leadingRules(bodies.get(rule))) checkLeftRecursion(child, visiting, done);
        visiting.remove(rule);
        done.add(rule);
    }

    /** Ascending rule order keeps the reported left-recursive rule the same as the native generator. */
    private Set<Integer> leadingRules(Expression expression) {
        if (expression instanceof GeneralBody general) return leadingRules(general.child());
        if (expression instanceof CatchLabels caught) return leadingRules(caught.asChoice());
        if (expression instanceof CaptureBoundary b) { return leadingRules(b.child()); }
        if (expression instanceof ErrorExpected ignored) return Set.of();
        if (expression instanceof Reference reference) {
            return Set.of(reference.rule());
        }
        if (expression instanceof Capture capture) {
            return leadingRules(capture.expression());
        }
        if (expression instanceof Delimited delimited) {
            return leadingRules(delimited.child());
        }
        if (expression instanceof OptionalExpr optional) {
            return leadingRules(optional.child());
        }
        if (expression instanceof Repeat repeat) {
            return repeat.max() != null && repeat.max() == 0 ? Set.of() : leadingRules(repeat.child());
        }
        if (expression instanceof Separated separated) {
            Set<Integer> result = new TreeSet<>(leadingRules(separated.child()));
            if (nullable(separated.child())) result.addAll(leadingRules(separated.separator()));
            return result;
        }
        if (expression instanceof Sequence sequence) {
            Set<Integer> result = new TreeSet<>();
            for (Expression child : sequence.elements()) {
                result.addAll(leadingRules(child));
                if (!nullable(child)) break;
            }
            return result;
        }
        if (expression instanceof Choice choice) {
            if (choice.alternatives().isEmpty()) throw unsupported("empty choice");
            Set<Integer> result = new TreeSet<>();
            choice.alternatives().forEach(e -> result.addAll(leadingRules(e)));
            return result;
        }
        if (expression instanceof PredictiveChoice choice) {
            if (choice.alternatives().isEmpty()) throw unsupported("empty choice");
            Set<Integer> result = new TreeSet<>();
            choice.alternatives().forEach(e -> result.addAll(leadingRules(e)));
            return result;
        }
        return Set.of();
    }

    /** Skip and syntax-only capture checks can parse successfully without yielding an AST. */
    private boolean skippedProjection(Expression expression, Set<Integer> visited) {
        enterAnalysis();
        try {
            if (expression instanceof Reference reference) {
                int rule = reference.rule();
                if (skips.get(rule)) return true;
                if (mappings.get(rule) == null && comparisons.get(rule) != null) return true;
                if (mappings.get(rule) != null || !visited.add(rule)) return false;
                return skippedProjection(bodies.get(rule), visited);
            }
            if (expression instanceof GeneralBody general) return skippedProjection(general.child(), visited);
            if (expression instanceof CatchLabels caught) return skippedProjection(caught.asChoice(), visited);
            if (expression instanceof Capture capture) return skippedProjection(capture.expression(), visited);
            if (expression instanceof Delimited delimited) return skippedProjection(delimited.child(), visited);
            if (expression instanceof OptionalExpr optional) return skippedProjection(optional.child(), visited);
            if (expression instanceof Repeat repeat) return skippedProjection(repeat.child(), visited);
            if (expression instanceof Separated separated) return skippedProjection(separated.child(), visited)
                || skippedProjection(separated.separator(), visited);
            if (expression instanceof Sequence sequence) return sequence.elements().stream()
                .anyMatch(child -> skippedProjection(child, visited));
            if (expression instanceof Choice choice) return choice.alternatives().stream()
                .anyMatch(child -> skippedProjection(child, visited));
            return false;
        } finally {
            leaveAnalysis();
        }
    }

    private Shape shape(int rule, Set<Integer> visiting) {
        return shape(rule, visiting, false);
    }
    private Shape shape(Expression expression, Set<Integer> visiting) {
        return shape(expression, visiting, false);
    }

    private Shape shape(int rule, Set<Integer> visiting, boolean enumNodes) {
        enterAnalysis();
        try {
            Shape terminal = terminalShape(rule, enumNodes);
            if (terminal != null) return terminal;
            if (!visiting.add(rule)) {
                int index = enumNodes ? 1 : 0;
                if (recursiveShapes[index] == null) {
                    // Solved once for every rule, not as a nested part of the caller's
                    // analysis: start from a fresh structural depth, as lowering.rs does (#740).
                    int outer = analysisDepth;
                    analysisDepth = 0;
                    try {
                        recursiveShapes[index] = recursiveShapes(enumNodes);
                    } finally {
                        analysisDepth = outer;
                    }
                }
                return recursiveShapes[index][rule];
            }
            if (visiting.size() > MAX_ANALYSIS_DEPTH) throw unsupported("rule shape depth exceeds 256");
            Shape result = shape(bodies.get(rule), visiting, enumNodes);
            visiting.remove(rule);
            return result;
        } finally {
            leaveAnalysis();
        }
    }

    private Shape shape(Expression expression, Set<Integer> visiting, boolean enumNodes) {
        if (expression instanceof CaptureBoundary b) { return b.kind()==BoundaryKind.SEPARATOR ? new Shape(Kind.TEXT,Cardinality.ONE) : shape(b.child(),visiting,enumNodes); }
        enterAnalysis();
        try {
            if (expression instanceof ErrorExpected ignored) {
                return new Shape(Kind.TEXT, Cardinality.ONE);
            }
            if (expression instanceof Reference reference) {
                return shape(reference.rule(), visiting, enumNodes);
            }
            if (expression instanceof GeneralBody general) return shape(general.child(), visiting, enumNodes);
            if (expression instanceof CatchLabels caught) return shape(caught.asChoice(), visiting, enumNodes);
            if (expression instanceof Capture capture) {
                return shape(capture.expression(), visiting, enumNodes);
            }
            if (expression instanceof Delimited delimited) {
                return shape(delimited.child(), visiting, enumNodes);
            }
            if (expression instanceof OptionalExpr optional) {
                return wrapNode(shape(optional.child(), visiting, enumNodes), Cardinality.OPTIONAL);
            }
            if (expression instanceof Repeat repeat) {
                return wrapNode(shape(repeat.child(), visiting, enumNodes), Cardinality.MANY);
            }
            if (expression instanceof Separated separated) {
                if (shape(separated.separator(), visiting, enumNodes).kind() != Kind.TEXT) throw unsupported("mapped separator");
                return wrapNode(shape(separated.child(), visiting, enumNodes), Cardinality.MANY);
            }
            if (expression instanceof Sequence sequence) {
                var nodes = sequence.elements().stream().map(e -> shape(e, visiting, enumNodes)).filter(s -> s.kind() != Kind.TEXT).toList();
                Shape result = nodes.isEmpty() ? new Shape(Kind.TEXT, Cardinality.ONE) : nodes.get(0);
                for (int i = 1; i < nodes.size(); i++) result = merge(result, nodes.get(i), true);
                return result;
            }
            if (expression instanceof Choice choice) {
                var shapes = choice.alternatives().stream().map(e -> shape(e, visiting, enumNodes)).toList();
                Shape result = shapes.get(0);
                for (Shape alternative : shapes) result = merge(result, alternative, false);
                return result;
            }
            if (expression instanceof PredictiveChoice choice) {
                var shapes = choice.alternatives().stream().map(e -> shape(e, visiting, enumNodes)).toList();
                Shape result = shapes.get(0);
                for (Shape alternative : shapes) result = merge(result, alternative, false);
                return result;
            }
            return new Shape(Kind.TEXT, Cardinality.ONE);
        } finally {
            leaveAnalysis();
        }
    }

    private Shape terminalShape(int rule, boolean enumNodes) {
        if (skips.get(rule)) return TEXT_SHAPE;
        if (EnumSchema.isEnum(grammar.rules().get(rule))) return enumNodes ? new Shape(Kind.NODE, Cardinality.ONE) : new Shape(Kind.ENUM,Cardinality.ONE,grammar.rules().get(rule).name());
        if (mappings.get(rule) != null) return new Shape(Kind.NODE, Cardinality.ONE);
        return null;
    }

    // Solve recursive rule references as a finite graph over the lowered IR, as lowering.rs
    // recursive_shapes / fixed_shape do (#740). Each expression enters the shared structural
    // analysis depth, so the nesting limit and its diagnostic are the same on both hosts.
    // Unknown (null) is an as-yet unknown finite derivation, not a text alternative.
    private Shape[] recursiveShapes(boolean enumNodes) {
        List<Shape> current = new ArrayList<>();
        for (int rule = 0; rule < bodies.size(); rule++) current.add(terminalShape(rule, enumNodes));
        int[] work = {0};
        for (int iteration = 0; iteration < 4 * bodies.size() + 4; iteration++) {
            List<Shape> next = new ArrayList<>(current);
            for (int rule = 0; rule < bodies.size(); rule++) {
                if (terminalShape(rule, enumNodes) != null) continue;
                next.set(rule, fixedShape(bodies.get(rule), current, work));
            }
            if (next.equals(current)) {
                Shape[] result = new Shape[next.size()];
                for (int rule = 0; rule < result.length; rule++) {
                    Shape shape = next.get(rule);
                    result[rule] = shape == null || FIXED_EMPTY.equals(shape) ? TEXT_SHAPE : shape;
                }
                return result;
            }
            current = next;
        }
        throw new IllegalArgumentException("E-RECURSIVE-SHAPE: transparent shape analysis did not converge");
    }

    private Shape fixedShape(Expression expression, List<Shape> state, int[] work) {
        if (++work[0] > 1_000_000) throw new IllegalArgumentException("E-RECURSIVE-SHAPE: analysis work exceeds 1000000");
        enterAnalysis();
        try {
            if (expression instanceof CatchLabels caught) return fixedShape(caught.asChoice(), state, work);
            if (expression instanceof CaptureBoundary boundary) {
                return boundary.kind() == BoundaryKind.SEPARATOR ? TEXT_SHAPE : fixedShape(boundary.child(), state, work);
            }
            if (expression instanceof Reference reference) return state.get(reference.rule());
            if (expression instanceof GeneralBody general) return fixedShape(general.child(), state, work);
            if (expression instanceof Capture capture) return fixedShape(capture.expression(), state, work);
            if (expression instanceof Delimited delimited) return fixedShape(delimited.child(), state, work);
            if (expression instanceof CaptureEquality equality) return fixedShape(equality.child(), state, work);
            if (expression instanceof OptionalExpr optional) {
                return fixedWrap(fixedShape(optional.child(), state, work), Cardinality.OPTIONAL, true);
            }
            if (expression instanceof Repeat repeat) {
                return fixedWrap(fixedShape(repeat.child(), state, work), Cardinality.MANY, repeat.min() == 0);
            }
            if (expression instanceof Separated separated) {
                Shape separator = fixedShape(separated.separator(), state, work);
                if (separator != null && !FIXED_EMPTY.equals(separator) && separator.kind() != Kind.TEXT) throw unsupported("mapped separator");
                return fixedWrap(fixedShape(separated.child(), state, work), Cardinality.MANY, false);
            }
            if (expression instanceof Sequence sequence) {
                Shape result = FIXED_EMPTY;
                boolean text = false;
                for (var element : sequence.elements()) {
                    Shape shape = fixedShape(element, state, work);
                    if (shape != null && shape.kind() == Kind.TEXT) {
                        text = true;
                        continue;
                    }
                    result = fixedJoin(result, shape, true);
                }
                return text && FIXED_EMPTY.equals(result) ? TEXT_SHAPE : result;
            }
            List<Expression> alternatives = expression instanceof Choice choice ? choice.alternatives()
                : expression instanceof PredictiveChoice choice ? choice.alternatives() : null;
            if (alternatives != null) {
                Shape result = null;
                for (var alternative : alternatives) result = fixedJoin(result, fixedShape(alternative, state, work), false);
                return result;
            }
            return TEXT_SHAPE;
        } finally {
            leaveAnalysis();
        }
    }

    private Shape fixedWrap(Shape shape, Cardinality cardinality, boolean nullable) {
        if (shape == null) return nullable ? FIXED_EMPTY : null;
        return FIXED_EMPTY.equals(shape) ? shape : wrapNode(shape, cardinality);
    }

    private Shape fixedJoin(Shape left, Shape right, boolean sequence) {
        if (!sequence && left == null) return right;
        if (!sequence && right == null) return left;
        if (left == null || right == null) return null;
        if (FIXED_EMPTY.equals(left)) return sequence ? right : fixedWrap(right, Cardinality.OPTIONAL, true);
        if (FIXED_EMPTY.equals(right)) return sequence ? left : fixedWrap(left, Cardinality.OPTIONAL, true);
        return merge(left, right, sequence);
    }

    private Shape wrapNode(Shape shape, Cardinality cardinality) {
        return shape.kind() == Kind.TEXT ? shape : wrap(shape, cardinality);
    }

    private Shape wrap(Shape shape, Cardinality cardinality) {
        return new Shape(shape.kind(), shape.cardinality() == Cardinality.MANY || cardinality == Cardinality.MANY
            ? Cardinality.MANY : cardinality == Cardinality.OPTIONAL ? Cardinality.OPTIONAL : shape.cardinality(),shape.enumName());
    }

    private Shape merge(Shape left, Shape right, boolean sequence) {
        boolean sameEnum=java.util.Objects.equals(left.enumName(),right.enumName());
        Kind kind=left.kind()==right.kind() && sameEnum ? left.kind() : Kind.VALUE;
        return new Shape(kind, sequence || left.cardinality() == Cardinality.MANY || right.cardinality() == Cardinality.MANY
            ? Cardinality.MANY : left.cardinality() == Cardinality.OPTIONAL || right.cardinality() == Cardinality.OPTIONAL
            ? Cardinality.OPTIONAL : Cardinality.ONE, kind==Kind.ENUM ? left.enumName() : null);
    }

    private Kind joinKind(Kind left, Kind right) {
        return left == right ? left : Kind.VALUE;
    }

    private Map<String, Shape> wrappedCaptures(Expression child, Cardinality cardinality) {
        Map<String, Shape> result = new LinkedHashMap<>();
        captures(child).forEach((name, shape) -> result.put(name, wrap(shape, cardinality)));
        return result;
    }

    private Map<String, Shape> captures(Expression expression) {
        if (expression instanceof CaptureBoundary b) { return captures(b.child()); }
        enterAnalysis();
        try {
            if (expression instanceof GeneralBody general) return captures(general.child());
            if (expression instanceof CatchLabels caught) return captures(caught.asChoice());
            if (expression instanceof Capture capture) {
                Map<String, Shape> result = new LinkedHashMap<>(captures(capture.expression()));
                result.merge(capture.name(), shape(capture.expression(), new HashSet<>()), (a, b) -> merge(a, b, true));
                return result;
            }
            if (expression instanceof OptionalExpr optional) {
                return wrappedCaptures(optional.child(), Cardinality.OPTIONAL);
            }
            if (expression instanceof Delimited delimited) {
                return captures(delimited.child());
            }
            if (expression instanceof Repeat repeat) {
                return wrappedCaptures(repeat.child(), Cardinality.MANY);
            }
            if (expression instanceof Separated separated) {
                if (!captures(separated.separator()).isEmpty()) throw unsupported("captures in separator");
                return wrappedCaptures(separated.child(), Cardinality.MANY);
            }
            if (expression instanceof Sequence sequence) {
                Map<String, Shape> result = new LinkedHashMap<>();
                for (var element : sequence.elements()) for (var field : captures(element).entrySet()) {
                    result.merge(field.getKey(), field.getValue(), (a, b) -> merge(a, b, true));
                }
                return result;
            }
            if (expression instanceof Choice choice) {
                var alternatives = choice.alternatives().stream().map(this::captures).toList();
                Map<String, Shape> result = new LinkedHashMap<>();
                alternatives.forEach(fields -> fields.forEach((name, shape) -> result.merge(name, shape, (a, b) -> merge(a, b, false))));
                result.replaceAll((name, shape) -> alternatives.stream().anyMatch(fields -> !fields.containsKey(name))
                    ? wrap(shape, Cardinality.OPTIONAL) : shape);
                return result;
            }
            if (expression instanceof PredictiveChoice choice) {
                var alternatives = choice.alternatives().stream().map(this::captures).toList();
                Map<String, Shape> result = new LinkedHashMap<>();
                alternatives.forEach(fields -> fields.forEach((name, shape) -> result.merge(name, shape, (a, b) -> merge(a, b, false))));
                result.replaceAll((name, shape) -> alternatives.stream().anyMatch(fields -> !fields.containsKey(name))
                    ? wrap(shape, Cardinality.OPTIONAL) : shape);
                return result;
            }
            return Map.of();
        } finally {
            leaveAnalysis();
        }
    }

    private static void identifier(String value) {
        if (!value.matches("[A-Za-z][A-Za-z0-9_]*") || Set.of("Self", "self", "super", "crate").contains(value)) {
            throw unsupported("identifier " + value);
        }
    }

    static String methodName(String name) {
        return "eval_" + name.replaceAll("([a-z0-9])([A-Z])", "$1_$2").toLowerCase(java.util.Locale.ROOT);
    }

    private static IllegalArgumentException unsupported(String detail) {
        return new IllegalArgumentException("Rust subset: " + detail);
    }
}
