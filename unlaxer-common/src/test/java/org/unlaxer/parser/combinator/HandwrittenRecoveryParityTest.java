package org.unlaxer.parser.combinator;

import static org.junit.Assert.assertEquals;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.Test;
import org.unlaxer.Name;
import org.unlaxer.Parsed;
import org.unlaxer.StringSource;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.parser.posix.CharacterRecipeParityTest;

/**
 * #854: hand-built {@link SyncPointRecoveryParser}s (every public constructor, {@code withMessage}
 * and each {@link SyncPointRecoveryParser.Mode}) and both {@link RecoveryDiagnostic#from}
 * entries against {@code conformance/recovery-handwritten/cases.tsv}, which Rust's
 * {@code recovery_handwritten.rs} checks with {@code Expr::recover}. Columns: constructor, sync
 * tokens ({@code ,} separated, {@code -} for none), input, outcome ({@code consumed:matched},
 * {@code x}, or {@code invalid} when the token set is rejected), recoveries
 * ({@code start:end:message}). Run with {@code -DupdateHandwrittenRecovery=true} to rewrite.
 */
public class HandwrittenRecoveryParityTest {

    static final Path TABLE = Path.of("../conformance/recovery-handwritten/cases.tsv");

    static final String[] CONSTRUCTORS = {"default", "named", "sync", "before_sync", "skip", "message", "chain"};
    static final String[] TOKENS = {";", ";,}", "-", "", ";,;"};
    static final String[] INPUTS = {"ok", "x;tail", "😀x;tail", ";tail", "tail", "", "x}y;z", "x\\r\\n;tail", "oktail"};

    static String[] tokens(String text) {
        if (text.equals("-")) {
            return new String[0];
        }
        return text.split(",", -1);
    }

    static Parser build(String constructor, String[] tokens) {
        Parser child = new WordParser("ok");
        switch (constructor) {
            case "default":
                return new SyncPointRecoveryParser(child, tokens);
            case "named":
                return new SyncPointRecoveryParser(Name.of("recovered"), child, tokens);
            case "sync":
                return new SyncPointRecoveryParser(child, SyncPointRecoveryParser.Mode.SYNC, tokens);
            case "before_sync":
                return new SyncPointRecoveryParser(child, SyncPointRecoveryParser.Mode.BEFORE_SYNC, tokens);
            case "skip":
                return new SyncPointRecoveryParser(child, SyncPointRecoveryParser.Mode.SKIP, tokens);
            case "message":
                return SyncPointRecoveryParser.withMessage(child, "custom", tokens);
            case "chain":
                return new Chain(new SyncPointRecoveryParser(child, tokens), new WordParser("tail"));
            default:
                throw new IllegalArgumentException(constructor);
        }
    }

    static String render(List<RecoveryDiagnostic> recoveries) {
        List<String> parts = new ArrayList<>();
        for (RecoveryDiagnostic recovery : recoveries) {
            parts.add(recovery.start() + ":" + recovery.end() + ":" + recovery.message());
        }
        return parts.isEmpty() ? "-" : String.join(",", parts);
    }

    static List<String> measure() {
        List<String> rows = new ArrayList<>();
        rows.add("# constructor\ttokens\tinput\toutcome\trecoveries");
        for (String constructor : CONSTRUCTORS) {
            for (String tokenText : TOKENS) {
                for (String input : INPUTS) {
                    String prefix = constructor + "\t" + tokenText + "\t" + input + "\t";
                    Parser parser;
                    try {
                        parser = build(constructor, tokens(tokenText));
                    } catch (IllegalArgumentException rejected) {
                        rows.add(prefix + "invalid\t-");
                        continue;
                    }
                    try (ParseContext context = new ParseContext(
                            StringSource.createRootSource(CharacterRecipeParityTest.unescape(input)))) {
                        Parsed parsed = parser.parse(context);
                        if (parsed.isFailed()) {
                            rows.add(prefix + "x\t" + render(RecoveryDiagnostic.from(context)));
                            continue;
                        }
                        List<RecoveryDiagnostic> fromContext = RecoveryDiagnostic.from(context);
                        assertEquals(prefix, fromContext, RecoveryDiagnostic.from(parsed.getRootToken()));
                        rows.add(prefix + context.position() + ":" + context.getMatchedPosition().value() + "\t"
                            + render(fromContext));
                    }
                }
            }
        }
        return rows;
    }

    @Test
    public void handwrittenRecoveryMatchesTheSharedTable() throws Exception {
        List<String> measured = measure();
        if (Boolean.getBoolean("updateHandwrittenRecovery")) {
            Files.createDirectories(TABLE.getParent());
            Files.write(TABLE, measured, StandardCharsets.UTF_8);
        }
        assertEquals(String.join("\n", Files.readAllLines(TABLE, StandardCharsets.UTF_8)), String.join("\n", measured));
    }
}
