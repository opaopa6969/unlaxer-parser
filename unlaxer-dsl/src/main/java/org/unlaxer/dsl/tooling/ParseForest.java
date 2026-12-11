package org.unlaxer.dsl.tooling;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalLong;
import java.util.Set;
import java.util.TreeSet;
import org.unlaxer.dsl.bootstrap.LexicalCompiler;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;
import org.unlaxer.dsl.runtime.LexicalExpression;

/**
 * General context-free analysis of a UBNF grammar: every derivation, as a packed parse forest.
 *
 * <p>This is a separate, explicitly selected analysis. Generated parsers keep their PEG meaning.
 * Choices are unordered here, repetitions are not greedy, and left recursion is allowed. Tokens
 * stay deterministic. Constructs whose acceptance depends on parse state are rejected by name.
 * See {@code docs/parse-forest.md}; Rust's {@code unlaxer_generator::forest} prints the same JSON.
 */
public final class ParseForest {
    /** Derivation counts stop here, so that both languages print the same number. */
    public static final long DERIVATION_CAP = 1_000_000_000L;
    private static final int REPEAT_CAP = 64;

    private ParseForest() {}

    /** Work and output bounds. Exceeding one is an explicit result, never a partial forest. */
    public record Limits(int steps, int nodes, int alternatives) {
        public static final Limits DEFAULT = new Limits(1_000_000, 10_000, 20_000);
    }

    public sealed interface Outcome {
        default String toJson() { return Json.write(this); }
    }

    /**
     * @param roots more than one only when input tokens may consume what trailing trivia would
     * @param derivations empty when a rule derives itself without consuming input: infinitely many
     */
    public record Accepted(List<Integer> roots, List<Node> nodes, OptionalLong derivations) implements Outcome {
        public boolean ambiguous() { return !derivations.equals(OptionalLong.of(1)); }
    }

    /** @param furthest code point just after the farthest token that matched */
    public record Rejected(int furthest) implements Outcome {}
    public record Unsupported(String subject) implements Outcome {}
    public record InvalidGrammar() implements Outcome {}
    /** @param limit which bound was exceeded: steps, nodes or alternatives */
    public record LimitExceeded(String limit) implements Outcome {}

    /**
     * @param rule the rule, or the rule that owns an anonymous group or repetition
     * @param type the {@code @mapping} class
     * @param start code point where the node was tried, so it precedes leading trivia
     */
    public record Node(String kind, String rule, Optional<String> type, int start, int end,
            List<Alternative> alternatives) {}
    /** @param choice which alternative of the rule, group or repetition */
    public record Alternative(int choice, List<Child> children) {}
    public sealed interface Child {
        Optional<String> capture();
    }
    public record NodeChild(Optional<String> capture, int node) implements Child {}
    public record LiteralChild(Optional<String> capture, String text, int start, int end) implements Child {}
    public record TokenChild(Optional<String> capture, String name, int start, int end) implements Child {}

    /** Analyses {@code input} from {@code entry}, or from the only {@code @root} rule. */
    public static Outcome parse(UBNFFile file, Optional<String> entry, String input, Limits limits) {
        Lowering grammar;
        try {
            grammar = new Lowering(file, entry);
        } catch (Stop stop) {
            return stop.outcome;
        }
        Chart chart = new Chart(grammar, input);
        return chart.run(limits.steps()) ? chart.forest(limits) : new LimitExceeded("steps");
    }

    private static final class Stop extends RuntimeException {
        private static final long serialVersionUID = 1L;
        private final transient Outcome outcome;
        Stop(Outcome outcome) {
            super(null, null, false, false);
            this.outcome = outcome;
        }
    }

    // ---- Grammar lowering ----

    private static final class Nonterminal {
        final String kind;
        final String rule;
        Optional<String> type = Optional.empty();
        final int owner;
        List<Production> productions = List.of();
        Nonterminal(String kind, String rule, int owner) {
            this.kind = kind;
            this.rule = rule;
            this.owner = owner;
        }
    }

