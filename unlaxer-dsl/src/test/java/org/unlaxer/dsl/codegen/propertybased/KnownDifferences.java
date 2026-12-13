package org.unlaxer.dsl.codegen.propertybased;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * Explicitly excluded, already-tracked differences (#705). Every entry names an issue and a
 * reason; nothing is excluded silently. The test prints how many findings each entry excluded
 * and fails when an entry excluded nothing, so a fixed or drifted difference cannot linger.
 */
final class KnownDifferences {
    /**
     * {@code condition} is a named, numeric check on the finding that a regular expression cannot
     * express. Supported: {@code java-syntax-offset-after-rust} — both {@code diag} values are
     * {@code syntax} failures and the Java offset is greater than the Rust offset (#706);
     * {@code java-stack-starts-after-rust} — see {@link #javaStackStartsAfterRust(String)} (#706);
     * {@code classic-syntax-offset-after-ubnfc} — the same shape as the first, for the
     * {@code classic=... ubnfc=...} detail of an ubnfc {@code diag} finding (#1056).
     */
    record Entry(String id, Pattern kind, Pattern grammar, Pattern detail, String condition,
            java.util.Set<UbnfcOracle.Backend> backends) {
        Entry(String id, Pattern kind, Pattern grammar, Pattern detail, String condition) {
            this(id, kind, grammar, detail, condition, java.util.Set.of());
        }

        /** The usage key of one backend (#1156); the entry's own id for frontend and Classic entries. */
        String key(UbnfcOracle.Backend backend) {
            return backend == null ? id : id + " [" + backend.kind + "]";
        }
    }

    private static final Pattern DIAG = Pattern.compile("^java=(\\{[^}]*\\}) rust=(\\{[^}]*\\})$");
    private static final Pattern UBNFC_DIAG = Pattern.compile("^classic=(\\{[^}]*\\}) ubnfc=(\\{[^}]*\\})$");
    private static final Pattern STACK = Pattern.compile("^java=\"([^\"]*)\" rust=\"([^\"]*)\"(?: |$)");
    private static final java.util.Set<String> CONDITIONS =
            java.util.Set.of("java-syntax-offset-after-rust", "java-stack-starts-after-rust", "classic-syntax-offset-after-ubnfc");

    private final List<Entry> entries;
    private final Map<String, Integer> used = new LinkedHashMap<>();

    private KnownDifferences(List<Entry> entries) {
        this.entries = entries;
        for (Entry e : entries) {
            if (e.backends().isEmpty()) used.put(e.id(), 0);
            for (var b : e.backends()) used.put(e.key(b), 0);
        }
    }

    /** The given entries, for tests. */
    static KnownDifferences of(List<Entry> entries) {
        return new KnownDifferences(entries);
    }

    static KnownDifferences load(Path repo) throws Exception {
        return load(repo, null);
    }

    /** Classic Java / Rust allowlist; empty by policy (docs/parity-ledger.md scope notes). */
    static final String FILE = "spec-corpus/property-based/known-differences.json";
    /** ubnfc oracle allowlist (#1056); loaded only when the ubnfc oracle runs. */
    static final String UBNFC_FILE = "spec-corpus/property-based/ubnfc-known-differences.json";

    /**
     * Loads {@value #FILE}, and {@value #UBNFC_FILE} when {@code ubnfc} is not null (#1056). An
     * entry of the ubnfc file names either an {@code issue} or an intentional ubnfc decision
     * ({@code "decision": "D-NNN"}), which must appear in a reason of an {@code intentional} entry
     * of the pinned ubnfc's {@code fixtures/classic/differences.json}. An entry about driver
     * observations ({@code ubnfc-rust:} / {@code ubnfc-java:} kinds) lists the backends that show it
     * in {@code backends} (#1156); it is checked, and must exclude a finding, per enabled backend.
     */
    static KnownDifferences load(Path repo, UbnfcOracle ubnfc) throws Exception {
        var list = new ArrayList<Entry>();
        if (Boolean.getBoolean("pbt.ignoreKnown")) return new KnownDifferences(list); // report everything
        list.addAll(entries(repo.resolve(FILE), false, null));
        if (ubnfc != null)
            for (Entry e : entries(repo.resolve(UBNFC_FILE), true, ubnfc.decisions())) {
                // An observation entry applies to (and must be used by) each enabled backend it names (#1156).
                if (e.backends().isEmpty()) list.add(e);
                else {
                    var enabled = java.util.EnumSet.noneOf(UbnfcOracle.Backend.class);
                    for (var b : e.backends()) if (ubnfc.backends.contains(b)) enabled.add(b);
                    if (!enabled.isEmpty()) list.add(new Entry(e.id(), e.kind(), e.grammar(), e.detail(), e.condition(), enabled));
                }
            }
        return new KnownDifferences(list);
    }

    /**
     * Parses one allowlist. {@code decisions} (D-NNN → differences.json keys) checks the
     * {@code decision} of ubnfc entries; null only validates the shape.
     */
    static List<Entry> entries(Path file, boolean ubnfc, Map<String, List<String>> decisions) throws Exception {
        var list = new ArrayList<Entry>();
        for (var element : JsonParser.parseString(Files.readString(file)).getAsJsonArray()) {
            var o = element.getAsJsonObject();
            String tracking = o.has("issue") ? o.get("issue").getAsString() : null;
            if (o.has("decision")) {
                String decision = o.get("decision").getAsString();
                if (!ubnfc || tracking != null || !decision.matches("D-\\d{3}"))
                    throw new IllegalStateException("decision is one D-NNN of ubnfc, instead of an issue, in " + UBNFC_FILE + ": " + o);
                if (decisions != null && !decisions.containsKey(decision))
                    throw new IllegalStateException(decision + " is not an intentional difference in the pinned ubnfc"
                            + " fixtures/classic/differences.json: " + o);
                tracking = "ubnfc " + decision;
            }
            if (tracking == null || !o.has("reason")) throw new IllegalStateException("known difference needs issue (or decision) and reason: " + o);
            String condition = o.has("condition") ? o.get("condition").getAsString() : null;
            if (condition != null && !CONDITIONS.contains(condition))
                throw new IllegalStateException("unknown condition " + condition);
            Pattern kind = Pattern.compile(o.get("kind").getAsString());
            if (ubnfc != kind.pattern().startsWith("ubnfc"))
                throw new IllegalStateException(file.getFileName() + ": kind must " + (ubnfc ? "" : "not ") + "start with ubnfc: " + o);
            var backends = java.util.EnumSet.noneOf(UbnfcOracle.Backend.class);
            if (o.has("backends"))
                for (var name : o.getAsJsonArray("backends")) {
                    var b = java.util.Arrays.stream(UbnfcOracle.Backend.values())
                            .filter(v -> v.name().equalsIgnoreCase(name.getAsString())).findFirst()
                            .orElseThrow(() -> new IllegalStateException("unknown backend " + name + ": " + o));
                    // The kind names each listed backend, as ubnfc-rust:... or ubnfc-(rust|java):...
                    if (!kind.pattern().startsWith("ubnfc-") || !kind.pattern().contains(b.name().toLowerCase(java.util.Locale.ROOT)))
                        throw new IllegalStateException("kind does not name backend " + b.kind + ": " + o);
                    backends.add(b);
                }
            // Driver observation kinds name their backends; frontend kinds (ubnfc:) do not.
            boolean observation = ubnfc && !kind.pattern().startsWith("ubnfc:");
            if (observation == backends.isEmpty())
                throw new IllegalStateException(observation ? "an ubnfc observation entry needs backends: " + o
                        : "backends only belong to ubnfc observation entries: " + o);
            list.add(new Entry(o.get("id").getAsString() + " (" + tracking + ")", kind,
                    o.has("grammar") ? Pattern.compile(o.get("grammar").getAsString()) : null,
                    o.has("detail") ? Pattern.compile(o.get("detail").getAsString()) : null,
                    condition, backends));
        }
        return list;
    }

    /** The excluding entry's label, or null when the finding is new. Counts every match. */
    String match(ParityHarness.Finding finding, ParityHarness.Case c) {
        UbnfcOracle.Backend backend = java.util.Arrays.stream(UbnfcOracle.Backend.values())
                .filter(b -> finding.kind().startsWith(b.kind + ":")).findFirst().orElse(null);
        for (Entry e : entries)
            if ((e.backends().isEmpty() || e.backends().contains(backend))
                    && e.kind().matcher(finding.kind()).matches()
                    && (e.grammar() == null || e.grammar().matcher(c.grammar()).find())
                    && (e.detail() == null || e.detail().matcher(String.valueOf(finding.detail())).find())
                    && (e.condition() == null || condition(e.condition(), finding.detail()))) {
                String key = e.backends().isEmpty() ? e.id() : e.key(backend);
                used.merge(key, 1, Integer::sum);
                return key;
            }
        return null;
    }

    private static boolean condition(String name, String detail) {
        return switch (name) {
            case "java-stack-starts-after-rust" -> javaStackStartsAfterRust(detail);
            case "classic-syntax-offset-after-ubnfc" -> syntaxOffsetAfter(UBNFC_DIAG, detail);
            default -> javaSyntaxOffsetAfterRust(detail);
        };
    }

    /**
     * A {@code java-rust:stack} finding (#703) of the #706 shape: both stacks explain the same
     * failure offset with the same omitted count, agree on a common outer prefix, and after it
     * every Java frame starts later than the Rust frame of the same rule at the same depth, or,
     * where Rust has no frame, later than Rust's innermost frame. Rust has no frame that Java
     * lacks. A positive LOOKAHEAD that advanced the matched cursor shifts Java's starts (and the
     * reach measured from them) forward; any other difference, such as a different offset, a
     * different rule or an earlier Java start, is a new finding.
     */
    static boolean javaStackStartsAfterRust(String detail) {
        var m = STACK.matcher(String.valueOf(detail));
        if (!m.find()) return false;
        String[] java = m.group(1).split("\\|", -1), rust = m.group(2).split("\\|", -1);
        if (java.length != 3 || rust.length != 3 || !java[0].equals(rust[0]) || !java[1].equals(rust[1])) return false;
        String[] jf = java[2].split(">"), rf = rust[2].isEmpty() ? new String[0] : rust[2].split(">");
        if (rf.length > jf.length) return false;
        int common = 0;
        while (common < rf.length && rf[common].equals(jf[common])) common++;
        if (common == jf.length) return false; // identical stacks are no finding
        int previous = rf.length == 0 ? -1 : start(rf[rf.length - 1]);
        for (int i = common; i < jf.length; i++) {
            if (i < rf.length) {
                if (!rule(jf[i]).equals(rule(rf[i])) || start(jf[i]) <= start(rf[i])) return false;
            } else if (start(jf[i]) <= previous) {
                return false;
            }
        }
        return true;
    }

    private static String rule(String frame) {
        return frame.substring(0, frame.lastIndexOf('@'));
    }

    private static int start(String frame) {
        return Integer.parseInt(frame.substring(frame.lastIndexOf('@') + 1));
    }

    static boolean javaSyntaxOffsetAfterRust(String detail) {
        return syntaxOffsetAfter(DIAG, detail);
    }

    /** {@code classic=... ubnfc=...}: both {@code syntax}, the Classic offset after the ubnfc one (#1056). */
    static boolean classicSyntaxOffsetAfterUbnfc(String detail) {
        return syntaxOffsetAfter(UBNFC_DIAG, detail);
    }

    /** Both diagnostics of {@code detail} are {@code syntax} failures and the first offset is greater. */
    private static boolean syntaxOffsetAfter(Pattern shape, String detail) {
        var m = shape.matcher(String.valueOf(detail));
        if (!m.matches()) return false;
        JsonObject first = JsonParser.parseString(m.group(1)).getAsJsonObject();
        JsonObject second = JsonParser.parseString(m.group(2)).getAsJsonObject();
        return "syntax".equals(first.get("kind").getAsString())
                && "syntax".equals(second.get("kind").getAsString())
                && first.get("offset").getAsInt() > second.get("offset").getAsInt();
    }

    /** Entries that excluded nothing in this run (stale or too narrow). */
    List<String> unused() {
        return used.entrySet().stream().filter(e -> e.getValue() == 0).map(Map.Entry::getKey).toList();
    }
}
