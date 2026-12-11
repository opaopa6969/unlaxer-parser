package org.unlaxer.dsl.runtime;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.Deque;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.BiFunction;
import java.util.function.Function;
import org.unlaxer.Token;
import org.unlaxer.parser.Parser;

/**
 * Immutable scope snapshot of one committed parse: what the parse-time {@link ScopeStore} knew,
 * kept with the regions it applied to. It reads only the committed CST, so a branch the parser
 * rolled back never contributes and the snapshot outlives the parse.
 *
 * <p>Every offset counts Unicode code points of the original source.
 */
public final class ScopeTree {
    public enum Mode { LEXICAL, DYNAMIC }

    /** Half-open range. */
    public record Span(int start, int end) {
        private boolean touches(int offset) { return start <= offset && offset <= end; }
    }

    /**
     * The grammar rule occurrence which produced an event. Its span is the span of the AST node
     * the rule maps to, so evaluators correlate typed nodes by rule name and span.
     */
    public record Owner(String rule, Span span) {}

    /** One {@code @scopeTree} occurrence. Scope 0 is the global scope, without a parent or an owner. */
    public record Scope(OptionalInt parent, Optional<Mode> mode, Optional<Owner> owner) {}

    /**
     * @param span the trimmed capture
     * @param visibleFrom first offset at which the completed declaration is in force
     */
    public record Binding(String name, Span span, int scope, Owner owner, int visibleFrom) {}

    /** @param binding index into {@link #bindings()}; empty is an unbound name */
    public record Reference(String name, Span span, int scope, OptionalInt binding, Owner owner) {}

    /** A typed AST, usually with its source map, and the scope snapshot of the same parse. */
    public record Scoped<T>(T ast, ScopeTree scopes) {}

    /**
     * Effects of one generated rule parser; generated code owns the table.
     *
     * @param mode null without {@code @scopeTree}
     * @param declares capture sites of the declared symbol
     * @param references capture sites of the referenced symbol
     */
    public record Rule(String name, Mode mode, Set<String> declares, Set<String> references) {
        public Rule {
            declares = Set.copyOf(declares);
            references = Set.copyOf(references);
        }
    }

    /** Unicode code-point order, the order every result sorted by name uses. */
    static final Comparator<String> NAME_ORDER = ScopeTree::compareCodePoints;

    private final List<Scope> scopes;
    /** Visible extent of each scope: the owner without surrounding U+0000..U+0020. */
    private final List<Span> extents;
    private final List<Binding> bindings;
    private final List<Reference> references;

    private ScopeTree(Builder builder) {
        scopes = List.copyOf(builder.scopes);
        extents = List.copyOf(builder.extents);
        bindings = List.copyOf(builder.bindings);
        references = List.copyOf(builder.references);
    }

    /**
     * Rebuilds the parse-time events of a committed token for generated parsers. {@code rules}
     * identifies generated rules with effects, or returns null; {@code sites} finds the capture
     * sites of one rule occurrence in completion order.
     */
    public static ScopeTree of(Token root, Function<Parser, Rule> rules,
            BiFunction<Token, Set<String>, List<Token>> sites) {
        var builder = new Builder(rules, sites);
        builder.build(root);
        return new ScopeTree(builder);
    }

    /** Scopes in entry order. */
    public List<Scope> scopes() { return scopes; }
    /** Bindings in parse-event order. */
    public List<Binding> bindings() { return bindings; }
    /** References in parse-event order. */
    public List<Reference> references() { return references; }

    /** References which no declaration in force at that point binds. */
    public List<Reference> unbound() {
        return references.stream().filter(reference -> reference.binding().isEmpty()).toList();
    }

    /** The innermost scope containing a source offset. */
    public int scopeAt(int offset) {
        // Scopes are numbered in entry order, so a nested scope follows the scopes around it.
        for (int id = scopes.size() - 1; id > 0; id--) if (contains(id, offset)) return id;
        return 0;
    }

    /**
     * Bindings in force at a source offset, ordered by name: a nested scope shadows the scopes
     * around it, and a later declaration replaces an earlier one of the same scope.
     */
    public List<Binding> visibleAt(int offset) {
        var found = new TreeMap<String, Binding>(NAME_ORDER);
        for (OptionalInt scope = OptionalInt.of(scopeAt(offset)); scope.isPresent();
                scope = scopes.get(scope.getAsInt()).parent()) {
            int id = scope.getAsInt();
            var own = new HashMap<String, Binding>();
            for (Binding binding : bindings) {
                if (binding.scope() == id && binding.visibleFrom() <= offset) own.put(binding.name(), binding);
            }
            own.forEach(found::putIfAbsent);
        }
        return List.copyOf(found.values());
    }

    /** The reference whose name covers a source offset, including the offset just after it. */
    public Optional<Reference> referenceAt(int offset) {
        return references.stream().filter(reference -> reference.span().touches(offset)).findFirst();
    }

    /** The binding a name at this offset denotes: a reference's target, or the declaration itself. */
    public Optional<Binding> bindingAt(int offset) {
        Optional<Reference> reference = referenceAt(offset);
        if (reference.isPresent()) {
            OptionalInt binding = reference.get().binding();
            return binding.isPresent() ? Optional.of(bindings.get(binding.getAsInt())) : Optional.empty();
        }
        return bindings.stream().filter(binding -> binding.span().touches(offset)).findFirst();
    }

