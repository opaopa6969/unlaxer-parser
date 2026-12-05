package org.unlaxer.context;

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

    ParseLimitException(int limit, int offset) {
        this(CODE, "active parser frames", limit, offset);
    }

    static ParseLimitException longestChoiceAttempts(int limit, int offset) {
        return new ParseLimitException(LONGEST_CHOICE_ATTEMPT_CODE, "longest-choice attempts", limit, offset);
    }

    private ParseLimitException(String code, String resource, int limit, int offset) {
        super(code + ": " + resource + " exceed " + limit + " at code-point offset " + offset);
        this.code = code;
        this.limit = limit;
        this.offset = offset;
    }

    public String code() { return code; }
    public int limit() { return limit; }
    public int offset() { return offset; }
}