    /** Parts from {@code consumingFrom} must consume input, so an empty iteration is no new tree. */
    private record Production(List<Part> parts, int consumingFrom) {}
    private static final int NOT_CONSUMING = Integer.MAX_VALUE;
    private record Part(Optional<String> capture, Symbol symbol) {}

    private sealed interface Symbol {}
    private record Literal(String text) implements Symbol {}
    private record TokenSymbol(String name, Matcher matcher) implements Symbol {}
    private record Reference(int id) implements Symbol {}

    /** Returns the end of the token at a UTF-16 index, or -1. */
    private interface Matcher {
        int end(String input, int start);
    }

    private static Stop unsupported(String subject) { return new Stop(new Unsupported(subject)); }

    private static final class Lowering {
        private final GrammarDecl grammar;
        private final Map<String, LexicalExpression> lexical;
        private final Map<String, Integer> rules = new HashMap<>();
        final List<Matcher> trivia = new ArrayList<>();
        final List<Nonterminal> symbols = new ArrayList<>();
        final int entry;

        Lowering(UBNFFile file, Optional<String> entryName) {
            if (file.grammars().size() != 1) throw unsupported("multiple grammars");
            grammar = file.grammars().get(0);
            try {
                lexical = LexicalCompiler.compile(grammar);
            } catch (IllegalArgumentException error) {
                throw new Stop(new InvalidGrammar());
            }
            String style = null;
            for (GlobalSetting setting : grammar.settings()) {
                if (Set.of("package", "ubnf", "feature", "memoSafeToken").contains(setting.key())) continue;
                if (!setting.key().equals("whitespace") || style != null
                        || !(setting.value() instanceof StringSettingValue value)) {
                    throw unsupported("setting " + setting.key());
                }
                style = value.value();
            }
            Set<String> names = new HashSet<>();
            for (TokenDecl token : grammar.tokens()) {
                if (!names.add(token.name())) throw unsupported("duplicate " + token.name());
            }
            Matcher global = style == null ? ParseForest::noTrivia : style(style);
            Integer root = null;
            for (int index = 0; index < grammar.rules().size(); index++) {
                RuleDecl rule = grammar.rules().get(index);
                if (!names.add(rule.name())) throw unsupported("duplicate " + rule.name());
                rules.put(rule.name(), index);
                Nonterminal symbol = new Nonterminal("rule", rule.name(), index);
                Matcher local = global;
                for (Annotation annotation : rule.annotations()) {
                    if (annotation instanceof RootAnnotation) {
                        if (root != null) throw unsupported("root");
                        root = index;
                    } else if (annotation instanceof MappingAnnotation mapping) {
                        symbol.type = Optional.of(mapping.className());
                    } else if (annotation instanceof WhitespaceAnnotation whitespace) {
                        local = style(whitespace.style().orElse("javaStyle"));
                    } else {
                        String name = restricting(annotation);
                        if (name != null) throw unsupported("@" + name + " in " + rule.name());
                    }
                }
                trivia.add(local);
                symbols.add(symbol);
            }
            Integer start = entryName.isPresent() ? rules.get(entryName.get()) : root;
            if (start == null) throw unsupported("root");
            entry = start;
            for (int index = 0; index < grammar.rules().size(); index++) {
                symbols.get(index).productions = productions(grammar.rules().get(index).body(), index);
            }
        }

        /** Annotations that make a generated parser accept less than its context-free grammar. */
        private static String restricting(Annotation annotation) {
            if (annotation instanceof InterleaveAnnotation) return "interleave";
            if (annotation instanceof LexicalContextAnnotation) return "lexicalContext";
            if (annotation instanceof BackrefAnnotation) return "backref";
            if (annotation instanceof LongestChoiceAnnotation) return "longestChoice";
            if (annotation instanceof UniqueLongestChoiceAnnotation) return "uniqueLongestChoice";
            if (annotation instanceof PredicateAnnotation) return "predicate";
            if (annotation instanceof NamePredicateAnnotation) return "namePredicate";
            return null;
        }

