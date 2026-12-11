package org.unlaxer.mapper;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;
import org.unlaxer.Token;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.combinator.CaptureBoundaryParser;
import org.unlaxer.parser.combinator.RecoveryDiagnostic;

/**
 * Typed view of a recovered CST: the strict AST for intact rules, explicit nodes for the rest.
 * Nothing here invents a value for skipped input, and the strict mapper keeps rejecting it.
 */
public final class RecoveredAst<T> {
    /** Half-open Unicode code-point range of the original source. */
    public record Span(int start, int end) {}

    public sealed interface Value<T> permits Complete, Partial, ErrorNode, Text {
        Span span();
    }
    /** An intact mapped rule, exactly as the strict mapper produces it. */
    public record Complete<T>(String rule, String typeName, Span span, T ast) implements Value<T> {}
    /**
     * A mapped rule containing recovered input. Associative folding and container shapes are not
     * applied: each field lists its captured values in completion order. {@code errors} holds the
     * recovered regions which no field contains.
     */
    public record Partial<T>(String rule, String typeName, Span span, List<Field<T>> fields,
            List<ErrorNode<T>> errors) implements Value<T> {
        public Partial {
            fields = List.copyOf(fields);
            errors = List.copyOf(errors);
        }
    }
    /**
     * A recovered region. {@code rule} is the nearest enclosing grammar rule, or the rule the
     * region replaced; {@code typeName} is the AST type it replaced, if that rule is mapped.
     */
    public record ErrorNode<T>(int diagnostic, String rule, Optional<String> typeName, Span span)
            implements Value<T> {}
    /**
     * Captured source without a mapped node, with surrounding U+0000..U+0020 trimmed.
     * The typed conversion (numbers, enums, quotes) happens only inside {@link Complete}.
     */
    public record Text<T>(String text, Span span) implements Value<T> {}
    /** Declared field in parameter order; an empty list was not captured. */
    public record Field<T>(String name, List<Value<T>> values) {
        public Field { values = List.copyOf(values); }
    }

    /** How one grammar rule appears in a recovered view. Generated code owns the table. */
    public record Rule(String typeName, List<String> fields, boolean skipped) {
        public Rule { fields = List.copyOf(fields); }
        public static Rule transparent() { return new Rule(null, List.of(), false); }
        public static Rule skip() { return new Rule(null, List.of(), true); }
        public static Rule mapped(String typeName, String... fields) {
            return new Rule(typeName, List.of(fields), false);
        }
    }

    private final List<Value<T>> roots;
    private final List<RecoveryDiagnostic> diagnostics;
    private final Function<Object, Optional<int[]>> spans;

    private RecoveredAst(List<Value<T>> roots, List<RecoveryDiagnostic> diagnostics,
            Function<Object, Optional<int[]>> spans) {
        this.roots = List.copyOf(roots);
        this.diagnostics = List.copyOf(diagnostics);
        this.spans = spans;
    }

    /** One value for a mapped root; a transparent root may yield several. */
    public List<Value<T>> roots() { return roots; }
    /** Every recovered region in source order. */
    public List<RecoveryDiagnostic> diagnostics() { return diagnostics; }
    /** Source span of an object inside a {@link Complete} AST, from the mapping which produced it. */
    public Optional<int[]> sourceSpanOf(Object node) { return spans.apply(node); }
    /** The strict AST, only when nothing was recovered and the root yields exactly one node. */
    public Optional<T> complete() {
        return diagnostics.isEmpty() && roots.size() == 1 && roots.get(0) instanceof Complete<T> value
            ? Optional.of(value.ast()) : Optional.empty();
    }

    /**
     * Projects a committed token for generated mappers. {@code ruleName} and {@code captures}
     * identify generated parsers; {@code map} maps one intact mapped rule token strictly.
     * {@code spans} is read once, after every {@code map} call.
     */
    public static <T> RecoveredAst<T> project(Token root, Map<String, Rule> rules,
            Function<Parser, String> ruleName, Function<Parser, List<String>> captures,
            Function<Token, T> map, Consumer<Token> visit,
            Supplier<Function<Object, Optional<int[]>>> spans) {
        var projection = new Projection<>(rules, ruleName, captures, map, visit);
        projection.prepare(root);
        List<Value<T>> roots = projection.values(root, "");
        if (roots.isEmpty() && projection.markers.isEmpty()) {
            throw new IllegalArgumentException("No mapped node found in token tree");
        }
        List<RecoveryDiagnostic> diagnostics = projection.markers.stream().map(marker -> {
            Span span = span(marker);
            return new RecoveryDiagnostic(span.start(), span.end(),
                ((RecoveryDiagnostic.Marker) marker.parser).get());
        }).toList();
        return new RecoveredAst<>(roots, diagnostics, spans.get());
    }

    private static Span span(Token token) {
        int start = token.source.offsetFromRoot().value();
        return new Span(start, start + token.source.codePointLength().value());
    }

