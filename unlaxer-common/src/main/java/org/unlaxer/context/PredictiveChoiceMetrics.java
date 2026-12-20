package org.unlaxer.context;

/**
 * Opt-in counters of one {@code @predictiveChoice} rule (#204), collected after
 * {@link ParseContext#enablePredictiveChoiceMetrics()}. Work is counted, not outcomes: a branch
 * that is rolled back later stays counted, and a memo hit, which evaluates nothing, is not.
 *
 * @param rule the grammar rule name; for a handwritten choice, its class name without {@code Parser}
 * @param evaluations how often the choice was evaluated
 * @param alternatives alternatives those evaluations offered in total
 * @param selected alternatives whose FIRST prediction allowed the input
 * @param pruned alternatives left out of the first attempt; none when the prediction allowed no
 *     alternative, because the whole list is tried then
 * @param fastPathSuccesses evaluations that left out an alternative and still succeeded at once
 * @param fullRetries evaluations that left out an alternative, failed, and tried the whole list
 */
public record PredictiveChoiceMetrics(
        String rule,
        long evaluations,
        long alternatives,
        long selected,
        long pruned,
        long fastPathSuccesses,
        long fullRetries) {
}
