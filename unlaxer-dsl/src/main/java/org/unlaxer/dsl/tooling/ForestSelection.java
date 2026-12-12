package org.unlaxer.dsl.tooling;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalLong;
import java.util.Set;
import org.unlaxer.dsl.bootstrap.PrecedenceLevels;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;
import org.unlaxer.dsl.tooling.ParseForest.Accepted;
import org.unlaxer.dsl.tooling.ParseForest.Alternative;
import org.unlaxer.dsl.tooling.ParseForest.Child;
import org.unlaxer.dsl.tooling.ParseForest.LiteralChild;
import org.unlaxer.dsl.tooling.ParseForest.Node;
import org.unlaxer.dsl.tooling.ParseForest.NodeChild;
import org.unlaxer.dsl.tooling.ParseForest.TokenChild;

/**
 * Narrows a parse forest to one tree with {@code @precedence}, {@code @leftAssoc}, {@code @rightAssoc}
 * and explicit preferences, or reports where it stays ambiguous. It never picks the first candidate.
 * See {@code docs/forest-selection.md}; Rust's {@code unlaxer_generator::forest_select} prints the same JSON.
 */
public final class ForestSelection {
    private static final long FREE = Long.MIN_VALUE;
    /** Where an operand stands in its operator: only a reading open toward the operator conflicts. */
    private static final int NONE = 0;
    private static final int FIRST = 1;
    private static final int LAST = 2;

    private ForestSelection() {}

    /** Operator annotations and preferences by rule name. */
    public static final class Rules {
        private final Map<String, Long> levels = new HashMap<>();
        private final Map<String, Boolean> left = new HashMap<>();
        private final Map<String, Integer> prefer;

        private Rules(Map<String, Integer> prefer) {
            this.prefer = prefer;
        }
    }

    public sealed interface Selection {
        default String toJson() { return Json.write(this); }
    }

    /** @param picks the chosen node and alternative of every tree node, in preorder */
    public record Selected(Accepted forest, List<Pick> picks) implements Selection {}
    /** @param alternative index into the node's {@code alternatives} */
    public record Pick(int node, int alternative) {}
    /** @param derivations remaining trees, capped; empty when infinitely many */
    public record Ambiguous(OptionalLong derivations, List<Ambiguity> ambiguities) implements Selection {}
    /**
     * @param node empty when more than one root remains
     * @param alternatives remaining indexes into the node's {@code alternatives}, or into {@code roots}
     */
    public record Ambiguity(Optional<Integer> node, String rule, int start, int end, List<Integer> alternatives) {
        public int candidates() { return alternatives.size(); }
    }
    public record Excluded() implements Selection {}
    public record LimitExceeded(String limit) implements Selection {}

    /**
     * Reads the operator annotations, or names the construct that cannot be selected with.
     *
     * @param prefer rule name to choice, in command line order
     */
    public static Rules rules(UBNFFile file, Map<String, Integer> prefer) throws UnsupportedException {
        Rules rules = new Rules(new LinkedHashMap<>(prefer));
        GrammarDecl grammar = file.grammars().get(0);
        Map<Long, Boolean> byLevel = new HashMap<>();
        Map<String, Integer> choices = new HashMap<>();
        for (RuleDecl rule : grammar.rules()) {
            boolean leftAssoc = false;
            boolean rightAssoc = false;
            List<Integer> levels = new ArrayList<>();
            for (Annotation annotation : rule.annotations()) {
                if (annotation instanceof LeftAssocAnnotation) leftAssoc = true;
                else if (annotation instanceof RightAssocAnnotation) rightAssoc = true;
                else if (annotation instanceof PrecedenceAnnotation precedence) levels.add(precedence.level());
            }
            String name = rule.name();
            choices.put(name, rule.body() instanceof ChoiceBody choice ? choice.alternatives().size() : 1);
            if (leftAssoc && rightAssoc) throw new UnsupportedException("@leftAssoc and @rightAssoc in " + name);
            if (levels.size() > 1) throw new UnsupportedException("duplicate @precedence in " + name);
            if (levels.size() == 1 && PrecedenceLevels.overflow(levels.get(0))) {
                throw new UnsupportedException("@precedence in " + name);
            }
            if ((leftAssoc || rightAssoc) && levels.isEmpty()) {
                throw new UnsupportedException("@" + (leftAssoc ? "left" : "right") + "Assoc without @precedence in "
                    + name);
            }
            if (!levels.isEmpty() && !leftAssoc && !rightAssoc) {
                throw new UnsupportedException("@precedence without @leftAssoc or @rightAssoc in " + name);
            }
            if (levels.isEmpty()) continue;
            long level = levels.get(0);
            Boolean existing = byLevel.putIfAbsent(level, leftAssoc);
            if (existing != null && existing != leftAssoc) {
                throw new UnsupportedException("mixed associativity at level " + level);
            }
            rules.levels.put(name, level);
            rules.left.put(name, leftAssoc);
        }
        for (Map.Entry<String, Integer> entry : prefer.entrySet()) {
            Integer count = choices.get(entry.getKey());
            if (count == null || entry.getValue() >= count) {
                throw new UnsupportedException("--prefer " + entry.getKey() + "=" + entry.getValue());
            }
        }
        return rules;
    }