        private Matcher style(String value) {
            String style = value.trim();
            if (style.equalsIgnoreCase("javaStyle")) return ParseForest::javaTrivia;
            if (style.equalsIgnoreCase("none")) return ParseForest::noTrivia;
            LexicalExpression program = lexical.get(style);
            if (program == null) throw unsupported("whitespace " + style);
            checkText(style, program);
            return (input, start) -> Math.max(start, program.match(input, start));
        }

        private static List<SequenceBody> alternatives(RuleBody body) {
            if (body instanceof ChoiceBody choice) return choice.alternatives();
            return List.of((SequenceBody) body);
        }

        private List<Production> productions(RuleBody body, int owner) {
            List<Production> result = new ArrayList<>();
            for (SequenceBody sequence : alternatives(body)) {
                List<Part> parts = new ArrayList<>();
                for (AnnotatedElement element : sequence.elements()) parts.add(part(element, owner));
                result.add(new Production(parts, NOT_CONSUMING));
            }
            return result;
        }

        private Part part(AnnotatedElement element, int owner) {
            if (element.typeofConstraint().isPresent()) throw reject("@typeof", owner);
            return new Part(element.captureName(), atom(element.element(), owner));
        }

        /** A repeated or optional body as one symbol. */
        private Part body(RuleBody body, int owner) {
            List<SequenceBody> alternatives = alternatives(body);
            if (alternatives.size() == 1 && alternatives.get(0).elements().size() == 1) {
                return part(alternatives.get(0).elements().get(0), owner);
            }
            return bare(anonymous("group", owner, productions(body, owner)));
        }

        private static Part bare(Symbol symbol) { return new Part(Optional.empty(), symbol); }

        private Symbol anonymous(String kind, int owner, List<Production> productions) {
            Nonterminal symbol = new Nonterminal(kind, grammar.rules().get(owner).name(), owner);
            symbol.productions = productions;
            symbols.add(symbol);
            return new Reference(symbols.size() - 1);
        }

        private Stop reject(String what, int owner) {
            return unsupported(what + " in " + grammar.rules().get(owner).name());
        }

        private Symbol repeat(Part body, int min, int max, int owner) {
            boolean open = max == Integer.MAX_VALUE;
            List<Production> productions = new ArrayList<>();
            for (int count = min; count <= (open ? min : max); count++) {
                productions.add(new Production(java.util.Collections.nCopies(count, body),
                    count > min ? min : NOT_CONSUMING));
            }
            if (open) productions.add(new Production(List.of(bare(new Reference(symbols.size())), body), 1));
            return anonymous("repeat", owner, productions);
        }

        private Symbol atom(AtomicElement element, int owner) {
            if (element instanceof TerminalElement terminal) {
                if (terminal.value().isEmpty() || !wellFormed(terminal.value())) throw reject("literal", owner);
                return new Literal(terminal.value());
            }
            if (element instanceof RuleRefElement reference) {
                if (reference.namespace().isPresent()) throw reject("reference " + reference.name(), owner);
                return reference(reference.name(), owner);
            }
            if (element instanceof GroupElement group) {
                return anonymous("group", owner, productions(group.body(), owner));
            }
            if (element instanceof OptionalElement optional) {
                Part body = body(optional.body(), owner);
                return anonymous("optional", owner, List.of(new Production(List.of(), NOT_CONSUMING),
                    new Production(List.of(body), 0)));
            }
            if (element instanceof RepeatElement value) {
                return repeat(body(value.body(), owner), 0, Integer.MAX_VALUE, owner);
            }
            if (element instanceof OneOrMoreElement value) {
                return repeat(bare(atom(value.body(), owner)), 1, Integer.MAX_VALUE, owner);
            }
            if (element instanceof BoundedRepeatElement value) {
                Part body = bare(atom(value.body(), owner));
                if ((value.max() == Integer.MAX_VALUE ? value.min() : value.max()) > REPEAT_CAP) {
                    throw reject("repeat bound", owner);
                }
                return repeat(body, value.min(), value.max(), owner);
            }
            if (element instanceof SeparatedElement value) {
                Part item = bare(atom(value.element(), owner));
                Part separator = bare(atom(value.separator(), owner));
                Part again = bare(new Reference(symbols.size()));
                return anonymous("separated", owner, List.of(new Production(List.of(item), NOT_CONSUMING),
                    new Production(List.of(again, separator, item), NOT_CONSUMING)));
            }
            if (element instanceof OwnedCaptureElement) throw reject("CAPTURE", owner);
            if (element instanceof ReplayElement) throw reject("SAME_AS", owner);
            if (element instanceof CaptureScopeElement) throw reject("CAPTURE_SCOPE", owner);
            if (element instanceof CommitElement) throw reject("COMMIT", owner);
            if (element instanceof LabelElement) throw reject("LABEL", owner);
            if (element instanceof CatchElement) throw reject("CATCH", owner);
            throw reject("ERROR", owner);
        }

