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
    private record Entry(String id, Pattern kind, Pattern grammar, Pattern detail, String condition) {}

    private static final Pattern DIAG = Pattern.compile("^java=(\\{[^}]*\\}) rust=(\\{[^}]*\\})$");
    private static final Pattern UBNFC_DIAG = Pattern.compile("^classic=(\\{[^}]*\\}) ubnfc=(\\{[^}]*\\})$");
    private static final Pattern STACK = Pattern.compile("^java=\"([^\"]*)\" rust=\"([^\"]*)\"(?: |$)");
    private static final java.util.Set<String> CONDITIONS =
            java.util.Set.of("java-syntax-offset-after-rust", "java-stack-starts-after-rust", "classic-syntax-offset-after-ubnfc");

    private final List<Entry> entries;
    private final Map<String, Integer> used = new LinkedHashMap<>();

    private KnownDifferences(List<Entry> entries) {
        this.entries = entries;
        for (Entry e : entries) used.put(e.id(), 0);
    }

    static KnownDifferences load(Path repo) throws Exception {
        return load(repo, null);
    }

    /**
     * Entries with {@code "oracle": "ubnfc"} (#1056) are loaded only when the ubnfc oracle runs, so
     * they are never reported as unused without it. Instead of an {@code issue} they may name an
     * intentional ubnfc decision ({@code "decision": "D-NNN"}), which must appear in a reason of an
     * {@code intentional} entry of the pinned ubnfc's {@code fixtures/classic/differences.json}.
     */
    static KnownDifferences load(Path repo, UbnfcOracle ubnfc) throws Exception {
        var list = new ArrayList<Entry>();
        if (Boolean.getBoolean("pbt.ignoreKnown")) return new KnownDifferences(list); // report everything
        var file = repo.resolve("spec-corpus/property-based/known-differences.json");
        Map<String, List<String>> decisions = null;
        for (var element : JsonParser.parseString(Files.readString(file)).getAsJsonArray()) {
            var o = element.getAsJsonObject();
            String oracle = o.has("oracle") ? o.get("oracle").getAsString() : null;
            if (oracle != null && !oracle.equals("ubnfc")) throw new IllegalStateException("unknown oracle " + oracle);
            String tracking = o.has("issue") ? o.get("issue").getAsString() : null;
            if (o.has("decision")) {
                if (!"ubnfc".equals(oracle)) throw new IllegalStateException("decision needs \"oracle\": \"ubnfc\": " + o);
                tracking = "ubnfc " + o.get("decision").getAsString();
            }
            if (tracking == null || !o.has("reason")) throw new IllegalStateException("known difference needs issue (or decision) and reason: " + o);
            if (oracle != null && ubnfc == null) continue;
            if (o.has("decision")) {
                if (decisions == null) decisions = ubnfc.decisions();
                String decision = o.get("decision").getAsString();
                if (!decisions.containsKey(decision))
                    throw new IllegalStateException(decision + " is not an intentional difference of ubnfc " + ubnfc.commit
                            + " (fixtures/classic/differences.json): " + o);
            }
            String condition = o.has("condition") ? o.get("condition").getAsString() : null;
            if (condition != null && !CONDITIONS.contains(condition))
                throw new IllegalStateException("unknown condition " + condition);
            list.add(new Entry(o.get("id").getAsString() + " (" + tracking + ")",
                    Pattern.compile(o.get("kind").getAsString()),
                    o.has("grammar") ? Pattern.compile(o.get("grammar").getAsString()) : null,
                    o.has("detail") ? Pattern.compile(o.get("detail").getAsString()) : null,
                    condition));
        }
        return new KnownDifferences(list);
    }

    /** The excluding entry's label, or null when the finding is new. Counts every match. */
    String match(ParityHarness.Finding finding, ParityHarness.Case c) {
        for (Entry e : entries)
            if (e.kind().matcher(finding.kind()).matches()
                    && (e.grammar() == null || e.grammar().matcher(c.grammar()).find())
                    && (e.detail() == null || e.detail().matcher(String.valueOf(finding.detail())).find())
                    && (e.condition() == null || condition(e.condition(), finding.detail()))) {
                used.merge(e.id(), 1, Integer::sum);
                return e.id();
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
