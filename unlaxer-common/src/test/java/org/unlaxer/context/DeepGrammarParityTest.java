package org.unlaxer.context;

import static org.junit.Assert.*;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.Test;
import org.unlaxer.StringSource;
import org.unlaxer.parser.FirstSets;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.combinator.*;
import org.unlaxer.parser.elementary.WordParser;

/** Same graphs, input and resource offsets as Rust candidate_exclusion_depth. */
public class DeepGrammarParityTest {
    @Test(timeout = 180000)
    public void sharedDeepGraphsReachResourceFailureOnTwoMiBStack() throws Exception {
        for (String line : Files.readAllLines(Path.of("../conformance/deep-grammar/cases.tsv"))) {
            if (line.startsWith("#") || line.isBlank()) continue;
            String[] fields = line.split("\t");
            Parser parser = new WordParser("a");
            for (int i = 1; i < Integer.parseInt(fields[1]); i++) {
                parser = switch (fields[0]) {
                    case "optional" -> new Optional(parser);
                    case "choice" -> new Choice(parser, new WordParser("b"));
                    case "sequence" -> new Chain(parser);
                    case "nullable" -> new Chain(new Optional(new WordParser("x")), parser);
                    case "repeat" -> new Repeat(parser, 0, Integer.MAX_VALUE);
                    case "longest" -> new LongestChoice(parser, new WordParser("b"));
                    default -> throw new AssertionError(line);
                };
            }
            final Parser root = parser;
            for (var diagnostics : ParseOptions.Diagnostics.values()) {
                for (var memo : Memoization.values()) {
                    var failure = new AtomicReference<Throwable>();
                    Thread thread = new Thread(null, () -> {
                        try {
                            // Java's FIRST worklist must also remain stack-safe.
                            FirstSets.of(root);
                            try (var context = ParseContext.withOptions(
                                    StringSource.createRootSource(fields[2]),
                                    ParseOptions.withMemoization(memo).withDiagnostics(diagnostics))) {
                                var error = assertThrows(ParseLimitException.class, () -> root.parse(context));
                                assertEquals(ParseLimitException.CODE, error.code());
                                assertEquals(1024, error.limit());
                                assertEquals(Integer.parseInt(fields[3]), error.offset());
                            }
                        } catch (Throwable error) {
                            failure.set(error);
                        }
                    }, "deep-grammar-parity", 2 * 1024 * 1024);
                    thread.start();
                    thread.join();
                    if (failure.get() != null) throw new AssertionError(line + " " + diagnostics + " " + memo, failure.get());
                }
            }
        }
    }
}