        private Symbol reference(String name, int owner) {
            Integer rule = rules.get(name);
            if (rule != null) return new Reference(rule);
            TokenDecl token = grammar.tokens().stream().filter(t -> t.name().equals(name)).findFirst()
                .orElseThrow(() -> reject("reference " + name, owner));
            Matcher matcher;
            if (token instanceof TokenDecl.Declarative) {
                LexicalExpression program = lexical.get(name);
                checkText(name, program);
                matcher = program::match;
            } else if (token instanceof TokenDecl.Any) {
                matcher = ParseForest::next;
            } else if (token instanceof TokenDecl.Eof) {
                matcher = (input, start) -> start == input.length() ? start : -1;
            } else if (token instanceof TokenDecl.Empty) {
                matcher = (input, start) -> start;
            } else if (token instanceof TokenDecl.CharRange range) {
                matcher = (input, start) -> start < input.length() && range.min() <= input.codePointAt(start)
                    && input.codePointAt(start) <= range.max() ? next(input, start) : -1;
            } else if (token instanceof TokenDecl.Negation negation) {
                matcher = (input, start) -> start < input.length()
                    && negation.excludedChars().indexOf(input.codePointAt(start)) < 0 ? next(input, start) : -1;
            } else {
                throw unsupported("token " + name);
            }
            return new TokenSymbol(name, matcher);
        }

        /** Rust tokens hold scalar text only. */
        private static void checkText(String name, LexicalExpression program) {
            if (!wellFormed(program.text())) throw unsupported("token " + name);
            for (LexicalExpression child : program.children()) checkText(name, child);
        }

        private static boolean wellFormed(String text) {
            return text.codePoints().noneMatch(c -> c >= 0xd800 && c <= 0xdfff);
        }
    }

    private static int next(String input, int start) {
        return start < input.length() ? start + Character.charCount(input.codePointAt(start)) : -1;
    }

    private static int noTrivia(String input, int start) { return start; }

    private static int javaTrivia(String input, int start) {
        int position = start;
        while (position < input.length()
                && (input.charAt(position) == ' ' || input.charAt(position) >= 9 && input.charAt(position) <= 13)) {
            position++;
        }
        if (input.startsWith("//", position)) {
            while (position < input.length() && "\r\n".indexOf(input.charAt(position)) < 0) position++;
        } else if (input.startsWith("/*", position)) {
            int end = input.indexOf("*/", position + 2);
            if (end >= 0) position = end + 2;
        }
        return position;
    }

    // ---- Recognition: every (rule, start) keeps its set of ends and the positions waiting on it ----

    private record Step(Call call, int production, int dot, int position) {
        Step next(int end) { return new Step(call, production, dot + 1, end); }
    }

    private record Key(int symbol, int start) {}
    private record Span(int start, int end) {}

    private static final class Call {
        final int symbol;
        final int start;
        final TreeSet<Integer> ends = new TreeSet<>();
        final List<Step> waiting = new ArrayList<>();
        Call(int symbol, int start) {
            this.symbol = symbol;
            this.start = start;
        }
    }

