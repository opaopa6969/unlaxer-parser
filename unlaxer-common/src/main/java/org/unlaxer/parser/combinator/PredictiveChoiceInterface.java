package org.unlaxer.parser.combinator;

import java.util.List;

import org.unlaxer.Parsed;
import org.unlaxer.TokenKind;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.PackratMemoTable;
import org.unlaxer.parser.Parser;

/** Ordered choice that conservatively skips alternatives with an impossible FIRST prefix. */
public interface PredictiveChoiceInterface extends ChoiceInterface {

    /** One predictor per child. Missing, {@code null}, and {@link ChoicePredictor.Any} mean unknown. */
    List<ChoicePredictor> getChoicePredictors();

    @Override
    default Parsed parse(ParseContext parseContext, TokenKind tokenKind, boolean invertMatch) {
        parseContext.enterParserCall();
        try {
            PackratMemoTable.Entry memo = PackratMemoTable.lookup(parseContext, this, tokenKind, invertMatch);
            if (memo != null) return PackratMemoTable.replay(parseContext, this, tokenKind, invertMatch, memo);
            var memoDiagnostic = PackratMemoTable.beginFailure(parseContext, this);
            var memoStart = PackratMemoTable.successKey(parseContext, this, tokenKind, invertMatch, memoDiagnostic);

            parseContext.startParse(this, parseContext, tokenKind, invertMatch);
            List<Parser> children = getChildren();
            List<ChoicePredictor> predictors = getChoicePredictors();
            // Predictors inspect the cursor that candidate begin() will publish (#861).
            // The real parser still receives the caller's token kind unchanged.
            TokenKind lookaheadKind = parseContext.getCurrent().isResetMatchedWithConsumed()
                ? TokenKind.consumed : tokenKind;
            int candidateCount = 0;
            for (int i = 0; i < children.size(); i++) {
                ChoicePredictor predictor = i < predictors.size() ? predictors.get(i) : ChoicePredictor.any();
                if (invertMatch || predictor == null || predictor.mayMatch(parseContext, lookaheadKind)) {
                    candidateCount++;
                }
            }
            // A malformed or overly narrow predictor must never turn a valid choice into failure.
            boolean useAllChildren = candidateCount == 0;
            boolean metrics = parseContext.isPredictiveChoiceMetricsEnabled();

            for (int i = 0; i < children.size(); i++) {
                ChoicePredictor predictor = i < predictors.size() ? predictors.get(i) : ChoicePredictor.any();
                if (!useAllChildren && !invertMatch && predictor != null
                        && !predictor.mayMatch(parseContext, lookaheadKind)) continue;
                Parser parser = children.get(i);
                parseContext.begin(this);
                Parsed parsed = parser.parse(parseContext, tokenKind, invertMatch);
                if (parsed.isSucceeded()) {
                    if (metrics) {
                        parseContext.recordPredictiveChoice(this, children.size(), candidateCount, true, false);
                    }
                    return PackratMemoTable.commitSuccess(parseContext, this, tokenKind, invertMatch,
                        memoStart, memoDiagnostic, parser, parsed);
                }
                parseContext.rollback(this);
                // A committed or labeled failure is not caught by an ordinary choice (#700).
                if (parseContext.hasRaisedFailure()) break;
            }
            // Preserve ordered Choice correctness and diagnostics if generated metadata is ever
            // too narrow: after the fast path fails, retry the complete list in declaration order.
            boolean fullRetry = !useAllChildren && candidateCount < children.size()
                && false == parseContext.hasRaisedFailure();
            if (fullRetry) {
                for (Parser parser : children) {
                    parseContext.begin(this);
                    Parsed parsed = parser.parse(parseContext, tokenKind, invertMatch);
                    if (parsed.isSucceeded()) {
                        if (metrics) {
                            parseContext.recordPredictiveChoice(this, children.size(), candidateCount, true, true);
                        }
                        return PackratMemoTable.commitSuccess(parseContext, this, tokenKind, invertMatch,
                            memoStart, memoDiagnostic, parser, parsed);
                    }
                    parseContext.rollback(this);
                    if (parseContext.hasRaisedFailure()) break;
                }
            }
            if (metrics) {
                parseContext.recordPredictiveChoice(this, children.size(), candidateCount, false, fullRetry);
            }
            parseContext.endParse(this, Parsed.FAILED, parseContext, tokenKind, invertMatch);
            PackratMemoTable.memoizeFailure(parseContext, this, tokenKind, invertMatch, memoDiagnostic);
            return Parsed.FAILED;
        } catch (RuntimeException | Error failure) {
            parseContext.failParserCall(failure);
            throw failure;
        } finally {
            parseContext.leaveParserCall();
        }
    }
}
