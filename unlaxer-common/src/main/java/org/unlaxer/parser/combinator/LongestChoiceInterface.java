package org.unlaxer.parser.combinator;

import java.util.List;

import org.unlaxer.Parsed;
import org.unlaxer.TokenKind;
import org.unlaxer.context.PackratMemoTable;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.Parser;

/**
 * Opt-in longest ordered choice.
 *
 * <p>Every alternative is evaluated from the same transaction state.  The alternative that
 * advances the active cursor farthest wins; equal lengths retain declaration order.  Since a
 * {@link org.unlaxer.context.TransactionalState} only supplies rollback (not a forward-state
 * snapshot), the winning alternative is evaluated once more and only that evaluation commits.
 * The attempt limit counts trials and replays per choice instance and start offset within one
 * outermost parser call, so exponential re-evaluation of nested longest choices is bounded.
 */
public interface LongestChoiceInterface extends ChoiceInterface {

    default boolean requiresUniqueLongestChoice() { return false; }

    @Override
    default Parsed parse(ParseContext parseContext, TokenKind tokenKind, boolean invertMatch) {
        parseContext.enterParserCall();
        try {
            PackratMemoTable.Entry memo =
                PackratMemoTable.lookup(parseContext, this, tokenKind, invertMatch);
            if (memo != null) return PackratMemoTable.replay(parseContext, this, tokenKind, invertMatch, memo);
            var memoDiagnostic = PackratMemoTable.beginFailure(parseContext, this);
            var memoStart = PackratMemoTable.successKey(parseContext, this, tokenKind, invertMatch, memoDiagnostic);

            parseContext.startParse(this, parseContext, tokenKind, invertMatch);
            List<Parser> children = getChildren();
            Parser winner = null;
            int winnerEnd = -1;
            int start = tokenKind.isConsumed() ? parseContext.getConsumedPosition().value()
                : parseContext.getMatchedPosition().value();
            int ties = 0;
            if (requiresUniqueLongestChoice() && (children.size() < 2 || children.size() > 64)) {
                org.unlaxer.parser.ErrorMessageParser.expected("2 to 64 unique longest alternatives")
                    .parse(parseContext, tokenKind, invertMatch);
                parseContext.endParse(this, Parsed.FAILED, parseContext, tokenKind, invertMatch);
                PackratMemoTable.memoizeFailure(parseContext, this, tokenKind, invertMatch, memoDiagnostic);
                return Parsed.FAILED;
            }

            for (Parser parser : children) {
                parseContext.countLongestChoiceAttempt(this, start, tokenKind);
                parseContext.begin(this);
                Parsed parsed = parser.parse(parseContext, tokenKind, invertMatch);
                if (parsed.isSucceeded()) {
                    int candidateEnd = tokenKind.isConsumed()
                        ? parseContext.getConsumedPosition().value()
                        : parseContext.getMatchedPosition().value();
                    if (candidateEnd > winnerEnd) {
                        winner = parser;
                        winnerEnd = candidateEnd;
                        ties = 1;
                    } else if (candidateEnd == winnerEnd) {
                        ties++;
                    }
                }
                parseContext.rollback(this);
                // A committed or labeled failure aborts the whole choice (#700).
                if (parsed.isFailed() && parseContext.hasRaisedFailure()) {
                    parseContext.endParse(this, Parsed.FAILED, parseContext, tokenKind, invertMatch);
                    PackratMemoTable.memoizeFailure(
                        parseContext, this, tokenKind, invertMatch, memoDiagnostic);
                    return Parsed.FAILED;
                }
            }

            if (winner != null && requiresUniqueLongestChoice() && (ties > 1 || winnerEnd == start)) {
                parseContext.begin(this);
                var length = new org.unlaxer.CodePointLength(winnerEnd - start);
                if (tokenKind.isConsumed()) parseContext.consume(length);
                else parseContext.matchOnly(length);
                org.unlaxer.parser.ErrorMessageParser.expected(winnerEnd == start
                    ? "nonempty unique longest alternative" : "unique longest alternative")
                    .parse(parseContext, tokenKind, invertMatch);
                parseContext.rollback(this);
                parseContext.endParse(this, Parsed.FAILED, parseContext, tokenKind, invertMatch);
                PackratMemoTable.memoizeFailure(parseContext, this, tokenKind, invertMatch, memoDiagnostic);
                return Parsed.FAILED;
            }

            if (winner == null) {
                parseContext.endParse(this, Parsed.FAILED, parseContext, tokenKind, invertMatch);
                PackratMemoTable.memoizeFailure(
                    parseContext, this, tokenKind, invertMatch, memoDiagnostic);
                return Parsed.FAILED;
            }

            parseContext.countLongestChoiceAttempt(this, start, tokenKind);
            parseContext.begin(this);
            Parsed replayed = winner.parse(parseContext, tokenKind, invertMatch);
            if (replayed.isSucceeded()) {
                return PackratMemoTable.commitSuccess(parseContext, this, tokenKind, invertMatch,
                        memoStart, memoDiagnostic, winner, replayed);
            }

            // A custom parser may be non-deterministic.  Do not commit a different candidate than
            // the one selected from the transactionally isolated trials.
            parseContext.rollback(this);
            parseContext.endParse(this, Parsed.FAILED, parseContext, tokenKind, invertMatch);
            PackratMemoTable.memoizeFailure(
                parseContext, this, tokenKind, invertMatch, memoDiagnostic);
            return Parsed.FAILED;
        } catch (RuntimeException | Error failure) {
            parseContext.failParserCall(failure);
            throw failure;
        } finally {
            parseContext.leaveParserCall();
        }
    }
}