    /** A grammar that annotations cannot select with. */
    public static final class UnsupportedException extends Exception {
        private static final long serialVersionUID = 1L;
        public UnsupportedException(String subject) {
            super(subject, null, false, false);
        }
        public String subject() { return getMessage(); }
    }

    // ---- Selection ----

    /** A node read as an operand at {@code side}, under a lower bound on the level of its reading. */
    private record State(int node, long bound, int side) {}
    /** A reading allowed under the bound: its alternative and the states of its node children. */
    private record Reading(int alternative, int[] children) {}

    /** Selects one tree, or reports the outermost places where several remain. */
    public static Selection select(Rules rules, Accepted forest, ParseForest.Limits limits) {
        return new Selector(rules, forest).run(limits);
    }

    private static final class Selector {
        private final Rules rules;
        private final Accepted forest;
        private final List<Node> nodes;
        private final List<State> states = new ArrayList<>();
        private final Map<State, Integer> ids = new HashMap<>();
        private final List<List<Reading>> readings = new ArrayList<>();
        private boolean[] productive;
        /** Readings whose children are all productive, after {@code --prefer}. */
        private final List<List<Reading>> kept = new ArrayList<>();

        Selector(Rules rules, Accepted forest) {
            this.rules = rules;
            this.forest = forest;
            this.nodes = forest.nodes();
        }

        Selection run(ParseForest.Limits limits) {
            List<Integer> roots = new ArrayList<>();
            for (int root : forest.roots()) roots.add(state(new State(root, FREE, NONE)));
            for (int id = 0; id < states.size(); id++) readings.add(readings(states.get(id)));
            productive();
            for (int id = 0; id < states.size(); id++) kept.add(keep(id));
            List<Integer> live = new ArrayList<>();
            for (int index = 0; index < roots.size(); index++) if (productive[roots.get(index)]) live.add(index);
            if (live.isEmpty()) return new Excluded();
            OptionalLong total = count(roots, live);
            if (total.equals(OptionalLong.of(1))) return picks(roots.get(live.get(0)), limits);
            return new Ambiguous(total, ambiguities(roots, live));
        }

        private int state(State state) {
            Integer id = ids.get(state);
            if (id != null) return id;
            ids.put(state, states.size());
            states.add(state);
            return states.size() - 1;
        }

        private boolean isRule(Child child) {
            return child instanceof NodeChild node && nodes.get(node.node()).kind().equals("rule");
        }

        /** Readings of the node that the bound allows, discovering their child states. */
        private List<Reading> readings(State state) {
            Node node = nodes.get(state.node());
            boolean rule = node.kind().equals("rule");
            Long level = rule ? rules.levels.get(node.rule()) : null;
            List<Reading> result = new ArrayList<>();
            for (int index = 0; index < node.alternatives().size(); index++) {
                List<Child> children = node.alternatives().get(index).children();
                int last = children.size() - 1;
                long first = FREE;
                long end = FREE;
                boolean unit = rule && children.size() == 1 && isRule(children.get(0));
                if (unit) {
                    first = state.bound();
                } else if (level != null && children.size() >= 2
                        && (isRule(children.get(0)) || isRule(children.get(last)))) {
                    boolean open = state.side() == FIRST ? isRule(children.get(last))
                        : state.side() == LAST && isRule(children.get(0));
                    if (open && level < state.bound()) continue;
                    boolean left = rules.left.get(node.rule());
                    first = left ? level : level + 1;
                    end = left ? level + 1 : level;
                }
                List<Integer> states = new ArrayList<>();
                for (int at = 0; at < children.size(); at++) {
                    if (!(children.get(at) instanceof NodeChild child)) continue;
                    long bound = FREE;
                    int side = NONE;
                    if (unit) {
                        bound = first;
                        side = state.side();
                    } else if (isRule(child) && at == 0 && first != FREE) {
                        bound = first;
                        side = FIRST;
                    } else if (isRule(child) && at == last && end != FREE) {
                        bound = end;
                        side = LAST;
                    }
                    states.add(state(new State(child.node(), bound, side)));
                }
                result.add(new Reading(index, states.stream().mapToInt(Integer::intValue).toArray()));
            }
            return result;
        }

