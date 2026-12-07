package org.unlaxer.parser.combinator;

import static org.junit.Assert.*;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.Test;
import org.unlaxer.Name;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.TokenKind;
import org.unlaxer.TokenList;
import org.unlaxer.context.Memoization;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseLimitException;
import org.unlaxer.context.ParseOptions;
import org.unlaxer.listener.OutputLevel;
import org.unlaxer.listener.TransactionListener;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.elementary.WordParser;

public class NestedLongestChoiceTest {
    @Test(timeout = 30_000)
    public void sharedCasesHaveBoundedWorkAndPreserveTheDepthLimit() throws Exception {
        for (String row : Files.readAllLines(Path.of("../conformance/nested-longest-choice/cases.tsv"))) {
            if (row.startsWith("#")) continue;
            String[] column = row.split("\t");
            String shape = column[0];
            boolean fallback = shape.startsWith("fallback");
            int depth = Integer.parseInt(column[1]);
            WordParser terminal = new WordParser(fallback ? "x" : "😀文");
            WordParser sibling = new WordParser(fallback ? "x" : "😀");
            WordParser rootSibling = shape.equals("winner") ? sibling : new WordParser("😀文");
            boolean empty = shape.equals("fallback-empty");
            Parser child = empty ? new LongestChoice(new Parser[0]) : terminal;
            for (int level = empty ? 2 : 1; level < depth; level++) child = new LongestChoice(child, sibling);
            LongestChoice root = new LongestChoice(child, rootSibling);
            for (var diagnostics : ParseOptions.Diagnostics.values()) {
                var options = ParseOptions.DEFAULT.withDiagnostics(diagnostics);
                AtomicInteger attempts = new AtomicInteger();
                try (var context = ParseContext.withOptions(StringSource.createRootSource(column[2]), options)) {
                    context.addTransactionListener(Name.of("attempts"), new TransactionListener() {
                        public void setLevel(OutputLevel level) {}
                        public void onOpen(ParseContext ctx) {}
                        public void onClose(ParseContext ctx) {}
                        public void onBegin(ParseContext ctx, Parser owner) {
                            if (owner instanceof LongestChoice) attempts.incrementAndGet();
                        }
                        public void onCommit(ParseContext ctx, Parser owner, TokenList tokens) {}
                        public void onRollback(ParseContext ctx, Parser owner, TokenList tokens) {}
                    });
                    if (column[3].equals("ok")) {
                        var parsed = root.parse(context);
                        assertTrue(row, parsed.isSucceeded());
                        Token token = parsed.getConsumed();
                        assertSame(row, fallback ? rootSibling : terminal, token.parser);
                        int expectedAttempts = fallback ? 2 * (depth - (empty ? 1 : 0)) + 1
                            : 3 * ((1 << depth) - 1);
                        assertEquals(row, expectedAttempts, attempts.get());
                        assertEquals(row, column[7], token.source.toString());
                        assertEquals(row, Integer.parseInt(column[5]), context.position());
                        assertEquals(row, Integer.parseInt(column[6]), context.getMatchedPosition().value());
                    } else {
                        var failure = assertThrows(row, ParseLimitException.class, () -> root.parse(context));
                        boolean work = column[3].equals("work");
                        assertEquals(row, work ? ParseLimitException.LONGEST_CHOICE_ATTEMPT_CODE
                            : ParseLimitException.CODE, failure.code());
                        assertEquals(row, 0, failure.offset());
                        assertEquals(row, 0, context.position());
                        assertEquals(row, 0, context.getMatchedPosition().value());
                        assertTrue(row, context.getCurrent().getTokens().isEmpty());
                        assertFalse(row, context.getChosen(root).isPresent());
                        // The innermost choice reaches the per-offset budget; outer choices add their own.
                        if (work) assertTrue(row, attempts.get() >= options.longestChoiceAttemptLimit());
                    }
                }
            }
        }
    }

