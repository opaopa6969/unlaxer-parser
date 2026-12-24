package org.unlaxer.context;

import java.util.List;

/**
 * A resource limit aborted this parse session, rather than a syntax mismatch.
 * Close the context to restore its open transactions; use a fresh context for another parse.
 */
public final class ParseLimitException extends IllegalStateException {
    private static final long serialVersionUID = 1L;
    public static final String CODE = "ULX-PARSE-DEPTH-LIMIT";
    public static final String LONGEST_CHOICE_ATTEMPT_CODE = "ULX-PARSE-LONGEST-CHOICE-ATTEMPT-LIMIT";
    private final String code;
    private final int limit;
    private final int offset;
    private final int farthestFailureOffset;
    private final List<String> farthestExpected;

    /** An active-frame limit; the last two are the farthest syntax failure, or -1 and empty. */
    static ParseLimitException depth(int limit, int offset, int farthestFailureOffset, List<String> farthestExpected) {
        return new ParseLimitException(CODE, "active parser frames", limit, offset, farthestFailureOffset, farthestExpected);
    }

    static ParseLimitException longestChoiceAttempts(int limit, int offset, int farthestFailureOffset,
            List<String> farthestExpected) {
        return new ParseLimitException(LONGEST_CHOICE_ATTEMPT_CODE, "longest-choice attempts", limit, offset,
            farthestFailureOffset, farthestExpected);
    }

    private ParseLimitException(String code, String resource, int limit, int offset, int farthestFailureOffset,
            List<String> farthestExpected) {
        super(code + ": " + resource + " exceed " + limit + " at code-point offset " + offset);
        this.code = code;
        this.limit = limit;
        this.offset = offset;
        this.farthestFailureOffset = farthestFailureOffset;
        this.farthestExpected = List.copyOf(farthestExpected);
    }

    public String code() { return code; }
    public int limit() { return limit; }
    public int offset() { return offset; }

    /**
     * Code-point offset of the farthest syntax failure found before the limit stopped the parse,
     * when it lies past {@link #offset()}; -1 otherwise (#1194). Such a failure usually is the
     * error to show: retries around it nest deeper than the same input without the error.
     * Always -1 from a context with DETAILED_ON_FAILURE diagnostics, which records no syntax
     * failure; the generated mapper parses again with DETAILED before it throws.
     */
    public int farthestFailureOffset() { return farthestFailureOffset; }

    /** Sorted expected names at {@link #farthestFailureOffset()}; empty when that is -1. */
    public List<String> farthestExpected() { return farthestExpected; }
}
