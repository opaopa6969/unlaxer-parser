package org.unlaxer.dsl.bootstrap;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;
import org.unlaxer.dsl.runtime.LexicalExpression;
import org.unlaxer.dsl.runtime.LexicalExpression.Op;

/**
 * File-based grammar modules. Imported token programs are closed over their defining module;
 * no host classes, settings, or caller capture bindings are inherited. A module that declares
 * {@link #RULE_MODULES} also exports its rules; see docs/ubnf-rule-modules.md.
 * The old parseWithImports API remains separate.
 */
public final class UBNFModuleLoader {
    @FunctionalInterface public interface SourceReader {
        String read(Path path) throws IOException;
        /** Trusted injection stays compatible; disk implementations override with a bounded reader. */
        default String readPackage(Path path) throws IOException { return read(path); }
    }
    private final SourceReader reader;
    private final UBNFPackageResolver packages;
    private final Path root;
    private final Map<Path, Module> modules = new LinkedHashMap<>();
    private final Set<Path> stack = new java.util.LinkedHashSet<>();
    private final UBNFSourceSnapshot.Builder origins;

    /** Feature with which a module exports its rules in addition to its declarative tokens (#1065). */
    public static final String RULE_MODULES = "ruleModulesV1";

    /** Names visible as {@code alias.Name}; undefined names of a rule module may be rules. */
    private record Scope(Map<String, Target> names, Set<String> ruleAliases) {
        Target require(String name) {
            var target = names.get(name);
            if (target != null) return target;
            boolean rules = ruleAliases.contains(name.substring(0, name.indexOf('.')));
            throw error((rules ? "undefined imported rule or token: " : "undefined imported token: ") + name);
        }
    }

    private record Module(String id, GrammarDecl grammar, UBNFSourceSnapshot snapshot,
            Map<String, LexicalExpression> exports, Scope scope) {
        Target local(String name) {
            for (var rule : grammar.rules()) if (rule.name().equals(name)) return new Target(this, name, rule);
            return exports.containsKey(name) ? new Target(this, name, null) : null;
        }
        TokenDecl token(String name) {
            return grammar.tokens().stream().filter(token -> token.name().equals(name)).findFirst().orElseThrow();
        }
        // Modules are identified by their path; equal grammars of different files stay distinct.
        @Override public boolean equals(Object other) { return this == other; }
        @Override public int hashCode() { return System.identityHashCode(this); }
    }

    /** An exported token, or rule when {@code rule} is present. */
    private record Target(Module module, String name, RuleDecl rule) {}

    private UBNFModuleLoader(Path root, UBNFPackageResolver packages, UBNFSourceSnapshot.Builder origins) {
        this.root = root;
        this.packages = packages;
        this.reader = packages::read;
        this.origins = origins;
    }

    private <T> T origin(T node, Object from) {
        return origins == null ? node : origins.copy(node, from);
    }

    public static UBNFFile load(Path path) throws IOException {
        path = path.toAbsolutePath().normalize();
        return resolve(UBNFMapper.parse(Files.readString(path)), path, UBNFPackageResolver.diskReader());
    }

    public static UBNFFile resolve(UBNFFile file, Path path, SourceReader reader) throws IOException {
        return resolve(file, path, new UBNFPackageResolver(path, reader));
    }

    /** CLI diagnostics retain the root source location even when linking replaces declarations. */
    public static UBNFFile resolve(UBNFSourceSnapshot snapshot, Path path, SourceReader reader) throws IOException {
        return resolve(snapshot.ast(), path, new UBNFPackageResolver(path, reader), snapshot);
    }

    /**
     * Link and retain node identities. Root nodes keep their root spans; the source and span of
     * imported nodes are in {@link UBNFSourceSnapshot#linkedOriginOf}, never in {@code spanOf}.
     */
    public static UBNFSourceSnapshot resolveWithSource(UBNFSourceSnapshot snapshot, Path path,
            SourceReader reader) throws IOException {
        return resolveWithSource(snapshot, path, new UBNFPackageResolver(path, reader), true);
    }

