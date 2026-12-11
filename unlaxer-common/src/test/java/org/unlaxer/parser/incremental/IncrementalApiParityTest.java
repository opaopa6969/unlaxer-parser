package org.unlaxer.parser.incremental;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;
import org.unlaxer.source.DocumentSnapshot;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;

/**
 * #854: the public operations and result types of {@link SnapshotParseCache} ({@code Revisions},
 * {@code Stats}) and {@link IncrementalParseCache} ({@code CachedChunk}, {@code CacheStats},
 * {@code splitIntoChunks}) against {@code conformance/incremental-api/cases.tsv}, which Rust's
 * {@code incremental_api.rs} checks with {@code unlaxer_runtime::incremental}. A row is a cache
 * kind, its limits and a script of operations ({@code |} separated, fields {@code ,} separated);
 * the result lists each operation's answer and the statistics after it. Run with
 * {@code -DupdateIncrementalApi=true} to rewrite the table from Java.
 */
public class IncrementalApiParityTest {

    static final Path TABLE = Path.of("../conformance/incremental-api/cases.tsv");

    static final String[][] SCRIPTS = {
        {"snapshot", "2", "100", "p,a,1,ab,r|g,a,1,ab,r|g,a,2,ab,r|g,a,1,ab,s|p,b,1,😀x,r|p,c,1,cd,r|g,a,1,ab,r|g,c,1,cd,r"},
        {"snapshot", "3", "5", "p,a,1,abc,r|p,b,1,de,r|p,c,1,f,r|g,a,1,abc,r|p,d,1,toolong,r|g,b,1,de,r"},
        {"snapshot", "0", "100", "p,a,1,ab,r|g,a,1,ab,r"},
        {"snapshot", "4", "100", "p,a,1,ab,r|p,a,2,abc,r|p,b,1,x,r|i,a|g,a,1,ab,r|all|g,b,1,x,r|p,b,1,x,r|clear|g,b,1,x,r"},
        {"snapshot", "2", "4", "p,a,1,😀😀,r|p,a,1,😀😀,r|p,b,1,\\r\\n,r|g,a,1,😀😀,r|g,b,1,\\r\\n,r"},
        {"chunk", "2", "100", "p,ab,0|g,ab|g,cd|p,cd,1|p,ef,2|has,ab|has,cd|g,ef|clear|g,ef|has,ef"},
        {"chunk", "3", "4", "p,abc,0|p,de,1|p,abcde,2|has,abc|has,de|g,de|g,abc"},
        {"chunk", "0", "10", "p,a,0|has,a|g,a"},
        {"chunk", "4", "100", "p,😀;,0|p,x\\r\\n,1|p,😀;,2|g,😀;|has,x\\r\\n"},
    };

    static final String[][] SPLITS = {
        {"a;b;c", ";"}, {"x\\ny\\n", "\\n"}, {"a;;b", ";"}, {"", ";"}, {"abc", "-"}, {"a\\r\\nb\\r\\n", "\\n"},
        {"😀;😀", ";"}, {"a}b;c", "};"}, {"'a;b';c", ";"}, {"\"a\\\\\";b\";c", ";"}, {"a😀b", "😀"}, {"a;b", "ab"},
    };

    static String escape(String text) {
        return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\r", "\\r").replace("\n", "\\n");
    }

    static String run(String kind, int maxEntries, long maxUnits, String script) {
        List<String> answers = new ArrayList<>();
        SnapshotParseCache<String> snapshots = new SnapshotParseCache<>(maxEntries, maxUnits, value -> value);
        IncrementalParseCache chunks = new IncrementalParseCache(maxEntries, maxUnits);
        for (String operation : script.split("\\|", -1)) {
            String[] field = operation.split(",", -1);
            String answer;
            if (kind.equals("snapshot")) {
                switch (field[0]) {
                    case "p" -> {
                        snapshots.put(snapshot(field), new SnapshotParseCache.Revisions(field[4], "p", "s"), field[3]);
                        answer = "put";
                    }
                    case "g" -> {
                        String found = snapshots.get(snapshot(field), new SnapshotParseCache.Revisions(field[4], "p", "s"));
                        answer = found == null ? "miss" : "hit";
                    }
                    case "i" -> {
                        snapshots.invalidate(field[1]);
                        answer = "invalidated";
                    }
                    case "all" -> {
                        snapshots.invalidateAll();
                        answer = "invalidated";
                    }
                    case "clear" -> {
                        snapshots.clear();
                        answer = "cleared";
                    }
                    default -> throw new IllegalArgumentException(operation);
                }
                SnapshotParseCache.Stats stats = snapshots.stats();
                answers.add(answer + "/" + stats.entries() + "/" + stats.sourceUtf16Units() + "/" + stats.hits() + "/"
                    + stats.misses());
            } else {
                switch (field[0]) {
                    case "p" -> {
                        chunks.put(CharacterRecipeParityTest.unescape(field[1]), null, Integer.parseInt(field[2]));
                        answer = "put";
                    }
                    case "g" -> {
                        int hits = chunks.stats().hits();
                        chunks.getCached(CharacterRecipeParityTest.unescape(field[1]));
                        answer = chunks.stats().hits() > hits ? "hit" : "miss";
                    }
                    case "has" -> answer = String.valueOf(chunks.isCached(CharacterRecipeParityTest.unescape(field[1])));
                    case "clear" -> {
                        chunks.clear();
                        answer = "cleared";
                    }
                    default -> throw new IllegalArgumentException(operation);
                }
                IncrementalParseCache.CacheStats stats = chunks.stats();
                answers.add(answer + "/" + stats.entries() + "/" + chunks.size() + "/" + stats.hits() + "/"
                    + stats.misses());
            }
        }
        return String.join(" ", answers);
    }

    static DocumentSnapshot snapshot(String[] field) {
        return new DocumentSnapshot(field[1], Long.parseLong(field[2]), CharacterRecipeParityTest.unescape(field[3]));
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# kind\tmaxEntries\tmaxUtf16Units\tscript\tanswers (answer/entries/units-or-size/hits/misses)");
        for (String[] script : SCRIPTS) {
            rows.add(String.join("\t", script) + "\t"
                + run(script[0], Integer.parseInt(script[1]), Long.parseLong(script[2]), script[3]));
        }
        IncrementalParseCache chunks = new IncrementalParseCache();
        for (String[] split : SPLITS) {
            String source = CharacterRecipeParityTest.unescape(split[0]);
            String[] delimiters = split[1].equals("-") ? new String[0]
                : CharacterRecipeParityTest.unescape(split[1]).codePoints()
                    .mapToObj(Character::toString).toArray(String[]::new);
            List<String> parts = new ArrayList<>();
            for (String chunk : chunks.splitIntoChunks(source, delimiters)) {
                parts.add(escape(chunk));
            }
            rows.add("split\t-\t-\t" + split[0] + "\t" + split[1] + "\t" + (parts.isEmpty() ? "-" : String.join("¦", parts)));
        }
        return rows;
    }

    @Test
    public void incrementalApiMatchesTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateIncrementalApi")) {
            Files.createDirectories(TABLE.getParent());
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }
}