    private static final class Chart {
        private final Lowering grammar;
        private final String input;
        private final Map<Key, Call> calls = new HashMap<>();
        private final Set<Step> seen = new HashSet<>();
        private final ArrayDeque<Step> pending = new ArrayDeque<>();
        private final Call root;
        private int furthest;

        Chart(Lowering grammar, String input) {
            this.grammar = grammar;
            this.input = input;
            root = call(grammar.entry, 0);
        }

        private Call call(int symbol, int start) {
            Call known = calls.get(new Key(symbol, start));
            if (known != null) return known;
            Call call = new Call(symbol, start);
            calls.put(new Key(symbol, start), call);
            for (int production = 0; production < grammar.symbols.get(symbol).productions.size(); production++) {
                push(new Step(call, production, 0, start));
            }
            return call;
        }

        private void push(Step step) {
            if (seen.add(step)) pending.push(step);
        }

        boolean run(int limit) {
            while (!pending.isEmpty()) {
                if (seen.size() > limit) return false;
                Step step = pending.pop();
                Nonterminal nonterminal = grammar.symbols.get(step.call.symbol);
                List<Part> parts = nonterminal.productions.get(step.production).parts();
                if (step.dot == parts.size()) {
                    if (step.call.ends.add(step.position)) {
                        for (Step waiting : List.copyOf(step.call.waiting)) push(waiting.next(step.position));
                    }
                } else if (parts.get(step.dot).symbol() instanceof Reference reference) {
                    Call call = call(reference.id(), step.position);
                    call.waiting.add(step);
                    for (int end : List.copyOf(call.ends)) push(step.next(end));
                } else {
                    Span span = terminal(nonterminal, parts.get(step.dot).symbol(), step.position);
                    if (span != null) {
                        furthest = Math.max(furthest, span.end());
                        push(step.next(span.end()));
                    }
                }
            }
            return seen.size() <= limit;
        }

        /** A token that consumes nothing leaves leading trivia alone. */
        private Span terminal(Nonterminal owner, Symbol symbol, int from) {
            int start = skip(grammar.trivia.get(owner.owner), from);
            int end;
            if (symbol instanceof Literal literal) {
                end = input.startsWith(literal.text(), start) ? start + literal.text().length() : -1;
            } else {
                end = ((TokenSymbol) symbol).matcher().end(input, start);
            }
            if (end < 0) return null;
            return end == start ? new Span(from, from) : new Span(start, end);
        }

        private int skip(Matcher trivia, int from) {
            int position = from;
            while (true) {
                int end = trivia.end(input, position);
                if (end <= position) return position;
                position = end;
            }
        }

        // ---- Forest ----

        private record Found(Call call, int end) {}

        Outcome forest(Limits limits) {
            int[] codePoints = codePoints(input);
            List<Found> found = new ArrayList<>();
            Map<Found, Integer> ids = new HashMap<>();
            List<Integer> roots = new ArrayList<>();
            Matcher trivia = grammar.trivia.get(grammar.symbols.get(grammar.entry).owner);
            for (int end : root.ends) {
                if (skip(trivia, end) != input.length()) continue;
                Found key = new Found(root, end);
                ids.put(key, found.size());
                roots.add(found.size());
                found.add(key);
            }
            if (found.isEmpty()) return new Rejected(codePoints[furthest]);
            List<Node> nodes = new ArrayList<>();
            int total = 0;
            while (nodes.size() < found.size()) {
                Found current = found.get(nodes.size());
                Nonterminal symbol = grammar.symbols.get(current.call.symbol);
                List<Alternative> alternatives = new ArrayList<>();
                for (int choice = 0; choice < symbol.productions.size(); choice++) {
                    Production production = symbol.productions.get(choice);
                    Walk walk = new Walk(symbol, production, current.end, limits.alternatives() - total);
                    walk.from(current.call.start);
                    total += walk.found.size();
                    if (total > limits.alternatives()) return new LimitExceeded("alternatives");
                    for (List<Span> path : walk.found) {
                        List<Child> children = new ArrayList<>();
                        for (int at = 0; at < path.size(); at++) {
                            Part part = production.parts().get(at);
                            Span span = path.get(at);
                            int start = codePoints[span.start()];
                            int end = codePoints[span.end()];
                            if (part.symbol() instanceof Reference reference) {
                                Found key = new Found(calls.get(new Key(reference.id(), span.start())), span.end());
                                Integer id = ids.get(key);
                                if (id == null) {
                                    id = found.size();
                                    ids.put(key, id);
                                    found.add(key);
                                }
                                children.add(new NodeChild(part.capture(), id));
                            } else if (part.symbol() instanceof Literal literal) {
                                children.add(new LiteralChild(part.capture(), literal.text(), start, end));
                            } else {
                                children.add(new TokenChild(part.capture(),
                                    ((TokenSymbol) part.symbol()).name(), start, end));
                            }
                        }
                        alternatives.add(new Alternative(choice, List.copyOf(children)));
                    }
                }
                if (found.size() > limits.nodes()) return new LimitExceeded("nodes");
                nodes.add(new Node(symbol.kind, symbol.rule, symbol.type, codePoints[current.call.start],
                    codePoints[current.end], List.copyOf(alternatives)));
            }
            return new Accepted(List.copyOf(roots), List.copyOf(nodes), derivations(nodes, roots));
        }