    /** For editors: like {@link #resolveWithSource}, but failures are not prefixed with a root grammar location. */
    public static UBNFSourceSnapshot linkWithSource(UBNFSourceSnapshot snapshot, Path path,
            SourceReader reader) throws IOException {
        return resolveWithSource(snapshot, path, new UBNFPackageResolver(path, reader), false);
    }

    private static UBNFSourceSnapshot resolveWithSource(UBNFSourceSnapshot snapshot, Path path,
            UBNFPackageResolver packages, boolean locateFailures) throws IOException {
        var origins = new UBNFSourceSnapshot.Builder(snapshot);
        origins.link(String.valueOf(path.toAbsolutePath().normalize().getFileName()), snapshot);
        var file = resolve(snapshot.ast(), path, packages, locateFailures ? snapshot : null, origins);
        origins.copy(file, snapshot.ast());
        return new UBNFSourceSnapshot(file, origins);
    }

    /** Explicit root selection; a module exports tokens, or also rules with {@link #RULE_MODULES}. */
    public static UBNFFile resolve(UBNFFile file, Path path, UBNFPackageResolver packages) throws IOException {
        return resolve(file, path, packages, null);
    }

    private static UBNFFile resolve(UBNFFile file, Path path, UBNFPackageResolver packages,
            UBNFSourceSnapshot snapshot) throws IOException {
        return resolve(file, path, packages, snapshot, null);
    }

    private static UBNFFile resolve(UBNFFile file, Path path, UBNFPackageResolver packages,
            UBNFSourceSnapshot snapshot, UBNFSourceSnapshot.Builder origins) throws IOException {
        path = path.toAbsolutePath().normalize();
        var loader = new UBNFModuleLoader(path.getParent(), packages, origins);
        loader.stack.add(path);
        var grammars = new ArrayList<GrammarDecl>();
        for (var grammar : file.grammars()) {
            String location = snapshot == null ? "" : snapshot.spanOf(grammar)
                .map(span -> " [" + span.start() + "," + span.end() + ")").orElse("");
            try {
                grammars.add(loader.link(grammar, path));
            } catch (IllegalArgumentException error) {
                if (file.grammars().size() == 1 || snapshot == null) throw error;
                throw new IllegalArgumentException("grammar " + grammar.name() + location + ": " + error.getMessage(), error);
            } catch (IOException error) {
                if (file.grammars().size() == 1 || snapshot == null) throw error;
                throw new IOException("grammar " + grammar.name() + location + ": " + error.getMessage(), error);
            }
        }
        return new UBNFFile(grammars);
    }

    private static IllegalArgumentException error(String message) {
        return new IllegalArgumentException("E-MODULE: " + message);
    }

    private static IllegalArgumentException located(String message, String subject, String id,
            UBNFSourceSnapshot snapshot, Object node) {
        return error(message + ": " + subject + " (" + id + snapshot.spanOf(node)
            .map(span -> " [" + span.start() + "," + span.end() + ")").orElse("") + ")");
    }

    private Module module(Path path) throws IOException {
        path = path.toAbsolutePath().normalize();
        if (stack.contains(path)) throw error("cyclic import: " + path);
        if (modules.containsKey(path)) return modules.get(path);
        if (stack.size() >= 64) throw error("import depth exceeds 64");
        stack.add(path);
        try {
            var module = readModule(path);
            modules.put(path, module);
            return module;
        } finally { stack.remove(path); }
    }