        /** States with at least one finite tree: the least fixed point. */
        private void productive() {
            productive = new boolean[states.size()];
            List<List<int[]>> parents = new ArrayList<>();
            for (int id = 0; id < states.size(); id++) parents.add(new ArrayList<>());
            List<int[]> missing = new ArrayList<>();
            ArrayDeque<Integer> ready = new ArrayDeque<>();
            for (int id = 0; id < states.size(); id++) {
                int[] counts = new int[readings.get(id).size()];
                for (int index = 0; index < counts.length; index++) {
                    int[] children = readings.get(id).get(index).children();
                    counts[index] = children.length;
                    for (int child : children) parents.get(child).add(new int[] {id, index});
                    if (children.length == 0 && !productive[id]) {
                        productive[id] = true;
                        ready.add(id);
                    }
                }
                missing.add(counts);
            }
            while (!ready.isEmpty()) {
                int id = ready.poll();
                for (int[] parent : parents.get(id)) {
                    if (--missing.get(parent[0])[parent[1]] == 0 && !productive[parent[0]]) {
                        productive[parent[0]] = true;
                        ready.add(parent[0]);
                    }
                }
            }
        }

        private List<Reading> keep(int id) {
            List<Reading> result = new ArrayList<>();
            for (Reading reading : readings.get(id)) {
                boolean all = true;
                for (int child : reading.children()) all &= productive[child];
                if (all) result.add(reading);
            }
            Node node = nodes.get(states.get(id).node());
            Integer choice = node.kind().equals("rule") ? rules.prefer.get(node.rule()) : null;
            if (choice == null) return result;
            List<Reading> preferred = new ArrayList<>();
            for (Reading reading : result) {
                if (node.alternatives().get(reading.alternative()).choice() == choice) preferred.add(reading);
            }
            return preferred.isEmpty() ? result : preferred;
        }

        /** Trees under the live roots, or empty when a reachable state contains itself. */
        private OptionalLong count(List<Integer> roots, List<Integer> live) {
            Set<Integer> reached = new HashSet<>();
            ArrayDeque<Integer> pending = new ArrayDeque<>();
            for (int index : live) if (reached.add(roots.get(index))) pending.add(roots.get(index));
            while (!pending.isEmpty()) {
                for (Reading reading : kept.get(pending.poll())) {
                    for (int child : reading.children()) if (reached.add(child)) pending.add(child);
                }
            }
            Map<Integer, List<Integer>> parents = new HashMap<>();
            Map<Integer, Integer> waiting = new HashMap<>();
            ArrayDeque<Integer> ready = new ArrayDeque<>();
            for (int id : reached) {
                Set<Integer> children = new HashSet<>();
                for (Reading reading : kept.get(id)) for (int child : reading.children()) children.add(child);
                for (int child : children) parents.computeIfAbsent(child, key -> new ArrayList<>()).add(id);
                waiting.put(id, children.size());
                if (children.isEmpty()) ready.add(id);
            }
            Map<Integer, Long> counts = new HashMap<>();
            while (!ready.isEmpty()) {
                int id = ready.poll();
                long sum = 0;
                for (Reading reading : kept.get(id)) {
                    long product = 1;
                    for (int child : reading.children()) {
                        product = Math.min(ParseForest.DERIVATION_CAP, product * counts.get(child));
                    }
                    sum = Math.min(ParseForest.DERIVATION_CAP, sum + product);
                }
                counts.put(id, sum);
                for (int parent : parents.getOrDefault(id, List.of())) {
                    if (waiting.merge(parent, -1, Integer::sum) == 0) ready.add(parent);
                }
            }
            if (counts.size() != reached.size()) return OptionalLong.empty();
            long total = 0;
            for (int index : live) total = Math.min(ParseForest.DERIVATION_CAP, total + counts.get(roots.get(index)));
            return OptionalLong.of(total);
        }

        private Selection picks(int root, ParseForest.Limits limits) {
            List<Pick> picks = new ArrayList<>();
            ArrayDeque<Integer> pending = new ArrayDeque<>();
            pending.push(root);
            while (!pending.isEmpty()) {
                int id = pending.pop();
                if (picks.size() == limits.alternatives()) return new LimitExceeded("alternatives");
                Reading reading = kept.get(id).get(0);
                picks.add(new Pick(states.get(id).node(), reading.alternative()));
                for (int at = reading.children().length - 1; at >= 0; at--) pending.push(reading.children()[at]);
            }
            return new Selected(forest, List.copyOf(picks));
        }