        /** Every way one production covers one span. Token and child boundaries, in source order. */
        private final class Walk {
            private final Nonterminal owner;
            private final Production production;
            private final int end;
            private final int room;
            /** (parts done, position) from which the span cannot be completed. */
            private final Set<Key> dead = new HashSet<>();
            private final List<Span> path = new ArrayList<>();
            final List<List<Span>> found = new ArrayList<>();

            Walk(Nonterminal owner, Production production, int end, int room) {
                this.owner = owner;
                this.production = production;
                this.end = end;
                this.room = room;
            }

            boolean from(int position) {
                int dot = path.size();
                if (dot == production.parts().size()) {
                    if (position == end) found.add(List.copyOf(path));
                    return position == end;
                }
                if (dead.contains(new Key(dot, position))) return false;
                List<Span> spans = new ArrayList<>();
                if (production.parts().get(dot).symbol() instanceof Reference reference) {
                    Call call = calls.get(new Key(reference.id(), position));
                    if (call != null) for (int stop : call.ends) spans.add(new Span(position, stop));
                } else {
                    Span span = terminal(owner, production.parts().get(dot).symbol(), position);
                    if (span != null) spans.add(span);
                }
                boolean reached = false;
                for (Span span : spans) {
                    if (span.end() > end || dot >= production.consumingFrom() && span.end() == position) continue;
                    if (found.size() > room) return true;
                    path.add(span);
                    reached |= from(span.end());
                    path.remove(path.size() - 1);
                }
                if (!reached) dead.add(new Key(dot, position));
                return reached;
            }
        }
    }

    /** Trees under the roots, or empty when a node contains itself. */
    private static OptionalLong derivations(List<Node> nodes, List<Integer> roots) {
        List<List<Integer>> parents = new ArrayList<>();
        int[] waiting = new int[nodes.size()];
        for (int id = 0; id < nodes.size(); id++) parents.add(new ArrayList<>());
        ArrayDeque<Integer> ready = new ArrayDeque<>();
        for (int id = 0; id < nodes.size(); id++) {
            Set<Integer> children = new HashSet<>();
            for (Alternative alternative : nodes.get(id).alternatives()) {
                for (Child child : alternative.children()) {
                    if (child instanceof NodeChild node) children.add(node.node());
                }
            }
            for (int child : children) parents.get(child).add(id);
            waiting[id] = children.size();
            if (children.isEmpty()) ready.push(id);
        }
        Map<Integer, Long> counts = new HashMap<>();
        while (!ready.isEmpty()) {
            int id = ready.pop();
            long sum = 0;
            for (Alternative alternative : nodes.get(id).alternatives()) {
                long product = 1;
                for (Child child : alternative.children()) {
                    if (child instanceof NodeChild node) {
                        product = Math.min(DERIVATION_CAP, product * counts.get(node.node()));
                    }
                }
                sum = Math.min(DERIVATION_CAP, sum + product);
            }
            counts.put(id, sum);
            for (int parent : parents.get(id)) if (--waiting[parent] == 0) ready.push(parent);
        }
        if (counts.size() != nodes.size()) return OptionalLong.empty();
        long total = 0;
        for (int root : roots) total = Math.min(DERIVATION_CAP, total + counts.get(root));
        return OptionalLong.of(total);
    }

