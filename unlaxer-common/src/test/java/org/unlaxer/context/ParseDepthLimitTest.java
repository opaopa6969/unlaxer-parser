package org.unlaxer.context;

import static org.junit.Assert.*;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.Test;
import org.unlaxer.*;
import org.unlaxer.listener.OutputLevel;
import org.unlaxer.listener.TransactionListener;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;
import org.unlaxer.parser.combinator.Chain;
import org.unlaxer.parser.combinator.LazyChoice;
import org.unlaxer.parser.combinator.Not;
import org.unlaxer.parser.elementary.WordParser;

public class ParseDepthLimitTest {
    private static final class State implements TransactionalState {
        int value = 19;
        public Runnable checkpoint() { int saved = value; return () -> value = saved; }
    }
    private static final class Recursive extends LazyChoice {
        final State state;
        Recursive(State state) { this.state = state; }
        public Parsers getLazyParsers() {
            var step = new WordParser("a") {
                @Override public Token getToken(ParseContext context, TokenKind kind, boolean invert) {
                    state.value++;
                    context.choose(Recursive.this, this);
                    return super.getToken(context, kind, invert);
                }
            };
            return Parsers.of(new Chain(step, this), new WordParser("x"));
        }
    }

    @Test public void resourceAbortClosesOwnedStateAndSelectionsWithoutASecondFailure() {
        for (var diagnostics : new ParseOptions.Diagnostics[]{ParseOptions.Diagnostics.DETAILED,
                ParseOptions.Diagnostics.DETAILED_ON_FAILURE}) {
            for (var memo : Memoization.values()) {
                State state = new State();
                Recursive parser = new Recursive(state);
                Parser previous = new WordParser("previous");
                AtomicInteger closed = new AtomicInteger();
                ParseContext context = ParseContext.withOptions(StringSource.createRootSource("a".repeat(10_000) + "x"),
                    ParseOptions.withMemoization(memo).withDiagnostics(diagnostics));
                context.choose(parser, previous);
                context.registerTransactionalState(state);
                context.addTransactionListener(Name.of("close"), new TransactionListener() {
                    public void setLevel(OutputLevel level) {}
                    public void onOpen(ParseContext ctx) {}
                    public void onBegin(ParseContext ctx, Parser owner) {}
                    public void onClose(ParseContext ctx) {
                        closed.incrementAndGet();
                        assertEquals(19, state.value);
                        assertSame(previous, ctx.chosenParserByChoice.get(parser));
                        assertEquals(1, ctx.getTokenStack().size());
                    }
                });
                ParseLimitException failure;
                try (context) {
                    failure = assertThrows(ParseLimitException.class, () -> parser.parse(context));
                    assertEquals(ParseLimitException.CODE, failure.code());
                    assertEquals(ParseContext.MAX_PARSE_DEPTH, failure.limit());
                    assertTrue(failure.offset() > 0 && failure.offset() < 10_000);
                    assertSame(failure, assertThrows(ParseLimitException.class, () -> new WordParser("a").parse(context)));
                }
                assertEquals(0, failure.getSuppressed().length);
                assertEquals(1, closed.get());
                assertNull(ParseContext.getParseContextWithCurrentThread());
                try (var fresh = new ParseContext(StringSource.createRootSource("aaax"))) {
                    assertTrue(parser.parse(fresh).isSucceeded());
                    assertTrue(fresh.allConsumed());
                }
            }
        }
    }

    /** A syntax failure past the limit is kept (#1194); a deferred context records none. */
    @Test public void limitKeepsTheFarthestSyntaxFailureFoundBeforeIt() {
        record Case(ParseOptions.Diagnostics diagnostics, String input, int farthest, java.util.List<String> expected) {}
        for (var row : java.util.List.of(
                new Case(ParseOptions.Diagnostics.DETAILED, "😀bx", 2, java.util.List.of("'c'")),
                new Case(ParseOptions.Diagnostics.DETAILED, "x", -1, java.util.List.of()),
                new Case(ParseOptions.Diagnostics.DETAILED_ON_FAILURE, "😀bx", -1, java.util.List.of()))) {
            var choice = new org.unlaxer.parser.combinator.LongestChoice(
                new Chain(new WordParser("😀b"), new WordParser("c")), new WordParser("😀"));
            try (var context = ParseContext.withOptions(StringSource.createRootSource(row.input()),
                    ParseOptions.DEFAULT.withDiagnostics(row.diagnostics()).withLongestChoiceAttemptLimit(1))) {
                var failure = assertThrows(ParseLimitException.class, () -> choice.parse(context));
                assertEquals(ParseLimitException.LONGEST_CHOICE_ATTEMPT_CODE, failure.code());
                assertEquals(0, failure.offset());
                assertEquals(ParseLimitException.LONGEST_CHOICE_ATTEMPT_CODE
                    + ": longest-choice attempts exceed 1 at code-point offset 0", failure.getMessage());
                assertEquals(row.toString(), row.farthest(), failure.farthestFailureOffset());
                assertEquals(row.toString(), row.expected(), failure.farthestExpected());
            }
        }
    }

    /** Rust: a_limit_inside_a_shared_call_keeps_the_callers_syntax_failure. */
    @Test public void limitInsideASharedCallKeepsTheCallersSyntaxFailure() {
        var language = new org.unlaxer.source.LanguageRegions.Language("child", "org.example", "1", "Child", "Root");
        var grammar = new org.unlaxer.source.CstGrammar("Child", java.util.Map.of("Root", new Recursive(new State())),
            java.util.List.of(), java.util.Set.of(), token -> java.util.List.of(), false);
        var registry = new org.unlaxer.source.SharedGrammarCalls.Registry(java.util.Map.of(language, grammar));
        Parser call = new org.unlaxer.source.SharedGrammarCalls.Adapter() {
            private static final long serialVersionUID = 1L;
            @Override protected org.unlaxer.source.SharedGrammarCalls.Registry registry() { return registry; }
            @Override protected org.unlaxer.source.LanguageRegions.Language language() { return language; }
        };
        String input = "a".repeat(10_000);
        Parser caller = new org.unlaxer.parser.combinator.Choice(new Chain(new WordParser(input), new WordParser("c")), call);
        for (var memo : Memoization.values()) {
            try (var context = ParseContext.withOptions(StringSource.createRootSource(input + "b"),
                    ParseOptions.withMemoization(memo).withDiagnostics(ParseOptions.Diagnostics.DETAILED))) {
                var failure = assertThrows(ParseLimitException.class, () -> caller.parse(context));
                assertTrue(failure.offset() < 10_000);
                assertEquals(10_000, failure.farthestFailureOffset());
                assertEquals(java.util.List.of("'c'"), failure.farthestExpected());
            }
        }
    }

    @Test public void negativeAssertionCannotTreatAResourceAbortAsASyntaxMismatch() {
        String input = "a".repeat(10_000) + "x";
        Parser parser = new Chain(new Not(new Recursive(new State())), new WordParser(input));
        try (var context = new ParseContext(StringSource.createRootSource(input))) {
            assertThrows(ParseLimitException.class, () -> parser.parse(context));
        }
    }

    @Test public void unrelatedUnbalancedTransactionsStillFailOnClose() {
        ParseContext context = new ParseContext(StringSource.createRootSource("x"));
        context.begin(new WordParser("x"));
        assertThrows(IllegalStateException.class, context::close);
    }
}