        /** The first states, from the roots and left to right, where more than one reading remains. */
        private List<Ambiguity> ambiguities(List<Integer> roots, List<Integer> live) {
            List<Ambiguity> result = new ArrayList<>();
            if (live.size() > 1) {
                int end = 0;
                for (int index : live) end = Math.max(end, nodes.get(forest.roots().get(index)).end());
                Node first = nodes.get(forest.roots().get(live.get(0)));
                result.add(new Ambiguity(Optional.empty(), first.rule(), first.start(), end, List.copyOf(live)));
                return result;
            }
            Set<Integer> seen = new HashSet<>();
            ArrayDeque<Integer> pending = new ArrayDeque<>();
            pending.push(roots.get(live.get(0)));
            while (!pending.isEmpty()) {
                int id = pending.pop();
                if (!seen.add(id)) continue;
                List<Reading> remaining = kept.get(id);
                if (remaining.size() > 1) {
                    int nodeId = states.get(id).node();
                    Node node = nodes.get(nodeId);
                    result.add(new Ambiguity(Optional.of(nodeId), node.rule(), node.start(), node.end(),
                        remaining.stream().map(Reading::alternative).toList()));
                    continue;
                }
                int[] children = remaining.get(0).children();
                for (int at = children.length - 1; at >= 0; at--) pending.push(children[at]);
            }
            return result;
        }
    }

    // ---- JSON ----

    private static final class Json {
        private final StringBuilder out = new StringBuilder("{\"status\":");

        static String write(Selection selection) {
            Json json = new Json();
            if (selection instanceof Selected selected) json.selected(selected);
            else if (selection instanceof Ambiguous ambiguous) json.ambiguous(ambiguous);
            else if (selection instanceof LimitExceeded limit) {
                json.out.append("\"limit\",\"limit\":").append(quote(limit.limit()));
            } else {
                json.out.append("\"excluded\"");
            }
            return json.out.append('}').toString();
        }

        private void ambiguous(Ambiguous ambiguous) {
            out.append("\"ambiguous\",\"derivations\":");
            if (ambiguous.derivations().isPresent()) out.append(ambiguous.derivations().getAsLong());
            else out.append("\"infinite\"");
            out.append(",\"ambiguities\":[");
            String separator = "";
            for (Ambiguity ambiguity : ambiguous.ambiguities()) {
                out.append(separator).append("{\"node\":").append(ambiguity.node().map(String::valueOf).orElse("null"))
                    .append(",\"rule\":").append(quote(ambiguity.rule())).append(",\"start\":")
                    .append(ambiguity.start()).append(",\"end\":").append(ambiguity.end())
                    .append(",\"candidates\":").append(ambiguity.candidates()).append(",\"alternatives\":[");
                for (int at = 0; at < ambiguity.alternatives().size(); at++) {
                    out.append(at == 0 ? "" : ",").append(ambiguity.alternatives().get(at));
                }
                out.append("]}");
                separator = ",";
            }
            out.append(']');
        }

        /** Nested trees, written with an explicit stack so that deep trees need no deep recursion. */
        private void selected(Selected selected) {
            out.append("\"selected\",\"tree\":");
            List<Node> nodes = selected.forest().nodes();
            ArrayDeque<int[]> open = new ArrayDeque<>();
            int next = 0;
            open.push(start(nodes, selected.picks().get(next++)));
            while (!open.isEmpty()) {
                int[] frame = open.peek();
                List<Child> children = nodes.get(frame[0]).alternatives().get(frame[1]).children();
                if (frame[2] == children.size()) {
                    out.append("]}");
                    open.pop();
                    if (!open.isEmpty()) out.append('}');
                    continue;
                }
                Child child = children.get(frame[2]);
                out.append(frame[2]++ == 0 ? "" : ",").append("{\"capture\":")
                    .append(child.capture().map(Json::quote).orElse("null")).append(',');
                if (child instanceof NodeChild) {
                    out.append("\"tree\":");
                    open.push(start(nodes, selected.picks().get(next++)));
                } else if (child instanceof LiteralChild literal) {
                    span("literal", literal.text(), literal.start(), literal.end());
                } else if (child instanceof TokenChild token) {
                    span("token", token.name(), token.start(), token.end());
                }
            }
        }

        private int[] start(List<Node> nodes, Pick pick) {
            Node node = nodes.get(pick.node());
            Alternative alternative = node.alternatives().get(pick.alternative());
            out.append("{\"node\":").append(pick.node()).append(",\"kind\":").append(quote(node.kind()))
                .append(",\"rule\":").append(quote(node.rule())).append(",\"type\":")
                .append(node.type().map(Json::quote).orElse("null")).append(",\"start\":").append(node.start())
                .append(",\"end\":").append(node.end()).append(",\"alternative\":").append(pick.alternative())
                .append(",\"choice\":").append(alternative.choice()).append(",\"children\":[");
            return new int[] {pick.node(), pick.alternative(), 0};
        }

        private void span(String key, String value, int start, int end) {
            out.append('"').append(key).append("\":").append(quote(value)).append(",\"start\":").append(start)
                .append(",\"end\":").append(end).append('}');
        }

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