    private Module readModule(Path path) throws IOException {
        // Another drive or share has no module ID; on Windows, reading it first would already
        // contact its host (#1116).
        if (!java.util.Objects.equals(root.getRoot(), path.getRoot())) root.relativize(path);
        var snapshot = UBNFMapper.parseWithSource(reader.read(path));
        var file = snapshot.ast();
        if (file.grammars().size() != 1) throw error("import requires exactly one grammar: " + path);
        var grammar = file.grammars().get(0);
        boolean rules = exportsRules(grammar);
        if (!rules && (!grammar.rules().isEmpty()
                || grammar.tokens().stream().anyMatch(t -> !(t instanceof TokenDecl.Declarative))))
            throw error("only declarative token modules can be imported: " + path);
        if (!UBNFFeatures.validate(grammar).isEmpty()) throw error("invalid module features: " + path);
        String id = sourceId(path);
        if (rules) moduleBoundary(grammar, id, snapshot);
        if (origins != null) origins.link(id, snapshot);
        // Tokens link and compile exactly as in a token module.
        var tokens = new GrammarDecl(grammar.name(), grammar.imports(), grammar.settings(), grammar.tokens(), List.of());
        var scope = imports(grammar, path);
        var exports = LexicalCompiler.compile(
            grammar.imports().isEmpty() ? tokens : new Linker(tokens, scope).link());
        var module = new Module(id, grammar, snapshot, exports, scope);
        checkReferences(module);
        return module;
    }

    private String sourceId(Path path) throws IOException {
        var identity = packages.identity(path);
        if (identity != null) return "pkg:" + identity.get("id").getAsString() + "@"
            + identity.get("version").getAsString() + "/" + identity.get("file").getAsString();
        return root.relativize(path).toString().replace('\\', '/');
    }

    private Scope imports(GrammarDecl grammar, Path path) throws IOException {
        var names = new LinkedHashMap<String, Target>();
        var ruleAliases = new HashSet<String>();
        var aliases = new HashSet<String>();
        for (var declaration : grammar.imports()) {
            if (!aliases.add(declaration.alias())) throw error("duplicate import alias: " + declaration.alias());
            if (declaration.path().contains("://")) throw error("network imports are unsupported: " + declaration.path());
            var module = module(packages.importPath(path, declaration.path()));
            if (exportsRules(module.grammar())) ruleAliases.add(declaration.alias());
            for (var name : module.exports().keySet())
                names.put(declaration.alias() + "." + name, module.local(name));
            for (var rule : module.grammar().rules())
                names.put(declaration.alias() + "." + rule.name(), module.local(rule.name()));
        }
        return new Scope(names, ruleAliases);
    }

    /** Whether {@code grammar} declares {@link #RULE_MODULES}. */
    public static boolean exportsRules(GrammarDecl grammar) {
        return grammar.settings().stream().anyMatch(setting -> setting.key().equals("feature")
            && setting.value() instanceof StringSettingValue value && value.value().equals(RULE_MODULES));
    }

    /** Evaluator and host-code declarations stay in the grammar that owns their host. */
    private static void moduleBoundary(GrammarDecl grammar, String id, UBNFSourceSnapshot snapshot) {
        for (var setting : grammar.settings()) {
            if (!(setting.value() instanceof StringSettingValue)
                    || !Set.of("ubnf", "feature", "whitespace", "package").contains(setting.key()))
                throw located("setting cannot be imported", "@" + setting.key(), id, snapshot, setting);
        }
        var names = new HashSet<String>();
        for (var token : grammar.tokens()) {
            if (!(token instanceof TokenDecl.Declarative))
                throw located("host token cannot be imported", token.name(), id, snapshot, token);
            if (!names.add(token.name()))
                throw located("duplicate name in rule module", token.name(), id, snapshot, token);
        }
        for (var rule : grammar.rules()) {
            if (!names.add(rule.name()))
                throw located("duplicate name in rule module", rule.name(), id, snapshot, rule);
            for (var annotation : rule.annotations()) {
                String message, name;
                if (annotation instanceof EvalAnnotation) { message = "evaluator"; name = "eval"; }
                else if (annotation instanceof PredicateAnnotation) { message = "host code"; name = "predicate"; }
                else if (annotation instanceof LexicalContextAnnotation) { message = "token stream"; name = "lexicalContext"; }
                else continue;
                throw located(message + " cannot be imported", "@" + name + " on " + rule.name(), id, snapshot, annotation);
            }
        }
    }