    private record Projection<T>(Map<String, Rule> rules, Function<Parser, String> ruleName,
            Function<Parser, List<String>> captures, Function<Token, T> map, Consumer<Token> visit,
            List<Token> markers, Map<Token, Integer> indexes, Set<Token> recovered) {
        Projection(Map<String, Rule> rules, Function<Parser, String> ruleName,
                Function<Parser, List<String>> captures, Function<Token, T> map, Consumer<Token> visit) {
            this(rules, ruleName, captures, map, visit, new ArrayList<>(), new IdentityHashMap<>(),
                java.util.Collections.newSetFromMap(new IdentityHashMap<>()));
        }

        /** Finds the markers and every token above one. */
        void prepare(Token root) {
            record Frame(Token token, Frame parent) {}
            var pending = new ArrayDeque<Frame>();
            pending.push(new Frame(root, null));
            while (!pending.isEmpty()) {
                Frame frame = pending.pop();
                visit.accept(frame.token());
                if (marker(frame.token())) {
                    markers.add(frame.token());
                    for (Frame above = frame; above != null && recovered.add(above.token()); above = above.parent()) {}
                }
                for (Token child : frame.token().getOriginalChildren()) pending.push(new Frame(child, frame));
            }
            markers.sort(Comparator.comparingInt((Token token) -> span(token).start())
                .thenComparingInt(token -> span(token).end()));
            for (int i = 0; i < markers.size(); i++) indexes.put(markers.get(i), i);
        }

        List<Value<T>> values(Token token, String owner) {
            visit.accept(token);
            if (marker(token) || separator(token)) return List.copyOf(errors(token, owner));
            String name = ruleName.apply(token.parser);
            if (name == null) return children(token, owner);
            Rule rule = rules.get(name);
            if (rule.skipped() || replaced(token) != null) return List.copyOf(errors(token, owner));
            if (rule.typeName() == null || wrapper(token, name)) return children(token, name);
            return List.of(recovered.contains(token) ? partial(token, name, rule)
                : new Complete<>(name, rule.typeName(), span(token), map.apply(token)));
        }

        private List<Value<T>> children(Token token, String owner) {
            List<Value<T>> found = new ArrayList<>();
            for (Token child : token.getOriginalChildren()) found.addAll(values(child, owner));
            return found;
        }

        private Partial<T> partial(Token token, String name, Rule rule) {
            List<Field<T>> fields = new ArrayList<>();
            Set<Integer> reported = new HashSet<>();
            for (String field : rule.fields()) {
                List<Token> sites = new ArrayList<>();
                sites(token, field, true, sites);
                List<Value<T>> values = new ArrayList<>();
                for (Token site : sites) {
                    List<Value<T>> nodes = values(site, name);
                    if (nodes.isEmpty()) values.add(text(site)); else values.addAll(nodes);
                }
                values.forEach(value -> reported(value, reported));
                fields.add(new Field<>(field, values));
            }
            List<ErrorNode<T>> errors = new ArrayList<>();
            for (Token child : token.getOriginalChildren()) errors.addAll(errors(child, name));
            errors.removeIf(error -> reported.contains(error.diagnostic()));
            return new Partial<>(name, rule.typeName(), span(token), fields, errors);
        }

        /** Capture sites of this rule in completion order, never inside another rule. */
        private void sites(Token token, String field, boolean root, List<Token> found) {
            visit.accept(token);
            if (root || ruleName.apply(token.parser) == null) {
                for (Token child : token.getOriginalChildren()) sites(child, field, false, found);
            }
            for (String capture : captures.apply(token.parser)) if (capture.equals(field)) found.add(token);
        }

        /** Recovered regions below {@code token}, in CST order. */
        private List<ErrorNode<T>> errors(Token token, String owner) {
            visit.accept(token);
            String name = ruleName.apply(token.parser);
            Token marker = marker(token) ? token : name == null ? null : replaced(token);
            if (marker != null) {
                Optional<String> type = marker == token ? Optional.empty()
                    : Optional.ofNullable(rules.get(name).typeName());
                return List.of(new ErrorNode<>(indexes.get(marker), marker == token ? owner : name, type, span(marker)));
            }
            List<ErrorNode<T>> found = new ArrayList<>();
            for (Token child : token.getOriginalChildren()) {
                if (recovered.contains(child)) found.addAll(errors(child, name == null ? owner : name));
            }
            return found;
        }

        /** The marker which replaced this whole rule. */
        private Token replaced(Token token) {
            Span span = span(token);
            Token current = token;
            while (current.getOriginalChildren().size() == 1) {
                current = current.getOriginalChildren().get(0);
                if (!captures.apply(current.parser).isEmpty() || ruleName.apply(current.parser) != null) return null;
                if (marker(current)) return span(current).equals(span) ? current : null;
            }
            return null;
        }

        /** A recovery wrapper whose child succeeded is the same rule, not another node. */
        private boolean wrapper(Token token, String name) {
            return token.getOriginalChildren().stream().anyMatch(child ->
                name.equals(ruleName.apply(child.parser))
                    && token.parser instanceof org.unlaxer.parser.combinator.SyncPointRecoveryParser);
        }

        private Text<T> text(Token site) {
            visit.accept(site);
            Span span = span(site);
            String text = site.source.sourceAsString();
            int from = 0, to = text.length();
            while (from < to && text.charAt(from) <= ' ') from++;
            while (to > from && text.charAt(to - 1) <= ' ') to--;
            int start = span.start() + from;
            return new Text<>(text.substring(from, to), new Span(start, start + text.codePointCount(from, to)));
        }

        private void reported(Value<T> value, Set<Integer> found) {
            if (value instanceof ErrorNode<T> error) found.add(error.diagnostic());
            if (value instanceof Partial<T> partial) {
                partial.errors().forEach(error -> found.add(error.diagnostic()));
                partial.fields().forEach(field -> field.values().forEach(item -> reported(item, found)));
            }
        }

        private static boolean marker(Token token) {
            return token.parser instanceof RecoveryDiagnostic.Marker;
        }

        private static boolean separator(Token token) {
            return token.parser instanceof CaptureBoundaryParser boundary
                && boundary.boundaryKind() == CaptureBoundaryParser.Kind.SEPARATOR;
        }
    }
}
