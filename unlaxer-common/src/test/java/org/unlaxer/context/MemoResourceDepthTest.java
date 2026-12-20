package org.unlaxer.context;

import static org.junit.Assert.*;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import org.junit.Test;
import org.unlaxer.StringSource;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;
import org.unlaxer.parser.combinator.LazyChain;
import org.unlaxer.parser.combinator.Optional;
import org.unlaxer.parser.combinator.PegLookahead;
import org.unlaxer.parser.elementary.EndOfSourceParser;
import org.unlaxer.parser.elementary.WordParser;

/** Shared independent resource outcomes; no parser-limit increase or retry bypass. */
public class MemoResourceDepthTest {
    private static Parser wrappers(Parser child, int depth) {
        for (int i = 0; i < depth; i++) child = new Optional(child);
        return child;
    }
    private static final class SafeRule extends LazyChain implements SafeSuccessMemoizable {
        private final Parsers children;
        SafeRule(boolean success) {
            children = new Parsers(wrappers(new WordParser("z"), 64),
                    success ? new EndOfSourceParser() : new PegLookahead(new EndOfSourceParser(), false));
        }
        @Override public Parsers getLazyParsers() { return children; }
    }
    @Test public void warmResultsNeverSkipResourceGuardsAndShallowerRetriesStillHit() throws Exception {
        // Explicit native stack headroom isolates the library's bounded parse depth.
        FutureTask<Void> task = new FutureTask<>(() -> { runCases(); return null; });
        new Thread(null, task, "memo-resource-depth", 2 * 1024 * 1024).start();
        task.get(60, TimeUnit.SECONDS);
    }
    private static void runCases() throws Exception {
        int observations = 0;
        for (String row : Files.readAllLines(Path.of("../conformance/memo-resource-depth/cases.tsv"))) {
            if (row.startsWith("#") || row.isBlank()) continue;
            String[] p = row.split("\t");
            boolean success = Boolean.parseBoolean(p[1]), resource = Boolean.parseBoolean(p[4]);
            int warmDepth = Integer.parseInt(p[2]), nextDepth = Integer.parseInt(p[3]);
            for (var memo : Memoization.values()) {
                for (var diagnostics : new ParseOptions.Diagnostics[]{ParseOptions.Diagnostics.DETAILED,
                        ParseOptions.Diagnostics.DETAILED_ON_FAILURE, ParseOptions.Diagnostics.AUTO}) {
                    SafeRule target = new SafeRule(success);
                    Parser warm = wrappers(target, warmDepth), retry = wrappers(target, nextDepth);
                    try (var context = ParseContext.withOptions(StringSource.createRootSource(""),
                            ParseOptions.withMemoization(memo).withDiagnostics(diagnostics))) {
                        context.getCurrent().setResetMatchedWithConsumed(false);
                        context.beginPreservingMatched(target);
                        assertEquals(p[0] + "/warm", success || warmDepth > 0, warm.parse(context).isSucceeded());
                        context.rollback(target);
                        assertEquals(0, context.position());
                        assertEquals(0, context.matchedPosition());
                        if (resource) {
                            var failure = assertThrows(p[0], ParseLimitException.class, () -> retry.parse(context));
                            assertSame(failure, assertThrows(ParseLimitException.class, () -> target.parse(context)));
                            assertEquals(ParseContext.MAX_PARSE_DEPTH, failure.limit());
                            assertEquals(0, failure.offset());
                        } else {
                            assertEquals(p[0], Boolean.parseBoolean(p[5]), retry.parse(context).isSucceeded());
                        }
                        long hits = memo == Memoization.OFF ? 0 : success ? context.getPackratMemoTable().successHits()
                                : context.getPackratMemoTable().failureHits();
                        assertEquals(p[0] + "/" + memo + "/" + diagnostics,
                                memo == Memoization.OFF ? 0 : Integer.parseInt(p[6]), hits);
                        assertEquals(0, context.position());
                        assertEquals(0, context.matchedPosition());
                    }
                    observations++;
                }
            }
        }
        assertEquals(72, observations);
    }

    private static final class Rule extends LazyChain implements SafeSuccessMemoizable {
        private final Parsers children;
        Rule(Parser... children) { this.children = new Parsers(children); }
        @Override public Parsers getLazyParsers() { return children; }
    }

    /** Warms {@code first} and {@code target}, then parses {@code retry}, the target inside wrappers. */
    private static boolean[] sweep(Memoization memo, ParseOptions.Diagnostics diagnostics,
            Parser first, Parser target, Parser retry) {
        try (var context = ParseContext.withOptions(StringSource.createRootSource(""),
                ParseOptions.withMemoization(memo).withDiagnostics(diagnostics))) {
            for (Parser warm : new Parser[]{first, target}) {
                context.begin(target);
                warm.parse(context);
                context.rollback(target);
            }
            boolean resource = false;
            try { retry.parse(context); }
            catch (ParseLimitException limit) { resource = true; }
            long hits = memo == Memoization.OFF ? 0 : context.getPackratMemoTable().successHits()
                    + context.getPackratMemoTable().failureHits();
            return new boolean[]{resource, hits > 0};
        }
    }