    /**
     * Every reference of a rule module must resolve in that module, so that an unused rule
     * cannot break later and a name can never be captured by the importing grammar.
     */
    private static void checkReferences(Module module) {
        if (module.grammar().rules().isEmpty()) return;
        var global = trivia(module.grammar());
        if (global != null) checkStyle(module, ((StringSettingValue) global.value()).value(), global);
        for (var rule : module.grammar().rules()) {
            for (var annotation : rule.annotations()) if (annotation instanceof WhitespaceAnnotation value
                    && value.style().isPresent()) checkStyle(module, value.style().get(), annotation);
            checkBody(module, rule.body());
        }
    }

    private static void checkStyle(Module module, String style, Object node) {
        if (!builtinTrivia(style)) checkName(module, style.trim(), node);
    }

    private static void checkName(Module module, String name, Object node) {
        boolean known = name.contains(".") ? module.scope().names().containsKey(name) : module.local(name) != null;
        if (!known) throw located("undefined reference in rule module", name, module.id(), module.snapshot(), node);
    }

    private static void checkBody(Module module, RuleBody body) {
        if (body instanceof ChoiceBody choice) choice.alternatives().forEach(item -> checkBody(module, item));
        else ((SequenceBody) body).elements().forEach(item -> checkAtom(module, item.element()));
    }

    private static void checkAtom(Module module, AtomicElement value) {
        if (value instanceof RuleRefElement ref)
            checkName(module, ref.namespace().map(name -> name + ".").orElse("") + ref.name(), ref);
        else if (value instanceof UBNFAST.TransparentElement group) checkBody(module, group.body());
        else if (value instanceof OptionalElement optional) checkBody(module, optional.body());
        else if (value instanceof RepeatElement repeat) checkBody(module, repeat.body());
        else if (value instanceof OneOrMoreElement repeat) checkAtom(module, repeat.body());
        else if (value instanceof BoundedRepeatElement repeat) checkAtom(module, repeat.body());
        else if (value instanceof SeparatedElement separated) {
            checkAtom(module, separated.element());
            checkAtom(module, separated.separator());
        }
    }

    private static GlobalSetting trivia(GrammarDecl grammar) {
        return grammar.settings().stream().filter(setting -> setting.key().equals("whitespace")
            && setting.value() instanceof StringSettingValue).findFirst().orElse(null);
    }

    private static String style(GlobalSetting setting) {
        return setting == null ? "none" : ((StringSettingValue) setting.value()).value();
    }

    private static boolean builtinTrivia(String style) {
        return style.trim().equalsIgnoreCase("javaStyle") || style.trim().equalsIgnoreCase("none");
    }

    private static List<String> mappingClasses(RuleDecl rule) {
        return rule.annotations().stream().filter(MappingAnnotation.class::isInstance)
            .map(annotation -> ((MappingAnnotation) annotation).className()).toList();
    }

    private GrammarDecl link(GrammarDecl grammar, Path path) throws IOException {
        if (grammar.imports().isEmpty()) return grammar;
        return new Linker(grammar, imports(grammar, path)).link();
    }

    /**
     * Merges the imports of one grammar. {@code module} arguments name the module whose source is
     * being linked; null is the importing grammar itself.
     */
    private final class Linker {
        private record Pending(Module module, RuleDecl rule, Object reference) {}

        private final GrammarDecl grammar;
        private final Scope scope;
        private final List<TokenDecl> tokens = new ArrayList<>();
        private final Set<String> used = new HashSet<>();
        private final Map<String, String> synthetic = new LinkedHashMap<>();
        /** Owner of each mapping class; null is the importing grammar. */
        private final Map<String, Module> classes = new java.util.HashMap<>();
        private final Map<String, Module> owners = new java.util.HashMap<>();
        private final List<Pending> imported = new ArrayList<>();

        Linker(GrammarDecl grammar, Scope scope) {
            this.grammar = grammar;
            this.scope = scope;
            grammar.tokens().forEach(token -> used.add(token.name()));
            grammar.rules().forEach(rule -> {
                used.add(rule.name());
                mappingClasses(rule).forEach(name -> classes.put(name, null));
            });
        }

