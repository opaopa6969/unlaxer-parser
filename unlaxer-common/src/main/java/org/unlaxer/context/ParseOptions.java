package org.unlaxer.context;

import java.util.Objects;

/** Immutable options for one parse session. Defaults to automatic diagnostics and no memoization. */
public final class ParseOptions {
  /** Syntax-failure recording policy, independent of memoization and semantic state. */
  public enum Diagnostics {
    /**
     * Uses deferred diagnostics at retrying entry points for a declared safe parser tree.
     * Direct ParseContext operations resolve this to DETAILED because they never retry.
     */
    AUTO,
    /** Records speculative failures even when the whole parse succeeds. */
    DETAILED,
    /**
     * Skips syntax diagnostics on the first pass. Generated full-input entry points retry
     * failures with DETAILED in a fresh context; direct ParseContext operations never retry.
     * Only use with parsers that do not depend on diagnostics and can safely run twice.
     * Custom callbacks and external effects may run again on failure.
     */
    DETAILED_ON_FAILURE
  }

  /**
   * Trials and winner replays of one longest choice at one start offset in an outermost parser call.
   * 2^20 keeps the nested shapes accepted before #1029 (18 winner levels: 393,216 at the innermost
   * choice; the 12-level unique-longest corpus: 126,720) and still stops 20 or more levels.
   */
  public static final int DEFAULT_LONGEST_CHOICE_ATTEMPT_LIMIT = 1 << 20;
  public static final ParseOptions DEFAULT = new ParseOptions(Memoization.OFF);

  private final Memoization memoization;
  private final Diagnostics diagnostics;
  private final int longestChoiceAttemptLimit;

  public ParseOptions(Memoization memoization) {
    this(memoization, Diagnostics.AUTO, DEFAULT_LONGEST_CHOICE_ATTEMPT_LIMIT);
  }

  private ParseOptions(Memoization memoization, Diagnostics diagnostics, int longestChoiceAttemptLimit) {
    this.memoization = Objects.requireNonNull(memoization, "memoization");
    this.diagnostics = Objects.requireNonNull(diagnostics, "diagnostics");
    this.longestChoiceAttemptLimit = longestChoiceAttemptLimit;
  }

  public static ParseOptions defaults() {
    return DEFAULT;
  }

  public static ParseOptions withMemoization(Memoization memoization) {
    return new ParseOptions(memoization);
  }

  public Memoization memoization() {
    return memoization;
  }

  public Diagnostics diagnostics() {
    return diagnostics;
  }

  public int longestChoiceAttemptLimit() {
    return longestChoiceAttemptLimit;
  }

  /** Sets a positive per-choice, per-offset limit on longest-choice child invocations, including replays. */
  public ParseOptions withLongestChoiceAttemptLimit(int limit) {
    if (limit <= 0) throw new IllegalArgumentException("longest choice attempt limit must be positive");
    return limit == longestChoiceAttemptLimit ? this : new ParseOptions(memoization, diagnostics, limit);
  }

  public ParseOptions withMemoizationPolicy(Memoization policy) {
    return policy == memoization ? this : new ParseOptions(policy, diagnostics, longestChoiceAttemptLimit);
  }

  /** Selects syntax diagnostics without changing the memoization policy. */
  public ParseOptions withDiagnostics(Diagnostics policy) {
    return policy == diagnostics ? this : new ParseOptions(memoization, policy, longestChoiceAttemptLimit);
  }

  /**
   * Resolves AUTO once the entry point knows whether it can safely retry in a fresh context.
   * Pass false for low-level operations without retry. Explicit policies remain unchanged.
   */
  public ParseOptions resolveDiagnostics(boolean deferredDiagnosticsSafe) {
    return diagnostics == Diagnostics.AUTO
        ? withDiagnostics(deferredDiagnosticsSafe ? Diagnostics.DETAILED_ON_FAILURE : Diagnostics.DETAILED)
        : this;
  }

  @Override
  public boolean equals(Object other) {
    return other instanceof ParseOptions that
        && memoization == that.memoization && diagnostics == that.diagnostics
        && longestChoiceAttemptLimit == that.longestChoiceAttemptLimit;
  }

  @Override
  public int hashCode() {
    return 31 * (31 * memoization.hashCode() + diagnostics.hashCode()) + longestChoiceAttemptLimit;
  }

  @Override
  public String toString() {
    return "ParseOptions[memoization=" + memoization + ", diagnostics=" + diagnostics
        + ", longestChoiceAttemptLimit=" + longestChoiceAttemptLimit + "]";
  }
}