    @Test
    public void chargesWinnerReplayBeforeCallbackAndRestoresRegisteredState() {
        for (var memo : Memoization.values()) {
            for (int limit : new int[]{2, 3}) {
                var options = ParseOptions.DEFAULT.withLongestChoiceAttemptLimit(limit)
                    .withMemoizationPolicy(memo).withDiagnostics(ParseOptions.Diagnostics.DETAILED);
                int[] state = {7};
                AtomicInteger callbacks = new AtomicInteger();
                Parser candidate = new WordParser("😀文") {
                    @Override
                    public Token getToken(ParseContext context, TokenKind kind, boolean invert) {
                        state[0]++;
                        callbacks.incrementAndGet();
                        return super.getToken(context, kind, invert);
                    }
                };
                var root = new LongestChoice(candidate, new WordParser("😀"));
                try (var context = ParseContext.withOptions(StringSource.createRootSource("!😀文😀文"), options)) {
                    var prefix = new WordParser("!").parse(context);
                    assertTrue(prefix.isSucceeded());
                    var published = List.copyOf(context.getCurrent().getTokens());
                    context.registerTransactionalState(() -> {
                        int saved = state[0];
                        return () -> state[0] = saved;
                    });
                    if (limit == 2) {
                        var failure = assertThrows(ParseLimitException.class, () -> root.parse(context));
                        assertEquals(ParseLimitException.LONGEST_CHOICE_ATTEMPT_CODE, failure.code());
                        assertEquals(2, failure.limit());
                        assertEquals(1, failure.offset());
                        assertEquals(1, callbacks.get());
                        assertEquals(7, state[0]);
                        assertEquals(1, context.position());
                        assertEquals(1, context.getMatchedPosition().value());
                        assertEquals(published, List.copyOf(context.getCurrent().getTokens()));
                        assertSame(failure, assertThrows(ParseLimitException.class, () -> root.parse(context)));
                    } else {
                        assertTrue(root.parse(context).isSucceeded());
                        assertTrue(root.parse(context).isSucceeded());
                        assertEquals(4, callbacks.get());
                        assertEquals(9, state[0]);
                        assertEquals(5, context.position());
                    }
                }
            }
        }
    }

    @Test
    public void budgetIsPerChoiceAndStartOffsetNotPerDocument() {
        for (var diagnostics : ParseOptions.Diagnostics.values()) {
            var options = ParseOptions.DEFAULT.withLongestChoiceAttemptLimit(3).withDiagnostics(diagnostics);
            WordParser a = new WordParser("😀");
            var each = new LongestChoice(a, new WordParser("文"));
            var document = new OneOrMore(each);
            String input = "😀".repeat(40);
            try (var context = ParseContext.withOptions(StringSource.createRootSource(input), options)) {
                // 40 offsets x 3 attempts and a final failing iteration exceed any per-document budget of 3.
                assertTrue(diagnostics.toString(), document.parse(context).isSucceeded());
                assertEquals(40, context.position());
            }
            var nested = new LongestChoice(new LongestChoice(a, new WordParser("文")), new WordParser("x"));
            try (var context = ParseContext.withOptions(StringSource.createRootSource("😀"), options)) {
                // The inner choice is entered by the trial and again by the replay at offset 0: 6 > 3.
                var failure = assertThrows(ParseLimitException.class, () -> nested.parse(context));
                assertEquals(ParseLimitException.LONGEST_CHOICE_ATTEMPT_CODE, failure.code());
                assertEquals(3, failure.limit());
                assertEquals(0, failure.offset());
                assertEquals(0, context.position());
                assertTrue(context.getCurrent().getTokens().isEmpty());
            }
            try (var context = ParseContext.withOptions(StringSource.createRootSource("😀"),
                    options.withLongestChoiceAttemptLimit(6))) {
                assertTrue(nested.parse(context).isSucceeded());
                assertEquals(1, context.position());
            }
        }
    }
}