    /** Code point offset of every UTF-16 boundary. */
    private static int[] codePoints(String input) {
        int[] result = new int[input.length() + 1];
        int count = 0;
        for (int at = 0; at < input.length(); ) {
            int length = Character.charCount(input.codePointAt(at));
            result[at] = count++;
            if (length == 2) result[at + 1] = count;
            at += length;
        }
        result[input.length()] = count;
        return result;
    }

    // ---- JSON ----

    private static final class Json {
        private final StringBuilder out = new StringBuilder("{\"schemaVersion\":1,\"status\":");

        static String write(Outcome outcome) {
            Json json = new Json();
            if (outcome instanceof Accepted accepted) json.accepted(accepted);
            else if (outcome instanceof Rejected rejected) {
                json.out.append("\"rejected\",\"furthest\":").append(rejected.furthest());
            } else if (outcome instanceof Unsupported unsupported) {
                json.out.append("\"unsupported\",\"subject\":").append(quote(unsupported.subject()));
            } else if (outcome instanceof LimitExceeded limit) {
                json.out.append("\"limit\",\"limit\":").append(quote(limit.limit()));
            } else {
                json.out.append("\"invalid-grammar\"");
            }
            return json.out.append('}').toString();
        }

        private void accepted(Accepted forest) {
            out.append("\"accepted\",\"ambiguous\":").append(forest.ambiguous()).append(",\"derivations\":");
            if (forest.derivations().isPresent()) out.append(forest.derivations().getAsLong());
            else out.append("\"infinite\"");
            out.append(",\"roots\":").append(forest.roots()).append(",\"nodes\":[");
            for (int id = 0; id < forest.nodes().size(); id++) {
                Node node = forest.nodes().get(id);
                out.append(id == 0 ? "" : ",").append("{\"id\":").append(id).append(",\"kind\":")
                    .append(quote(node.kind())).append(",\"rule\":").append(quote(node.rule()))
                    .append(",\"type\":").append(optional(node.type())).append(",\"start\":").append(node.start())
                    .append(",\"end\":").append(node.end()).append(",\"alternatives\":[");
                String separator = "";
                for (Alternative alternative : node.alternatives()) {
                    out.append(separator).append("{\"choice\":").append(alternative.choice())
                        .append(",\"children\":[");
                    separator = "";
                    for (Child child : alternative.children()) {
                        out.append(separator);
                        child(child);
                        separator = ",";
                    }
                    out.append("]}");
                    separator = ",";
                }
                out.append("]}");
            }
            out.append(']');
        }

        private void child(Child child) {
            out.append("{\"capture\":").append(optional(child.capture())).append(',');
            if (child instanceof NodeChild node) {
                out.append("\"node\":").append(node.node());
            } else if (child instanceof LiteralChild literal) {
                span("literal", literal.text(), literal.start(), literal.end());
            } else if (child instanceof TokenChild token) {
                span("token", token.name(), token.start(), token.end());
            }
            out.append('}');
        }

        private void span(String key, String value, int start, int end) {
            out.append('"').append(key).append("\":").append(quote(value)).append(",\"start\":").append(start)
                .append(",\"end\":").append(end);
        }

        private static String optional(Optional<String> value) { return value.map(Json::quote).orElse("null"); }

        private static String quote(String value) {
            StringBuilder json = new StringBuilder("\"");
            for (char ch : value.toCharArray()) {
                if (ch == '"' || ch == '\\') json.append('\\').append(ch);
                else if (ch < ' ') json.append(String.format("\\u%04x", (int) ch));
                else json.append(ch);
            }
            return json.append('"').toString();
        }
    }
}
