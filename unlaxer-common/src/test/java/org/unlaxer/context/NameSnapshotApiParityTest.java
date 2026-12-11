package org.unlaxer.context;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.TreeMap;
import java.util.function.Supplier;
import org.junit.Test;
import org.unlaxer.StringSource;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;

/**
 * #854: the public validation, binding and context entries of {@link NameSnapshot} against
 * {@code conformance/name-snapshot-api/cases.tsv}, which Rust's {@code name_snapshot_api.rs}
 * checks with {@code unlaxer_runtime::names}. Columns: operation, argument, result ({@code ok},
 * the value, or {@code !} and the rejection message). Run with
 * {@code -DupdateNameSnapshotApi=true} to rewrite the table from Java.
 */
public class NameSnapshotApiParityTest {

    static final Path TABLE = Path.of("../conformance/name-snapshot-api/cases.tsv");

    static final String LONG_128 = "a" + "b".repeat(127);
    static final String LONG_129 = LONG_128 + "c";
    static final String EMOJI_256 = "😀".repeat(256);

    static final String[] IDS = {"a", "A1_./-", "", "1a", "_a", "a b", "a😀", "a:b", "é", LONG_128, LONG_129};
    static final String[] VERSIONS = {"1", "v1.0", "~!", "", " ", "a b", "é", "\\t", LONG_128, LONG_129};
    static final String[] NAMES = {"x", "", " x", "a b", "\\u007f", "\\u009f", "\\u00a0", "😀", "Ab_1", EMOJI_256,
        EMOJI_256 + "x", "\\r\\n"};

    /** Names as {@code T:name} or {@code V:name}, comma separated. */
    static Map<String, NameSnapshot.Kind> names(String text) {
        Map<String, NameSnapshot.Kind> names = new LinkedHashMap<>();
        if (text.isEmpty()) {
            return names;
        }
        for (String entry : text.split(",", -1)) {
            NameSnapshot.Kind kind = entry.startsWith("T:") ? NameSnapshot.Kind.TYPE : NameSnapshot.Kind.VALUE;
            names.put(CharacterRecipeParityTest.unescape(entry.substring(2)), kind);
        }
        return names;
    }

    /** Snapshots as {@code id@version=names}, semicolon separated; {@code many:N} is N snapshots. */
    static List<NameSnapshot> snapshots(String text) {
        List<NameSnapshot> snapshots = new ArrayList<>();
        if (text.startsWith("many:")) {
            int count = Integer.parseInt(text.substring(5));
            for (int index = 0; index < count; index++) {
                snapshots.add(new NameSnapshot("s" + index, "1", Map.of()));
            }
            return snapshots;
        }
        for (String snapshot : text.split(";", -1)) {
            int at = snapshot.indexOf('@');
            int equals = snapshot.indexOf('=');
            snapshots.add(new NameSnapshot(snapshot.substring(0, at), snapshot.substring(at + 1, equals),
                names(snapshot.substring(equals + 1))));
        }
        return snapshots;
    }

    /** Bindings as {@code key=v1,v2}, semicolon separated. */
    static Map<String, List<String>> bindings(String text) {
        Map<String, List<String>> bindings = new LinkedHashMap<>();
        for (String binding : text.split(";", -1)) {
            int equals = binding.indexOf('=');
            String values = binding.substring(equals + 1);
            List<String> list = new ArrayList<>();
            if (false == values.isEmpty()) {
                for (String value : values.split(",", -1)) {
                    list.add(CharacterRecipeParityTest.unescape(value));
                }
            }
            bindings.put(binding.substring(0, equals), list);
        }
        return bindings;
    }

    static String render(Map<String, List<String>> bindings) {
        List<String> parts = new ArrayList<>();
        for (Map.Entry<String, List<String>> binding : new TreeMap<>(bindings).entrySet()) {
            parts.add(binding.getKey() + "=" + String.join(",", binding.getValue()));
        }
        return String.join(";", parts);
    }

    static String render(NameSnapshot snapshot) {
        List<String> parts = new ArrayList<>();
        for (Map.Entry<String, NameSnapshot.Kind> name : new TreeMap<>(snapshot.names()).entrySet()) {
            parts.add((name.getValue() == NameSnapshot.Kind.TYPE ? "T:" : "V:") + name.getKey());
        }
        return snapshot.id() + "@" + snapshot.version() + "=" + String.join(",", parts);
    }

    static String run(Supplier<String> operation) {
        try {
            return operation.get();
        } catch (IllegalArgumentException rejected) {
            return "!" + rejected.getMessage();
        }
    }

    static String escape(String text) {
        return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\r", "\\r").replace("\n", "\\n");
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# operation\targument\tresult");
        for (String id : IDS) {
            rows.add("id\t" + id + "\t" + run(() -> {
                NameSnapshot.validateId(CharacterRecipeParityTest.unescape(id));
                return "ok";
            }));
            rows.add("prefix\t" + id + "\t" + run(() -> NameSnapshot.bindingPrefix(CharacterRecipeParityTest.unescape(id))));
        }
        for (String version : VERSIONS) {
            rows.add("version\t" + version + "\t" + run(() -> {
                NameSnapshot.validateVersion(CharacterRecipeParityTest.unescape(version));
                return "ok";
            }));
        }
        for (String name : NAMES) {
            rows.add("name\t" + name + "\t" + run(() -> {
                NameSnapshot.validateName(CharacterRecipeParityTest.unescape(name));
                return "ok";
            }));
        }
        String[] snapshotCases = {"a@1=T:Int,V:x", "a@1=", "a@1=V:😀,T:Z,V:a", "1a@1=T:x", "a@ =T:x", "a@1=T:a b",
            "a@1=T:x;b@2=V:x", "a@1=T:x;a@2=V:y", "many:64", "many:65"};
        for (String snapshots : snapshotCases) {
            rows.add("bindings\t" + snapshots + "\t" + run(() -> escape(render(NameSnapshot.bindingsOf(snapshots(snapshots))))));
        }
        String[] contextCases = {
            "ubnf.name.a.version=1;ubnf.name.a.type=Int,Str;ubnf.name.a.value=x",
            "ubnf.name.a.version=1",
            "ubnf.name.b.version=1",
            "ubnf.name.a.version=1,2",
            "ubnf.name.a.type=Int",
            "ubnf.name.a.version=1;ubnf.name.a.type=x;ubnf.name.a.value=x",
            "ubnf.name.a.version=1;ubnf.name.a.type=x,x",
            "ubnf.name.a.version= ;ubnf.name.a.type=x",
            "ubnf.name.a.version=1;ubnf.name.a.value=a b",
            "ubnf.name.a.version=1;ubnf.name.a.value=😀,\\r\\n"};
        for (String bindings : contextCases) {
            rows.add("context\t" + bindings + "\t" + run(() -> {
                try (ParseContext context = ParseContext.withBindings(StringSource.createRootSource(""),
                        bindings(bindings), ParseOptions.DEFAULT)) {
                    Optional<NameSnapshot> snapshot = NameSnapshot.fromContext(context, "a");
                    return snapshot.map(found -> escape(render(found))).orElse("-");
                }
            }));
        }
        return rows;
    }

    @Test
    public void javaNameSnapshotApiMatchesTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateNameSnapshotApi")) {
            Files.createDirectories(TABLE.getParent());
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }
}