        GrammarDecl link() {
            for (var token : grammar.tokens()) {
                tokens.add(token instanceof TokenDecl.Declarative lexical
                    ? origin(new TokenDecl.Declarative(token.name(), externalRefs(lexical.expression())), token) : token);
            }
            var settings = new ArrayList<GlobalSetting>();
            for (var setting : grammar.settings()) {
                settings.add(setting.key().equals("whitespace") && setting.value() instanceof StringSettingValue value
                    ? origin(new GlobalSetting(setting.key(), origin(new StringSettingValue(
                        policy(null, value.value())), value)), setting) : setting);
            }
            var rules = new ArrayList<RuleDecl>();
            for (var rule : grammar.rules())
                rules.add(origin(new RuleDecl(annotations(null, rule), rule.name(), body(null, rule.body(), null)), rule));
            String rootStyle = style(settings.stream().filter(setting -> setting.key().equals("whitespace")
                && setting.value() instanceof StringSettingValue).findFirst().orElse(null));
            for (int i = 0; i < imported.size(); i++) {
                var pending = imported.get(i);
                var rule = pending.rule();
                var annotations = annotations(pending.module(), rule);
                annotations.removeIf(RootAnnotation.class::isInstance);
                inheritTrivia(pending.module(), rule, annotations, rootStyle);
                rules.add(origin(new RuleDecl(annotations, rule.name(),
                    body(pending.module(), rule.body(), pending.reference())), rule));
                if (origins != null) origins.imported(grammar.name(), rule, pending.reference());
            }
            return origin(new GrammarDecl(grammar.name(), List.of(), settings, tokens, rules), grammar);
        }

        private Target qualified(Module module, String name) {
            return (module == null ? scope : module.scope()).require(name);
        }

        private LexicalExpression externalRefs(LexicalExpression expression) {
            if (expression.op() == Op.REF && expression.text().contains(".")) {
                var target = qualified(null, expression.text());
                if (target.rule() != null) throw error("imported rule is not a token: " + expression.text());
                return target.module().exports().get(target.name()); // already compiled inside its own module and wrapped in SCOPE
            }
            return new LexicalExpression(expression.op(), expression.text(), expression.min(), expression.max(),
                expression.children().stream().map(this::externalRefs).toList());
        }

        private List<Annotation> annotations(Module module, RuleDecl rule) {
            var annotations = new ArrayList<Annotation>();
            for (var annotation : rule.annotations()) {
                if (annotation instanceof LexicalContextAnnotation value) {
                    annotations.add(origin(new LexicalContextAnnotation(value.tokens().stream()
                        .map(name -> policy(module, name)).toList(), value.literals()), annotation));
                } else annotations.add(annotation instanceof WhitespaceAnnotation value && value.style().isPresent()
                    ? origin(new WhitespaceAnnotation(java.util.Optional.of(policy(module, value.style().get()))), annotation)
                    : annotation);
            }
            return annotations;
        }

        /** A whitespace style or lexical-context token. */
        private String policy(Module module, String style) {
            Target target;
            if (style.contains(".")) target = qualified(module, module == null ? style : style.trim());
            else if (module == null || builtinTrivia(style)) return style;
            else target = module.local(style.trim());
            if (target.rule() != null) throw error("imported rule is not a token: " + style);
            return token(module == null ? style : null, target);
        }

        /** An imported rule keeps the trivia of its own module instead of inheriting the importing grammar's. */
        private void inheritTrivia(Module module, RuleDecl rule, List<Annotation> annotations, String rootStyle) {
            if (annotations.stream().anyMatch(annotation -> annotation instanceof WhitespaceAnnotation
                || annotation instanceof InterleaveAnnotation)) return;
            var setting = trivia(module.grammar());
            String own = style(setting);
            if (builtinTrivia(own) && own.trim().equalsIgnoreCase(rootStyle.trim())) return;
            annotations.add(origin(new WhitespaceAnnotation(java.util.Optional.of(policy(module, own))),
                setting == null ? rule : setting));
        }