    /** Across the limit, memoization never changes whether a retry runs out of parse depth (#1188). */
    @Test public void deeperRetriesReuseResultsWithoutHidingTheDepthLimit() throws Exception {
        FutureTask<Void> task = new FutureTask<>(() -> { runSweep(); return null; });
        new Thread(null, task, "memo-depth-sweep", 8 * 1024 * 1024).start();
        task.get(120, TimeUnit.SECONDS);
    }
    private static void runSweep() {
        for (String name : new String[]{"plain", "excluded", "inherited", "sibling"}) {
            Parser deep = new Rule(wrappers(new WordParser("z"), 64));
            Parser first = name.equals("inherited") ? deep : new Rule(new EndOfSourceParser());
            Parser target = switch (name) {
                case "plain" -> deep;
                case "inherited" -> new Rule(deep);
                case "sibling" -> new Rule(wrappers(new WordParser("z"), 64), new Rule(new EndOfSourceParser()));
                default -> {
                    Parser chain = new WordParser("z");
                    for (int i = 0; i < 64; i++) chain = new org.unlaxer.parser.combinator.Chain(chain);
                    yield new Rule(new org.unlaxer.parser.combinator.Choice(chain, new EndOfSourceParser()));
                }
            };
            // One wrapper chain for the whole sweep: FIRST sets are analysed once per parser.
            Parser[] retries = new Parser[1024];
            retries[0] = target;
            for (int wrap = 1; wrap < retries.length; wrap++) retries[wrap] = new Optional(retries[wrap - 1]);
            for (var diagnostics : new ParseOptions.Diagnostics[]{ParseOptions.Diagnostics.DETAILED,
                    ParseOptions.Diagnostics.DETAILED_ON_FAILURE}) {
                int limited = 0, within = 0, deepestHit = 0;
                for (int wrap = 800; wrap < retries.length; wrap++) {
                    boolean[][] seen = new boolean[2][];
                    for (int on = 0; on < 2; on++) {
                        seen[on] = sweep(on == 0 ? Memoization.OFF : Memoization.SAFE_FAILURES,
                                diagnostics, first, target, retries[wrap]);
                    }
                    String at = name + "/" + diagnostics + "/" + wrap;
                    assertEquals(at, seen[0][0], seen[1][0]);
                    if (seen[0][0]) limited++; else within++;
                    if (!seen[0][0] && seen[1][1]) deepestHit = wrap;
                }
                assertTrue(name, limited > 0 && within > 0);
                assertTrue(name + "/" + diagnostics + "/" + deepestHit, deepestHit > 800);
            }
        }
    }

    // P ::= Q 'x' | W ;  W ::= Q 'y' ;  Q ::= '(' P ')' | '1' : W retries Q one level deeper.
    public static final class NestP extends org.unlaxer.parser.combinator.LazyChoice implements SafeSuccessMemoizable {
        @Override public Parsers getLazyParsers() {
            return new Parsers(new Rule(Parser.get(NestQ.class), new WordParser("x")), Parser.get(NestW.class));
        }
        @Override public java.util.Optional<org.unlaxer.RecursiveMode> getNotAstNodeSpecifier() { return java.util.Optional.empty(); }
    }
    public static final class NestW extends LazyChain implements SafeSuccessMemoizable {
        @Override public Parsers getLazyParsers() { return new Parsers(new Rule(Parser.get(NestQ.class)), new WordParser("y")); }
    }
    public static final class NestQ extends org.unlaxer.parser.combinator.LazyChoice implements SafeSuccessMemoizable {
        @Override public Parsers getLazyParsers() {
            return new Parsers(new Rule(new WordParser("("), Parser.get(NestP.class), new WordParser(")")), new WordParser("1"));
        }
        @Override public java.util.Optional<org.unlaxer.RecursiveMode> getNotAstNodeSpecifier() { return java.util.Optional.empty(); }
    }

    /** Work stays linear in the nesting, with and without a syntax error (#1188). */
    @Test public void nestedRetriesOneLevelDeeperDoNotMultiply() {
        int nesting = 40;
        for (boolean valid : new boolean[]{true, false}) {
            String source = "(".repeat(nesting) + (valid ? "1" : "?") + "y)".repeat(nesting) + "y";
            for (var diagnostics : new ParseOptions.Diagnostics[]{ParseOptions.Diagnostics.DETAILED,
                    ParseOptions.Diagnostics.DETAILED_ON_FAILURE}) {
                try (var context = ParseContext.withOptions(StringSource.createRootSource(source),
                        ParseOptions.withMemoization(Memoization.SAFE_FAILURES).withDiagnostics(diagnostics))) {
                    assertEquals(valid, Parser.get(NestP.class).parse(context).isSucceeded());
                    long hits = context.getPackratMemoTable().successHits() + context.getPackratMemoTable().failureHits();
                    // Refusing the deeper retry evaluates each level again for every level above it.
                    assertTrue(valid + "/" + diagnostics + "/" + hits, hits > 0 && hits <= 4L * (nesting + 1));
                    assertEquals(0, context.getPackratMemoTable().failureBudgetMisses());
                }
            }
        }
    }
}