    /** The scope opened by the rule occurrence a typed node came from. */
    public OptionalInt openedBy(String rule, int start, int end) {
        var owner = Optional.of(new Owner(rule, new Span(start, end)));
        for (int id = 0; id < scopes.size(); id++) {
            if (scopes.get(id).owner().equals(owner)) return OptionalInt.of(id);
        }
        return OptionalInt.empty();
    }

    /** Bindings declared by the rule occurrence a typed node came from. */
    public List<Binding> declaredBy(String rule, int start, int end) {
        var owner = new Owner(rule, new Span(start, end));
        return bindings.stream().filter(binding -> binding.owner().equals(owner)).toList();
    }

    /** References made by the rule occurrence a typed node came from. */
    public List<Reference> referencedBy(String rule, int start, int end) {
        var owner = new Owner(rule, new Span(start, end));
        return references.stream().filter(reference -> reference.owner().equals(owner)).toList();
    }

    private boolean contains(int scope, int offset) {
        Span extent = extents.get(scope);
        // A scope covering the whole text also owns the trivia around it.
        return extent.equals(extents.get(0)) || extent.start() <= offset && offset < extent.end();
    }

    private static int compareCodePoints(String left, String right) {
        int l = 0, r = 0;
        while (l < left.length() && r < right.length()) {
            int a = left.codePointAt(l), b = right.codePointAt(r);
            if (a != b) return Integer.compare(a, b);
            l += Character.charCount(a);
            r += Character.charCount(b);
        }
        return Integer.compare(left.length() - l, right.length() - r);
    }

    private static final class Builder {
        private final Function<Parser, Rule> rules;
        private final BiFunction<Token, Set<String>, List<Token>> sites;
        private final List<Scope> scopes = new ArrayList<>();
        private final List<Span> extents = new ArrayList<>();
        private final List<Binding> bindings = new ArrayList<>();
        private final List<Reference> references = new ArrayList<>();
        /** Open scopes, innermost first; the last entry is the global scope. */
        private final Deque<Open> open = new ArrayDeque<>();

        private record Open(int scope, Map<String, Integer> names) {}
        private record Step(Token token, boolean leaving) {}

        Builder(Function<Parser, Rule> rules, BiFunction<Token, Set<String>, List<Token>> sites) {
            this.rules = rules;
            this.sites = sites;
        }

        void build(Token root) {
            scopes.add(new Scope(OptionalInt.empty(), Optional.empty(), Optional.empty()));
            extents.add(trimmed(root));
            open.push(new Open(0, new HashMap<>()));
            var pending = new ArrayDeque<Step>();
            pending.push(new Step(root, false));
            while (!pending.isEmpty()) {
                Step step = pending.pop();
                Rule rule = rules.apply(step.token().parser);
                if (step.leaving()) {
                    leave(step.token(), rule);
                    continue;
                }
                if (rule != null) {
                    if (rule.mode() != null) enter(step.token(), rule);
                    pending.push(new Step(step.token(), true));
                }
                List<Token> children = step.token().getOriginalChildren();
                for (int i = children.size() - 1; i >= 0; i--) pending.push(new Step(children.get(i), false));
            }
        }

        private void enter(Token token, Rule rule) {
            scopes.add(new Scope(OptionalInt.of(open.element().scope()), Optional.of(rule.mode()),
                Optional.of(new Owner(rule.name(), span(token)))));
            extents.add(trimmed(token));
            open.push(new Open(scopes.size() - 1, new HashMap<>()));
        }

        private void leave(Token token, Rule rule) {
            if (rule.mode() != null) open.pop();
            var owner = new Owner(rule.name(), span(token));
            Open current = open.element();
            if (!rule.declares().isEmpty()) for (Token site : sites.apply(token, rule.declares())) {
                String name = name(site);
                if (name.isEmpty()) continue;
                current.names().put(name, bindings.size());
                bindings.add(new Binding(name, trimmed(site), current.scope(), owner, trimmed(token).end()));
            }
            if (!rule.references().isEmpty()) for (Token site : sites.apply(token, rule.references())) {
                String name = name(site);
                if (name.isEmpty()) continue;
                references.add(new Reference(name, trimmed(site), current.scope(), resolve(name), owner));
            }
        }

        private OptionalInt resolve(String name) {
            for (Open scope : open) {
                Integer binding = scope.names().get(name);
                if (binding != null) return OptionalInt.of(binding);
            }
            return OptionalInt.empty();
        }

        private static Span span(Token token) {
            int start = token.source.offsetFromRoot().value();
            return new Span(start, start + token.source.codePointLength().value());
        }

        private static String name(Token token) {
            return token.source.sourceAsString().trim();
        }

        /** {@link String#trim()}: surrounding U+0000..U+0020. A blank span trims to its end. */
        private static Span trimmed(Token token) {
            Span span = span(token);
            String text = token.source.sourceAsString();
            int from = 0, to = text.length();
            while (from < to && text.charAt(from) <= ' ') from++;
            while (to > from && text.charAt(to - 1) <= ' ') to--;
            // Trimmed characters are single code points.
            return new Span(span.start() + from, span.end() - (text.length() - to));
        }
    }
}