        private String token(String key, Target target) {
            if (key == null) key = System.identityHashCode(target.module()) + ":" + target.name();
            String name = synthetic.get(key);
            if (name != null) return name;
            int index = synthetic.size();
            do { name = "ImportedLexical" + index++; } while (used.contains(name));
            used.add(name);
            synthetic.put(key, name);
            tokens.add(origin(new TokenDecl.Declarative(name, target.module().exports().get(target.name())),
                target.module().token(target.name())));
            return name;
        }

        private void rule(Target target, Object reference) {
            var module = target.module();
            var rule = target.rule();
            if (owners.get(rule.name()) == module) return;
            if (!used.add(rule.name()))
                throw located("imported rule name is already used", rule.name(), module.id(), module.snapshot(), rule);
            for (var name : mappingClasses(rule)) {
                if (!classes.containsKey(name)) classes.put(name, module);
                else if (classes.get(name) != module) throw located("imported mapping class is already used",
                    name + " on " + rule.name(), module.id(), module.snapshot(), rule);
            }
            owners.put(rule.name(), module);
            imported.add(new Pending(module, rule, reference));
        }

        private RuleBody body(Module module, RuleBody value, Object reference) {
            if (value instanceof ChoiceBody choice) return origin(new ChoiceBody(choice.alternatives().stream()
                .map(item -> (SequenceBody) body(module, item, reference)).toList()), value);
            return origin(new SequenceBody(((SequenceBody) value).elements().stream().map(item ->
                origin(new AnnotatedElement(atom(module, item.element(), reference),
                    item.captureName(), item.typeofConstraint()), item)).toList()), value);
        }

        private AtomicElement atom(Module module, AtomicElement value, Object reference) {
            return origin(linkAtom(module, value, reference), value);
        }

        private AtomicElement linkAtom(Module module, AtomicElement value, Object reference) {
            if (value instanceof RuleRefElement ref) {
                if (ref.namespace().isEmpty() && module == null) return value;
                String qualified = ref.namespace().map(name -> name + ".").orElse("") + ref.name();
                var target = ref.namespace().isPresent() ? qualified(module, qualified) : module.local(ref.name());
                if (target.rule() == null) return new RuleRefElement(token(module == null ? qualified : null, target));
                rule(target, reference == null ? ref : reference);
                return new RuleRefElement(target.name());
            }
            if (value instanceof UBNFAST.OwnedCaptureElement capture)
                return new UBNFAST.OwnedCaptureElement(capture.name(), body(module, capture.body(), reference));
            if (value instanceof UBNFAST.CaptureScopeElement inner)
                return new UBNFAST.CaptureScopeElement(body(module, inner.body(), reference));
            if (value instanceof UBNFAST.CommitElement commit)
                return new UBNFAST.CommitElement(body(module, commit.body(), reference), commit.message());
            if (value instanceof UBNFAST.LabelElement label)
                return new UBNFAST.LabelElement(label.label(), body(module, label.body(), reference));
            if (value instanceof UBNFAST.CatchElement caught)
                return new UBNFAST.CatchElement(
                    origin(new GroupElement(body(module, caught.child().body(), reference)), caught.child()),
                    origin(new GroupElement(body(module, caught.alternative().body(), reference)), caught.alternative()),
                    caught.labels());
            if (value instanceof GroupElement group) return new GroupElement(body(module, group.body(), reference));
            if (value instanceof OptionalElement optional) return new OptionalElement(body(module, optional.body(), reference));
            if (value instanceof RepeatElement repeat) return new RepeatElement(body(module, repeat.body(), reference));
            if (value instanceof OneOrMoreElement repeat) return new OneOrMoreElement(atom(module, repeat.body(), reference));
            if (value instanceof BoundedRepeatElement repeat)
                return BoundedQuantifiers.copy(new BoundedRepeatElement(atom(module, repeat.body(), reference), repeat.min(), repeat.max()), repeat);
            if (value instanceof SeparatedElement separated)
                return new SeparatedElement(atom(module, separated.element(), reference), atom(module, separated.separator(), reference));
            return value;
        }
    }
}
