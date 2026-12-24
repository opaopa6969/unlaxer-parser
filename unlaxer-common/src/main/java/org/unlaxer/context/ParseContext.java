package org.unlaxer.context;

import java.io.Closeable;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Collection;
import java.util.Deque;
import java.util.Iterator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

import org.unlaxer.CodePointIndex;
import org.unlaxer.CodePointLength;
import org.unlaxer.Name;
import org.unlaxer.ParserCursor;
import org.unlaxer.Source;
import org.unlaxer.Source.SourceKind;
import org.unlaxer.TransactionElement;
import org.unlaxer.listener.ParserListener;
import org.unlaxer.listener.ParserListenerContainer;
import org.unlaxer.listener.TransactionListener;
import org.unlaxer.parser.GlobalScopeTree;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;
import org.unlaxer.parser.TerminalSymbol;
import org.unlaxer.parser.combinator.ChoiceInterface;
import org.unlaxer.parser.combinator.NonOrdered;
import org.unlaxer.Parsed;
import org.unlaxer.TokenKind;

public class ParseContext implements 
	Closeable, Transaction,
	ParserListenerContainer,
	GlobalScopeTree , ParserContextScopeTree{

  /** Maximum active parser notifications. Built-in/generated parsers require a JVM stack of at least 1 MiB. */
  public static final int MAX_PARSE_DEPTH = 1024;
  private ParseLimitException parseLimitFailure;
  private Throwable observerFailure;
  private Throwable parserCallFailure;
  private int parserCallDepth;
  /** Longest-choice trials and replays per choice instance and start offset in this outer call. */
  private final IdentityHashMap<Parser, HashMap<Integer, int[]>> longestChoiceAttempts = new IdentityHashMap<>();
  private TransactionElement parserCallEntry;
  private boolean parserCallResetMatched;

  /** Internal allocation-free guard for built-in parser entry points. */
  public void enterParserCall() {
    enterParserCall(false);
  }

  /** Transparent entries checkpoint before a child that may omit parse notifications. */
  public void enterParserCall(boolean immediateCallback) {
    ParseCancellation.check();
    requireParseHealthy();
    if (parserCallDepth == 0) {
      longestChoiceAttempts.clear();
      parserCallEntry = getCurrent();
      parserCallResetMatched = parserCallEntry.isResetMatchedWithConsumed();
      // A new outermost parse starts; a failure raised by an earlier one is history.
      raisedFailure = null;
      if (ruleState != null) ruleState.lastParseSucceeded = false;
    }
    parserCallDepth++;
    if (immediateCallback && activeParseDepth() == 0
        && (!observerBoundaryActive || observerExplicitTransaction)) beginObserverBoundary(false);
  }

  /** Restore the outer publication boundary once; swallowed errors cannot publish success. */
  public void failParserCall(Throwable failure) {
    if (observerFailure != null || parseLimitFailure != null || parserCallFailure != null) return;
    parserCallFailure = java.util.Objects.requireNonNull(failure);
    abortPublication();
  }

  /** Ordinary callbacks permit a fresh parse after every active parser call has unwound. */
  public void leaveParserCall() {
    Throwable failure = parserCallFailure;
    if (--parserCallDepth == 0 && failure != null) {
      restoreObserverPublication();
      releaseObserverBoundary();
      parserCallFailure = null;
    } else if (parserCallDepth == 0) {
      releaseObserverBoundaryIfIdle();
    }
    if (parserCallDepth == 0) parserCallEntry = null;
    if (failure != null) rethrowParserCallFailure(failure);
  }

  private static void rethrowParserCallFailure(Throwable failure) {
    if (failure instanceof RuntimeException runtime) throw runtime;
    throw (Error) failure;
  }

  /*
   * Committed / labeled failure (#700) propagating from a Commit or Label towards the parser
   * that catches it. Null on every ordinary path, so grammars without these operators only pay
   * a field store per transaction begin.
   */
  private RaisedFailure raisedFailure;

  /** The committed or labeled failure currently propagating, or null for an ordinary failure. */
  public RaisedFailure raisedFailure() {
    return raisedFailure;
  }

  /** Whether the failure currently propagating is committed or labeled rather than ordinary. */
  public boolean hasRaisedFailure() {
    return raisedFailure != null;
  }

  /** The committed or labeled failure of the last failed parse, if any. */
  public java.util.Optional<RaisedFailure> getRaisedFailure() {
    return java.util.Optional.ofNullable(raisedFailure);
  }

  /** Raise {@code failure}; the caller must return a failed {@link Parsed}. */
  public void raise(RaisedFailure failure) {
    raisedFailure = java.util.Objects.requireNonNull(failure, "failure");
    // A new raise: the rules it leaves are recorded from here on (#703).
    if (ruleState != null) ruleState.raised = null;
  }

  /** One rule left by a raised failure; {@code inner} is the rule it was left from. */
  record RaisedRule(Parser rule, int start, RaisedRule inner) {}

  RaisedRule raisedRules() {
    return ruleState == null ? null : ruleState.raised;
  }

  /** Re-raises a memoized failure together with the rules it left inside the memoized parser. */
  void raise(RaisedFailure failure, RaisedRule rules) {
    raise(failure);
    if (rules != null) ruleState().raised = rules;
  }

  /** Catch the current raised failure. Custom catching parsers call this before retrying. */
  public void clearRaisedFailure() {
    raisedFailure = null;
  }

  private boolean observerBoundaryActive;
  private TransactionElement observerEntry;
  private ParserCursor observerCursor;
  private CodePointIndex observerConsumed, observerMatched;
  private int observerTokenCount, observerTransactionDepth;
  private long observerMemoizationVersion;
  private boolean observerResetMatched;
  private java.util.Optional<TokenKind> observerTokenKind;
  private TransactionElement observerStateBoundary;
  private boolean observerExplicitTransaction;
  private ObserverBoundary observerParent;

  private record ObserverBoundary(TransactionElement entry, ParserCursor cursor,
      CodePointIndex consumed, CodePointIndex matched, int tokens, int depth,
      boolean reset, java.util.Optional<TokenKind> kind, TransactionElement state,
      boolean explicit, long memoizationVersion, ObserverBoundary parent) {}

  /** Internal boundary for public begin/commit/rollback calls outside parse notifications. */
  public void beforeTransactionBegin() {
    requireParseHealthy();
    // Every combinator that observes a raised failure does so before it begins another
    // attempt. A new attempt therefore means the failure was caught (or ignored by a parser
    // unaware of raised failures) and must not leak into an unrelated later failure.
    raisedFailure = null;
    if (!observerBoundaryActive) beginObserverBoundary(true);
  }

  /** A failed observer invalidates this context; create a new context to retry. */
  public void requireObserverHealthy() {
    if (observerFailure != null) {
      restoreObserverPublication();
      throw new IllegalStateException("parse context is invalid after an observer failure", observerFailure);
    }
  }

  /** Internal parser/transaction boundary; controlled resource aborts retain their first error. */
  void requireParseHealthy() {
    if (parserCallFailure != null) {
      restoreObserverPublication();
      rethrowParserCallFailure(parserCallFailure);
    }
    requireObserverHealthy();
    if (parseLimitFailure != null) {
      restoreObserverPublication();
      throw parseLimitFailure;
    }
  }

  /** Internal listener boundary: preserve the first exception and publish no partial parse. */
  public void notifyObserver(Runnable notification) {
    requireParseHealthy();
    try {
      notification.run();
      requireParseHealthy();
    } catch (RuntimeException | Error failure) {
      abortObserver(failure);
      throw failure;
    }
  }

  private void beginObserverBoundary(boolean explicit) {
    if (observerBoundaryActive && observerExplicitTransaction && !explicit) {
      observerParent = new ObserverBoundary(observerEntry, observerCursor, observerConsumed,
          observerMatched, observerTokenCount, observerTransactionDepth, observerResetMatched,
          observerTokenKind, observerStateBoundary, observerExplicitTransaction, observerMemoizationVersion, observerParent);
      observerStateBoundary = null;
    } else releaseObserverBoundary();
    observerExplicitTransaction = explicit;
    observerBoundaryActive = true;
    observerEntry = getCurrent();
    observerCursor = observerEntry.getParserCursor();
    observerConsumed = observerEntry.getPosition(TokenKind.consumed);
    observerMatched = observerEntry.getPosition(TokenKind.matchOnly);
    observerTokenCount = observerEntry.tokens.size();
    observerTokenKind = observerEntry.getTokenKind();
    observerTransactionDepth = tokenStack.size();
    observerMemoizationVersion = memoizationStateVersion;
    // Chain changes this policy before startParse; keep the public entry value on exceptions.
    // State checkpoints still occur here, so a pure failure memo hit adds no owner checkpoint.
    observerResetMatched = parserCallDepth != 0 && observerEntry == parserCallEntry
        ? parserCallResetMatched : observerEntry.isResetMatchedWithConsumed();
    for (int index = 0; index < transactionalStates.size(); index++) {
      TransactionalState state = transactionalStates.get(index);
      if (!(state instanceof MutationAwareTransactionalState)) checkpointState(observerStateBoundary(), state);
    }
  }

  private TransactionElement observerStateBoundary() {
    if (observerStateBoundary == null) {
      observerStateBoundary = new TransactionElement(observerCursor, false);
      // A root rollback owner, not a parser transaction or a memo event.
      transactionalFrames.add(observerStateBoundary);
    }
    return observerStateBoundary;
  }

  private void releaseObserverBoundary() {
    if (observerStateBoundary != null) transactionalFrames.remove(observerStateBoundary);
    if (observerParent == null) {
      observerStateBoundary = null;
      observerBoundaryActive = false;
      observerEntry = null;
      observerCursor = null;
      observerExplicitTransaction = false;
    } else {
      ObserverBoundary previous = observerParent;
      observerEntry = previous.entry();
      observerCursor = previous.cursor();
      observerConsumed = previous.consumed();
      observerMatched = previous.matched();
      observerTokenCount = previous.tokens();
      observerTransactionDepth = previous.depth();
      observerResetMatched = previous.reset();
      observerTokenKind = previous.kind();
      observerStateBoundary = previous.state();
      observerExplicitTransaction = previous.explicit();
      observerMemoizationVersion = previous.memoizationVersion();
      observerParent = previous.parent();
    }
  }

  private void releaseObserverBoundaryIfIdle() {
    if (parserCallDepth == 0 && observerFailure == null && parserCallFailure == null && parseLimitFailure == null && parseFrames.isEmpty() && deferredFrameDepth == 0
        && (!observerExplicitTransaction || tokenStack.size() <= observerTransactionDepth))
      releaseObserverBoundary();
  }

  private void abortObserver(Throwable failure) {
    if (observerFailure != null) return;
    observerFailure = failure;
    disableMemoizationPermanently();
    abortPublication();
  }

  /** Roll back the outermost active parse without publishing abandoned callbacks. */
  private void abortPublication() {
    // No more observer callbacks or memo publication while exceptional frames unwind.
    memoDiagnosticFrames.clear();
    Arrays.fill(memoTransactionFrames, null);
    memoTransactionFrameCount = 0;
    parseFrames.clear();
    terminalFrames.clear();
    deferredFrameDepth = 0;
    if (!observerBoundaryActive) return;
    while (tokenStack.size() > observerTransactionDepth) tokenStack.pollFirst();
    for (TransactionElement frame : new ArrayList<>(transactionalFrames)) {
      if (frame == observerStateBoundary) continue;
      if (!frame.hasSavedMemoizationStateVersion()) transactionalFrames.remove(frame);
      else if (!tokenStack.contains(frame)) finishTransactionalState(frame, true);
    }
    restoreObserverPublication();
    if (observerStateBoundary != null) transactionalFrames.remove(observerStateBoundary);
  }

  private void restoreObserverPublication() {
    if (!observerBoundaryActive) return;
    if (observerStateBoundary != null) {
      observerStateBoundary.restoreState();
      observerStateBoundary.restoreSelectionChanges(chosenParserByChoice, orderedParsersByNonOrdered);
    }
    memoizationStateVersion = observerMemoizationVersion;
    observerEntry.restorePublication(observerCursor, observerConsumed, observerMatched,
        observerTokenCount, observerTokenKind, observerResetMatched);
  }


  // Opt-in packrat memoization (issue #40). Off by default — default parsing is unaffected.
	private ParseOptions options = ParseOptions.DEFAULT;

	PackratMemoTable packratMemoTable;
	private boolean memoizationPermanentlyDisabled;
	private long memoizationStateVersion;
	private long nextMemoizationStateVersion;

	private final Map<String, List<String>> bindings;

	public final Source source;

	boolean createMetaToken = true;
	
	Map<Name, ParserListener> parserListenerByName = new LinkedHashMap<>();
	
	Map<Name, TransactionListener> listenerByName = new LinkedHashMap<>();
	private final Set<TransactionListener> memoizationTransparentTransactionListeners =
		Collections.newSetFromMap(new IdentityHashMap<>());

	final Deque<TransactionElement> tokenStack = new ArrayDeque<TransactionElement>();

	//FIXME change store to ScopeTree
	public Map<ChoiceInterface, Parser> chosenParserByChoice = new HashMap<>();
	
	//FIXME change store to ScopeTree
	public Map<NonOrdered, Parsers> orderedParsersByNonOrdered = new HashMap<>();

	/** Records choice metadata in the current transaction so an enclosing rollback removes it. */
	public void choose(ChoiceInterface choice, Parser parser) {
        requireParseHealthy();
        if (observerBoundaryActive) observerStateBoundary().recordChosenParser(choice, chosenParserByChoice.get(choice));
		getCurrent().recordChosenParser(choice, chosenParserByChoice.get(choice));
		chosenParserByChoice.put(choice, parser);
	}

	/** Records interleave ordering in the current transaction so an enclosing rollback removes it. */
	public void order(NonOrdered nonOrdered, Parsers parsers) {
        requireParseHealthy();
        if (observerBoundaryActive) observerStateBoundary().recordOrderedParsers(nonOrdered, orderedParsersByNonOrdered.get(nonOrdered));
		getCurrent().recordOrderedParsers(nonOrdered, orderedParsersByNonOrdered.get(nonOrdered));
		orderedParsersByNonOrdered.put(nonOrdered, parsers);
	}
	
	Map<Parser, Map<Name, Object>> scopeTreeMapByParser = new HashMap<>();
	
	Map<Name, Object> globalScopeTreeMap = new HashMap<>();

    private final List<TransactionalState> transactionalStates = new ArrayList<>();
    private final Set<TransactionElement> transactionalFrames =
        Collections.newSetFromMap(new IdentityHashMap<>());
    private boolean transactionMetricsEnabled;
    private long transactionsOpened;
    private long transactionsCommitted;
    private long transactionsRolledBack;
    private long nonemptyPayloadSnapshots;
    private long emptyPayloadCheckpoints;
    private long copyOnWriteDeepCopies;

    /**
     * Register an owner before its first mutation. Registration lasts for this
     * context's lifetime; registering the same instance again is harmless.
     * There is deliberately no unregister operation while snapshots may refer to it.
     * Late registration of an ordinary owner captures the current baseline in every
     * open transaction and active observer rollback owner, so a parent rollback
     * also undoes a committed child's first use of the state. Mutation-aware owners defer that work until
     * {@link #beforeTransactionalStateMutation(TransactionalState)}.
     * Owners must obey {@link TransactionalState#checkpoint()}'s no-throw contract.
     */
    public void registerTransactionalState(TransactionalState state) {
        requireParseHealthy();
        java.util.Objects.requireNonNull(state, "state");
        if (transactionalStates.stream().anyMatch(existing -> existing == state)) return;
        transactionalStates.add(state);
        if (false == state instanceof MutationAwareTransactionalState) {
            if (observerBoundaryActive) observerStateBoundary();
            transactionalFrames.forEach(frame -> checkpointState(frame, state));
        }
    }

    /**
     * Installs this owner's rollback snapshot in every open transaction, once per
     * frame, including the active root observer boundary. Mutation-aware owners
     * must call this immediately before each mutation.
     */
    public void beforeTransactionalStateMutation(TransactionalState state) {
        requireParseHealthy();
        java.util.Objects.requireNonNull(state, "state");
        if (false == state instanceof MutationAwareTransactionalState) {
            throw new IllegalArgumentException("state is not mutation-aware");
        }
        if (transactionalStates.stream().noneMatch(existing -> existing == state)) {
            throw new IllegalStateException("transactional state is not registered");
        }
        if (observerBoundaryActive) observerStateBoundary();
        transactionalFrames.forEach(frame -> checkpointState(frame, state));
    }

    void checkpointTransactionalState(TransactionElement frame) {
        if (packratMemoTable != null) {
            observeMemoCursor(frame.getPosition(TokenKind.consumed).value());
        }
        recordMemoTransactionBegin();
        transactionalFrames.add(frame);
        frame.saveMemoizationStateVersion(memoizationStateVersion);
        for (TransactionalState state : transactionalStates) {
            if (false == state instanceof MutationAwareTransactionalState) checkpointState(frame, state);
        }
        if (transactionMetricsEnabled) transactionsOpened++;
    }

    void finishTransactionalState(TransactionElement frame, boolean restore) {
        if ((observerFailure != null || parseLimitFailure != null) && !transactionalFrames.contains(frame)) return;
        transactionalFrames.remove(frame);
        long savedMemoizationStateVersion = frame.takeMemoizationStateVersion();
        if (restore) {
            frame.restoreState();
            memoizationStateVersion = savedMemoizationStateVersion;
        }
        if (transactionMetricsEnabled) {
            if (restore) transactionsRolledBack++;
            else transactionsCommitted++;
            if (frame.hasStateCheckpoints()) nonemptyPayloadSnapshots++;
            else emptyPayloadCheckpoints++;
        }
        recordMemoTransactionFinish(restore
            ? MemoTransactionEvent.ROLLBACK : MemoTransactionEvent.COMMIT);
        if (observerFailure == null && observerExplicitTransaction) releaseObserverBoundaryIfIdle();
    }

    /**
     * Bounds the memo live set by dropping entries the parse is very unlikely to reach again
     * (#276 round 4). Called on every transaction begin, which is the one place where no memo
     * insertion for a just-finished rule is still pending.
     *
     * <p>The exact invariant would be the <em>committed frontier</em>: the smallest consumed
     * cursor among the open transactions. Transactions nest and {@link Transaction#begin} copies
     * the enclosing cursor, so those cursors are non-decreasing from the bottom of the stack up,
     * and every future probe starts at or above the smallest of them — a rollback returns the
     * cursor to some still-open transaction and consuming only moves it forward. The frontier is
     * therefore the cursor of the bottom-most open transaction, which is this context's own root
     * element: it is created at position 0, is never popped, and only takes the outermost
     * parser's end cursor when the whole parse finishes — measured over a 20 KB parse it stays at
     * 0 throughout. Excluding it leaves the outermost <em>parser</em> transaction, which does
     * advance but lags the cursor by 4,622 positions on average and 13,292 at worst on that same
     * input, because a parent's cursor only moves when a direct child commits. The sound frontier
     * is exact and far looser than what the grammar actually needs: over the same parse, no memo
     * hit ever reached further back than 78 positions.
     *
     * <p>What does advance is the cursor itself, so the table keeps a window of positions behind
     * its high-water mark instead. That is a measured bound, not a proof, so it is guarded:
     * <ul>
     *   <li>Eviction cannot change a parse result. {@link PackratMemoTable#lookup} is a pure
     *       cache probe; a miss re-parses the rule, and both {@code replayMemoTransactionEvents}
     *       and {@code replayFailureDiagnostic} exist only to make a hit indistinguishable from
     *       that re-parse. Nothing outside the table references an entry, and late
     *       {@link #registerTransactionalState} is unaffected because a re-parse records the real
     *       transaction events rather than replaying stored ones.</li>
     *   <li>Only the hit rate is at risk, and the table counts every probe that lands below its
     *       watermark and widens the window past twice the observed look-back. A grammar that
     *       backtracks further than the window therefore pays a geometric series of re-parses and
     *       then behaves exactly as before, rather than losing hits for the rest of the parse.</li>
     *   <li>Failure and success entries are treated alike, and the key's matched position and
     *       state version are ignored: only the consumed start position is compared, and a
     *       probe's consumed position is the cursor itself.</li>
     * </ul>
     */
    private void observeMemoCursor(int cursor) {
        packratMemoTable.observeCursor(cursor);
    }

    private void checkpointState(TransactionElement frame, TransactionalState state) {
        if (frame.checkpointStateIfAbsent(state) && transactionMetricsEnabled) {
            copyOnWriteDeepCopies++;
        }
    }

    /**
     * Enables and resets low-overhead transaction counters. Call before parsing.
     * A nonempty/empty payload is counted when a transaction finishes, according
     * to whether its frame acquired any registered-state rollback snapshot.
     * Deep copies count actual owner {@link TransactionalState#checkpoint()}
     * invocations, including eager compatibility owners and root observer checkpoints.
     */
    public void enableTransactionMetrics() {
        if (tokenStack.size() != 1) {
            throw new IllegalStateException("transaction metrics must be enabled outside a transaction");
        }
        transactionMetricsEnabled = true;
        transactionsOpened = 0;
        transactionsCommitted = 0;
        transactionsRolledBack = 0;
        nonemptyPayloadSnapshots = 0;
        emptyPayloadCheckpoints = 0;
        copyOnWriteDeepCopies = 0;
    }

    /** Returns a stable snapshot without disabling collection. */
    public TransactionMetrics snapshotTransactionMetrics() {
        return new TransactionMetrics(transactionsOpened, transactionsCommitted,
            transactionsRolledBack, nonemptyPayloadSnapshots, emptyPayloadCheckpoints,
            copyOnWriteDeepCopies);
    }

    // Null until enabled: the only cost of the disabled hook is this check per predictive choice.
    private java.util.Map<String, long[]> predictiveChoiceMetrics;

    /**
     * Enables and resets the counters of {@link PredictiveChoiceMetrics}. Call before parsing.
     * Every evaluated candidate has to be seen, so FIRST-set candidate exclusion is off from then
     * on. Results, tokens, captures, scopes and diagnostics do not change.
     */
    public void enablePredictiveChoiceMetrics() {
        if (tokenStack.size() != 1) {
            throw new IllegalStateException("predictive choice metrics must be enabled outside a transaction");
        }
        predictiveChoiceMetrics = new java.util.TreeMap<>();
    }

    /** One entry per evaluated predictive choice rule, by name; empty before enabling. */
    public java.util.List<PredictiveChoiceMetrics> snapshotPredictiveChoiceMetrics() {
        if (predictiveChoiceMetrics == null) return java.util.List.of();
        return predictiveChoiceMetrics.entrySet().stream().map(entry -> {
            long[] counts = entry.getValue();
            return new PredictiveChoiceMetrics(entry.getKey(),
                counts[0], counts[1], counts[2], counts[3], counts[4], counts[5]);
        }).toList();
    }

    public boolean isPredictiveChoiceMetricsEnabled() {
        return predictiveChoiceMetrics != null;
    }

    /** Counts one evaluation; called by the predictive choice itself, only while enabled. */
    public void recordPredictiveChoice(
            Parser choice, int alternatives, int selected, boolean succeeded, boolean fullRetry) {
        long[] counts = predictiveChoiceMetrics.computeIfAbsent(
            org.unlaxer.parser.GrammarRule.nameOf(choice), rule -> new long[6]);
        int pruned = selected == 0 ? 0 : alternatives - selected;
        counts[0]++;
        counts[1] += alternatives;
        counts[2] += selected;
        counts[3] += pruned;
        if (pruned > 0 && succeeded && !fullRetry) counts[4]++;
        if (fullRetry) counts[5]++;
    }

    /** Marks a mutation of parser-visible state covered by the safe memoization contract. */
    public void markMemoizationStateChanged() {
        nextMemoizationStateVersion = Math.incrementExact(nextMemoizationStateVersion);
        memoizationStateVersion = nextMemoizationStateVersion;
    }

    public long getMemoizationStateVersion() {
        return memoizationStateVersion;
    }
	
	Collection<AdditionalCommitAction> actions;

  final Deque<ParseFrame> parseFrames = new ArrayDeque<ParseFrame>();
  /*
   * Fixed for the session by the constructor. DETAILED_ON_FAILURE reads none of the syntax
   * diagnostics state, so every hot-path check below is a final-field load rather than an enum
   * comparison through the options object.
   */
  private final boolean deferredDiagnostics;
  /*
   * Under DETAILED_ON_FAILURE every reader of a ParseFrame returns early, and the only value
   * endParse still needs (when explicit trial recording is on) is the frame's start offset.
   * Keeping those offsets in an int stack removes one ParseFrame per rule evaluation — 888,979
   * of them in a single complex-x64 parse — without changing what a trial record reports. (#263)
   */
  private int[] deferredFrameStarts = new int[64];
  private int deferredFrameDepth;
  int farthestConsumedOffset = 0;
  int farthestMatchedOffset = 0;
  int maxReachedOffset = 0;
  int farthestFailureOffset = -1;
  StackSnapshot maxReachedStackElements = StackSnapshot.EMPTY;
  StackSnapshot farthestFailureStackElements = StackSnapshot.EMPTY;
  /*
   * Rule-stack state (#703), created by the first DETAILED parse frame or memo replay that needs
   * it. One reference on the context, so DETAILED_ON_FAILURE contexts allocate nothing for it.
   */
  private RuleStackState ruleState;

  private static final class RuleStackState {
    /*
     * The selected failed GrammarRule invocation: offset is its reach, the farthest failure
     * registered while it was open, elements the parse stack at its end, itself included, and
     * depth its rule frames. The farthest reach wins, then the most rule frames, then the
     * earliest. Only rule invocations compete, so failures inside composite tokens and
     * whitespace delimiters (which Rust's atomic tokens and trivia never record) cannot select
     * a different stack.
     */
    int offset = -1;
    StackSnapshot elements;
    int depth;
    /*
     * GrammarRule frames from the root up to each open parse frame, root first, so a
     * candidate's rule depth and a memo frame's base are read in O(1) instead of walking the
     * stack. Kept here so ParseFrame and StackSnapshot keep their former size.
     */
    int[] openDepths = new int[64];
    /* Outcome of the last outermost parse: the rule stack explains failed parses only. */
    boolean lastParseSucceeded;
    /*
     * Grammar rules a raised failure has propagated out of, outermost first. Read only while
     * raisedFailure is non-null, so clearing that field makes the trail stale; raise() starts a
     * new one.
     */
    RaisedRule raised;

    void select(int reach, StackSnapshot snapshot, int ruleDepth) {
      offset = reach;
      elements = snapshot;
      depth = ruleDepth;
    }
  }

  private RuleStackState ruleState() {
    RuleStackState state = ruleState;
    if (state == null) {
      state = new RuleStackState();
      ruleState = state;
    }
    return state;
  }
  /*
   * Where expected hints come from at the farthest failure, in first-seen order. Hints are
   * expanded from these sources only when diagnostics are requested; see ExpectedSources.
   */
  private final ExpectedSources expectedAtFarthestFailure = new ExpectedSources();
  /*
   * Hint candidates depend only on the parser graph and each TerminalSymbol's display texts,
   * which are fixed for the life of a parse, so they are computed once per parser instance.
   */
  private final Map<Parser, List<ParseFailureDiagnostics.ExpectedHintCandidate>> hintCandidatesByParser =
      new IdentityHashMap<>();
  private final Map<Parser, java.util.Optional<ParseFailureDiagnostics.ExpectedHintCandidate>> terminalHintByParser =
      new IdentityHashMap<>();
  /* Open TerminalSymbol frames, innermost first, so the deepest terminal hint needs no stack scan. */
  private final Deque<ParseFrame> terminalFrames = new ArrayDeque<>();

  // Trial recording for enriched parse failure diagnostics
  private List<ParseFailureDiagnostics.TrialRecord> trialHistory = new ArrayList<>();
  private boolean recordingTrials = false;

  // Present only while an exact generated safe rule is being evaluated with memoization enabled.
  private final Deque<FailureDiagnostic> memoDiagnosticFrames = new ArrayDeque<>();
  /*
   * Transaction replay is semantic state, so it remains active without syntax diagnostics. The
   * open frames are an explicit array rather than a Deque because both recorders below walk them
   * on every transaction begin and finish — 1,684,972 walks in one complex-x64 parse — and a
   * Deque allocates an iterator for each walk. A frame's transactionBaseDepth cannot fall below
   * that of the frame enclosing it, so the array is sorted by depth and the walk stops at the
   * first frame that sits above the transaction being recorded. (perf #263)
   */
  private FailureDiagnostic[] memoTransactionFrames = new FailureDiagnostic[16];
  private int memoTransactionFrameCount;

	public ParseContext(Source source, ParseContextEffector... parseContextEffectors) {
		this(source, ParseOptions.DEFAULT, parseContextEffectors);
	}

	private ParseContext(Source source, ParseOptions options,
			ParseContextEffector... parseContextEffectors) {
		this(source, options, Map.of(), parseContextEffectors);
	}

	private ParseContext(Source source, ParseOptions options, Map<String, ? extends List<String>> bindings,
			ParseContextEffector... parseContextEffectors) {
		if (bindings.isEmpty()) {
			this.bindings = Map.of();
		} else {
			var snapshot = new java.util.HashMap<String, List<String>>();
			bindings.forEach((key, values) -> snapshot.put(java.util.Objects.requireNonNull(key), List.copyOf(values)));
			this.bindings = Map.copyOf(snapshot);
		}
	  parseContextByThread.set(this);
	  if(source.sourceKind() != SourceKind.root) {
	    throw new IllegalArgumentException();
	  }
		this.options = java.util.Objects.requireNonNull(options, "options").resolveDiagnostics(false);
		this.deferredDiagnostics =
			this.options.diagnostics() == ParseOptions.Diagnostics.DETAILED_ON_FAILURE;
		if (options.memoization() == Memoization.SAFE_FAILURES) {
			this.packratMemoTable = new PackratMemoTable();
		}
		this.source = source;
		actions = new ArrayList<>();
		tokenStack.add(new TransactionElement(new ParserCursor(source.positionResolver())));

		for (ParseContextEffector parseContextEffector : parseContextEffectors) {
			parseContextEffector.effect(this);
		}
		onOpen(this);
	}

	/** Creates a session with AUTO resolved to DETAILED before listener {@code onOpen} callbacks. */
	public static ParseContext withOptions(Source source, ParseOptions options,
			ParseContextEffector... effectors) {
		return new ParseContext(source, options, effectors);
	}

	/** Creates an immutable, parse-local snapshot before effectors and onOpen callbacks run.
	 * Values retain their order and duplicates; absent keys return an empty list.
	 * No binding can be replaced during this context's lifetime.
	 */
	public static ParseContext withBindings(Source source, Map<String, ? extends List<String>> bindings,
			ParseOptions options, ParseContextEffector... effectors) {
		return new ParseContext(source, options, bindings, effectors);
	}

	/** Validates and fixes all name snapshots before effectors and listeners run. */
	public static ParseContext withNameSnapshots(Source source, List<NameSnapshot> snapshots,
			ParseOptions options, ParseContextEffector... effectors) {
		return withBindings(source, NameSnapshot.bindingsOf(snapshots), options, effectors);
	}

	/** Read-only external data, independent of captures and transactional state. */
	public List<String> bindingValues(String name) {
		return bindings.getOrDefault(java.util.Objects.requireNonNull(name), List.of());
	}

	
	@Override
	public Deque<TransactionElement> getTokenStack(){
		return tokenStack;
	}

	/**
	 * Compatibility adapter for safe failure and success memoization. Prefer
	 * {@code ParseContext.withOptions(source, ParseOptions.withMemoization(Memoization.SAFE_FAILURES))}.
	 */
	@Deprecated
	public void enableMemoize() {
		this.options = options.withMemoizationPolicy(Memoization.SAFE_FAILURES);
		if (this.packratMemoTable == null) {
			this.packratMemoTable = new PackratMemoTable();
		}
	}

	/** The incremental parse this context runs, or null (#1062). */
	IncrementalParseContext incremental() {
		return null;
	}

	public boolean isMemoizeEnabled() {
		return options.memoization() == Memoization.SAFE_FAILURES;
	}

	/** Memo hits must not skip callbacks, persistent actions, or trial recording. */
	public boolean isMemoizationSessionSafe() {
		if (memoizationPermanentlyDisabled || false == isMemoizeEnabled()) return false;
		if (false == parserListenerByName.isEmpty()
				|| hasOpaqueTransactionListener()
				|| false == actions.isEmpty()
				|| recordingTrials) {
			disableMemoizationPermanently();
			return false;
		}
		return true;
	}

	/** Runs on every memo probe, so this is a plain loop rather than a Stream pipeline. */
	private boolean hasOpaqueTransactionListener() {
		if (listenerByName.isEmpty()) return false;
		for (TransactionListener listener : listenerByName.values()) {
			if (false == memoizationTransparentTransactionListeners.contains(listener)) return true;
		}
		return false;
	}

    private boolean semanticCandidateObserver;
    /** Context-dependent semantic predicates may observe candidates discarded by memo/FIRST. */
    public void disableSpeculativeOptimizations() {
        semanticCandidateObserver = true;
        disableMemoizationPermanently();
    }

	private void disableMemoizationPermanently() {
		memoizationPermanentlyDisabled = true;
	}

	/*
	 * FIRST-set candidate exclusion (#292) removes a candidate's whole evaluation - its transaction,
	 * its token, its memo probes and its failure record - so every observer of those evaluations has
	 * to switch it off. Syntax diagnostics observe each failed candidate, so exclusion is confined to
	 * DETAILED_ON_FAILURE, where registerFailureCandidate records nothing at all; a caller that needs
	 * a failure explained re-parses in a fresh DETAILED context, which sees every candidate as before.
	 */
	private static final boolean CANDIDATE_EXCLUSION_AVAILABLE =
			false == Boolean.getBoolean("unlaxer.parser.firstSetExclusion.disabled");

	/** Whether a choice or repetition may skip a candidate whose FIRST set excludes the next input. */
	public boolean isCandidateExclusionEnabled() {
		if (semanticCandidateObserver || predictiveChoiceMetrics != null
				|| false == CANDIDATE_EXCLUSION_AVAILABLE || false == deferredDiagnostics || recordingTrials) {
			return false;
		}
		return parserListenerByName.isEmpty() && actions.isEmpty()
				&& false == hasOpaqueTransactionListener();
	}

	/** The code point the given cursor is on, or {@code -1} at end of input. Allocates nothing. */
	public int lookaheadCodePoint(TokenKind tokenKind) {
		return source.codePointValueAt(getPosition(tokenKind).value());
	}

	@Override
	public void addParserListener(Name name, ParserListener parserListener) {
		disableMemoizationPermanently();
		ParserListenerContainer.super.addParserListener(name, parserListener);
	}

	@Override
	public void addTransactionListener(Name name, TransactionListener listener) {
		disableMemoizationPermanently();
		Transaction.super.addTransactionListener(name, listener);
	}

	/**
	 * Registers an observational listener whose callbacks may be skipped for memoized parser work.
	 * The listener must not mutate parser-visible state, diagnostics, tokens, or application state.
	 */
	public void addMemoizationTransparentTransactionListener(
			Name name, TransactionListener listener) {
		java.util.Objects.requireNonNull(listener, "listener");
		memoizationTransparentTransactionListeners.add(listener);
		Transaction.super.addTransactionListener(name, listener);
	}

	/** Returns the effective options, with AUTO already resolved to DETAILED. */
	public ParseOptions getOptions() { return options; }

	public PackratMemoTable getPackratMemoTable() {
		return packratMemoTable;
	}

	/** Deprecated compatibility effector; it enables generated safe failures and safe successes. */
	@Deprecated
	public static ParseContextEffector memoize() {
		return ParseContext::enableMemoize;
	}

	@Override
	public void close() {
	  parseContextByThread.set(null);
    if (parseLimitFailure != null || observerFailure != null) {
      // A resource or observer abort bypasses parser returns. Restore owned state without inventing
      // normal parser/listener success or rollback notifications while unwinding.
      while (tokenStack.size() > 1) {
        TransactionElement frame = tokenStack.pollFirst();
        frame.restoreSelectionChanges(chosenParserByChoice, orderedParsersByNonOrdered);
        finishTransactionalState(frame, true);
      }
      parseFrames.clear();
      terminalFrames.clear();
      memoDiagnosticFrames.clear();
      deferredFrameDepth = 0;
    }
		if (tokenStack.size() != 1) {
			throw new IllegalStateException("transaction nest is illegal. check source code.");
		}
        while (observerBoundaryActive) releaseObserverBoundary();
        if (observerFailure == null) onClose(this);
	}

  // --- Trial recording API ---

  public void startTrialRecording() {
    disableMemoizationPermanently();
    recordingTrials = true;
    trialHistory.clear();
  }

  public void stopTrialRecording() {
    recordingTrials = false;
  }

  public List<ParseFailureDiagnostics.TrialRecord> getTrialHistory() {
    return Collections.unmodifiableList(trialHistory);
  }

  /**
   * Rule-stack state of a memo diagnostic frame (#703), created only once it holds something.
   * {@code offset} and {@code elements} are the failed GrammarRule invocation selected inside the
   * frame (its reach and its absolute parse stack); {@code raised}, for failure memo entries only,
   * the rules a raised failure left inside the memoized parser.
   */
  static final class RuleSelection {
    int offset = -1;
    StackSnapshot elements;
    // GrammarRule frames of elements, and those below the memo frame's base when it was stored.
    int depth;
    int baseDepth;
    RaisedRule raised;

    RuleSelection copy() {
      RuleSelection copy = new RuleSelection();
      copy.offset = offset;
      copy.elements = elements;
      copy.depth = depth;
      copy.baseDepth = baseDepth;
      copy.raised = raised;
      return copy;
    }

    /** Whether a candidate reaching {@code reach} with {@code ruleDepth} rule frames replaces this one. */
    boolean replacedBy(int reach, int ruleDepth) {
      return elements == null || reach > offset || reach == offset && ruleDepth > depth;
    }

    void select(int reach, StackSnapshot snapshot, int ruleDepth, int frameBaseDepth) {
      offset = reach;
      elements = snapshot;
      depth = ruleDepth;
      baseDepth = frameBaseDepth;
    }
  }

  static RuleSelection rules(FailureDiagnostic diagnostic) {
    RuleSelection rules = diagnostic.rules;
    if (rules == null) {
      rules = new RuleSelection();
      diagnostic.rules = rules;
    }
    return rules;
  }

  private static StackSnapshot ruleElements(FailureDiagnostic diagnostic) {
    return diagnostic.rules == null ? null : diagnostic.rules.elements;
  }

  /**
   * Rule-local diagnostics retained for safe failures and successes; state hooks replay on failures.
   *
   * <p>Only the innermost open frame is updated while parsing; when a frame is popped it is
   * merged into its parent (see {@link #discardMemoDiagnosticFrame}). The stack snapshots are
   * therefore kept absolute (root frame first) and the rule-local suffix is taken from
   * {@link #stackBaseDepth} when the frame is memoized or replayed. Because the merge is a
   * max-union whose order matches the contiguous interval a child occupies in its parent, the
   * result equals recording every event into every open frame.
   */
  public static final class FailureDiagnostic {
    int stackBaseDepth;
    int memoParseDepth;
    /** Deepest active parse depth inside this frame, including replayed results. */
    int memoDeepestDepth;
    int transactionBaseDepth;
    int farthestConsumedOffset;
    int farthestMatchedOffset;
    int maxReachedOffset;
    int farthestFailureOffset = -1;
    StackSnapshot maxReachedStackElements = StackSnapshot.EMPTY;
    StackSnapshot farthestFailureStackElements = StackSnapshot.EMPTY;
    // Rule-stack state (#703); one reference, so frames without one keep their former size.
    RuleSelection rules;
    /*
     * A memoized frame stays reachable until the parse ends — 102,054 of them in one complex-x64
     * parse — so an eagerly built empty container is retained live per memo entry. Under
     * DETAILED_ON_FAILURE no expected source and no trial is ever recorded, so both stay absent;
     * transaction events are recorded in a byte array because a frame holds 3.7 of them on
     * average and an ArrayList costs its own header plus a ten-slot Object[]. (perf #263)
     */
    private ExpectedSources expected;
    private List<ParseFailureDiagnostics.TrialRecord> trials;
    // ArrayList.clear() retains storage when an active diagnostic snapshot is restored.
    private int trialCapacityHighWater;
    private byte[] transactionEvents;
    private int transactionEventCount;

    /** The expected sources, creating the container for the first source recorded into it. */
    ExpectedSources expected() {
      ExpectedSources sources = expected;
      if (sources == null) {
        sources = new ExpectedSources();
        expected = sources;
      }
      return sources;
    }

    /** The expected sources of a frame that is only read, without creating anything. */
    ExpectedSources expectedOrEmpty() {
      return expected == null ? ExpectedSources.EMPTY : expected;
    }

    /** The trial records, creating the list for the first trial recorded into it. */
    List<ParseFailureDiagnostics.TrialRecord> trials() {
      List<ParseFailureDiagnostics.TrialRecord> records = trials;
      if (records == null) {
        records = new ArrayList<>();
        trials = records;
      }
      return records;
    }

    /** The trial records of a frame that is only read, without creating anything. */
    List<ParseFailureDiagnostics.TrialRecord> trialsOrEmpty() {
      return trials == null ? List.of() : trials;
    }

    void addTransactionEvent(MemoTransactionEvent event) {
      byte[] events = transactionEvents;
      if (events == null) {
        events = new byte[4];
        transactionEvents = events;
      } else if (transactionEventCount == events.length) {
        events = Arrays.copyOf(events, transactionEventCount * 2);
        transactionEvents = events;
      }
      events[transactionEventCount++] = (byte) event.ordinal();
    }
  }

  /**
   * The parsers whose failure, and the innermost TerminalSymbols under which they failed, would
   * have contributed expected hints at a failure frontier. Kept in first-seen order without
   * duplicates. Expanding a source is deterministic (candidate lists are cached per parser), so
   * materializing hints from the sources on demand yields exactly the hint order that appending
   * every hint at failure time used to produce, at the cost of one identity-set insertion per
   * failure instead of one hash insertion per hint per open frame.
   */
  static final class ExpectedSources {
    /** Read-only stand-in for a frame that recorded nothing; never mutated. */
    static final ExpectedSources EMPTY = new ExpectedSources();
    private static final Parser[] NO_PARSERS = new Parser[0];
    private static final boolean[] NO_KINDS = new boolean[0];
    /**
     * Below this many entries an identity scan of the entry array beats any index: the entries
     * are contiguous references, so a frame that only ever records a handful of parsers — most
     * of them — never allocates an index at all.
     */
    private static final int INDEX_THRESHOLD = 16;

    /** Entries in first-seen order, without duplicates of the same (parser, kind) pair. */
    private Parser[] parsers = NO_PARSERS;
    private boolean[] terminal = NO_KINDS;
    private int size;
    /*
     * Open-addressed identity index over (parser, kind); a slot holds an entry index plus one,
     * 0 meaning empty. It replaces the two IdentityHashMap-backed sets this class used to keep:
     * those were 13% of a parse's allocation at complex-x64 (an IdentityHashMap holds key and
     * value in adjacent slots and resizes as the frontier's parser set grows), and one open
     * int[] at load factor 1/2 does the same job. The index only matters while entries are being
     * added, so releaseIndexes() still drops it when a frame becomes read-only. (perf #276)
     */
    private int[] index;

    int size() {
      return size;
    }

    Parser parserAt(int entryIndex) {
      return parsers[entryIndex];
    }

    boolean isTerminalAt(int entryIndex) {
      return terminal[entryIndex];
    }

    void clear() {
      size = 0;
      index = null;
    }

    /** Drops the de-dup index of sources that are only going to be read from here on. */
    void releaseIndexes() {
      index = null;
    }

    /** Records that {@code parser} failed at the frontier; its hint candidates are expanded later. */
    void addFailed(Parser parser) {
      add(parser, false);
    }

    /** Records the innermost open TerminalSymbol at a frontier failure. */
    void addTerminal(Parser parser) {
      add(parser, true);
    }

    void addAll(ExpectedSources other) {
      int count = other.size;
      if (count == 0) {
        return;
      }
      if (size == 0) {
        /*
         * The dominant merge is into a frame whose own frontier was just cleared because the
         * child reached further. There is nothing to de-duplicate against and the child is
         * already duplicate-free, so the entries are copied wholesale and no index is built.
         */
        ensureEntryCapacity(count);
        System.arraycopy(other.parsers, 0, parsers, 0, count);
        System.arraycopy(other.terminal, 0, terminal, 0, count);
        size = count;
        index = null;
        return;
      }
      // One growth and at most one index build for the whole merge instead of one per entry.
      reserve(size + count);
      for (int i = 0; i < count; i++) {
        add(other.parsers[i], other.terminal[i]);
      }
    }

    void copyFrom(ExpectedSources other) {
      clear();
      addAll(other);
    }

    private void add(Parser parser, boolean terminalKind) {
      if (contains(parser, terminalKind)) {
        return;
      }
      ensureEntryCapacity(size + 1);
      parsers[size] = parser;
      terminal[size] = terminalKind;
      size++;
      if (index != null) {
        if ((size + 1) * 2 > index.length) buildIndex();
        else insert(size);
      } else if (size >= INDEX_THRESHOLD) {
        buildIndex();
      }
    }

    private boolean contains(Parser parser, boolean terminalKind) {
      int[] table = index;
      if (table == null) {
        for (int i = 0; i < size; i++) {
          if (parsers[i] == parser && terminal[i] == terminalKind) return true;
        }
        return false;
      }
      int mask = table.length - 1;
      for (int slot = slotOf(parser, terminalKind, mask); ; slot = (slot + 1) & mask) {
        int entry = table[slot];
        if (entry == 0) return false;
        if (parsers[entry - 1] == parser && terminal[entry - 1] == terminalKind) return true;
      }
    }

    private void ensureEntryCapacity(int needed) {
      if (needed <= parsers.length) {
        return;
      }
      int capacity = Math.max(4, parsers.length);
      while (capacity < needed) capacity <<= 1;
      parsers = Arrays.copyOf(parsers, capacity);
      terminal = Arrays.copyOf(terminal, capacity);
    }

    /** Sizes the entry arrays and, if it will be needed, the index for {@code needed} entries. */
    private void reserve(int needed) {
      ensureEntryCapacity(needed);
      if (needed >= INDEX_THRESHOLD && (index == null || (needed + 1) * 2 > index.length)) {
        buildIndex(needed);
      }
    }

    private void buildIndex() {
      buildIndex(size);
    }

    private void buildIndex(int expectedSize) {
      int capacity = 4;
      while (capacity < (expectedSize + 1) * 2) capacity <<= 1;
      index = new int[capacity];
      for (int entry = 1; entry <= size; entry++) {
        insert(entry);
      }
    }

    /** Places an existing entry in the index; the caller guarantees a free slot exists. */
    private void insert(int entry) {
      int[] table = index;
      int mask = table.length - 1;
      int slot = slotOf(parsers[entry - 1], terminal[entry - 1], mask);
      while (table[slot] != 0) slot = (slot + 1) & mask;
      table[slot] = entry;
    }

    private static int slotOf(Parser parser, boolean terminalKind, int mask) {
      int hash = System.identityHashCode(parser) * 0x9E3779B9;
      if (terminalKind) hash ^= 0x7ED55D16;
      return (hash ^ (hash >>> 16)) & mask;
    }
  }

  private enum MemoTransactionEvent { BEGIN, COMMIT, ROLLBACK }

  /** {@code values()} copies its array on every call, and the replay reads it per event. */
  private static final MemoTransactionEvent[] MEMO_TRANSACTION_EVENTS = MemoTransactionEvent.values();

  /** Snapshot used only to discard diagnostics from successful negative lookahead speculation. */
  public static final class DiagnosticSpeculation {
    private final FailureDiagnostic global;
    private final Map<FailureDiagnostic, FailureDiagnostic> active = new IdentityHashMap<>();
    // The open frame and its reach (#703); its ancestors learn of failures only when it ends.
    private final ParseFrame open;
    private final int openReach;

    private DiagnosticSpeculation(ParseContext context) {
      global = context.globalFailureDiagnostic();
      for (FailureDiagnostic frame : context.memoDiagnosticFrames) active.put(frame, copyOf(frame));
      open = context.parseFrames.peekFirst();
      openReach = open == null ? -1 : open.reach;
    }
  }

  public DiagnosticSpeculation beginDiagnosticSpeculation() {
    return new DiagnosticSpeculation(this);
  }

  public void discardDiagnosticSpeculation(DiagnosticSpeculation speculation) {
    restoreGlobalFailureDiagnostic(speculation.global);
    if (speculation.open != null) speculation.open.reach = speculation.openReach;
    for (Map.Entry<FailureDiagnostic, FailureDiagnostic> entry : speculation.active.entrySet()) {
      restoreFailureDiagnostic(entry.getKey(), entry.getValue());
    }
  }

  /**
   * Evaluate a pure PEG assertion. Unlike Classic MatchOnly, this publishes no
   * token or cursor movement. Child callbacks must obey the ordinary registered
   * transactional-state contract; external I/O is not rolled back.
   */
  public Parsed parsePegAssertion(Parser owner, Parser child, boolean positive) {
    enterParserCall();
    try {
      startParse(owner, this, TokenKind.consumed, false);
      DiagnosticSpeculation diagnostics = beginDiagnosticSpeculation();
      ParseFrame frame = parseFrames.peekFirst();
      int consumed = frame == null ? 0 : frame.maxConsumedOffset;
      int matched = frame == null ? 0 : frame.maxMatchedOffset;
      int tokensBefore = tokenStack.size();
      int framesBefore = parseFrames.size();
      int terminalsBefore = terminalFrames.size();
      int deferredBefore = deferredFrameDepth;
      int diagnosticsBefore = memoDiagnosticFrames.size();
      int transactionFramesBefore = memoTransactionFrameCount;
      boolean completed = false;
      boolean succeeded;
      try {
        begin(owner);
        Parsed childParsed = child.parse(this, TokenKind.consumed, false);
        // A committed or labeled child failure fails either polarity and propagates (#700).
        succeeded = childParsed.isSucceeded() == positive && raisedFailure == null;
        rollback(owner);
        completed = true;
      } catch (RuntimeException | Error failure) {
        failParserCall(failure);
        throw failure;
      } finally {
        if (parserCallFailure == null && observerFailure == null && parseLimitFailure == null) {
          // Unwind only frames opened by this assertion if a callback throws. Resource
          // failures remain fatal; do not turn them into successful negative assertions.
          while (tokenStack.size() > tokensBefore) {
            TransactionElement abandoned = tokenStack.pollFirst();
            abandoned.restoreSelectionChanges(chosenParserByChoice, orderedParsersByNonOrdered);
            finishTransactionalState(abandoned, true);
          }
          while (parseFrames.size() > framesBefore) parseFrames.pollFirst();
          while (terminalFrames.size() > terminalsBefore) terminalFrames.pollFirst();
          while (memoDiagnosticFrames.size() > diagnosticsBefore) memoDiagnosticFrames.pollFirst();
          while (memoTransactionFrameCount > transactionFramesBefore) {
            memoTransactionFrames[--memoTransactionFrameCount] = null;
          }
          deferredFrameDepth = deferredBefore;
          if (frame != null) {
            frame.maxConsumedOffset = consumed;
            frame.maxMatchedOffset = matched;
            frame.snapshot = null;
          }
          if (!completed) {
            if (frame != null && parseFrames.peekFirst() == frame) parseFrames.pollFirst();
            if (frame != null && terminalFrames.peekFirst() == frame) terminalFrames.pollFirst();
            if (deferredDiagnostics) deferredFrameDepth--;
            releaseObserverBoundaryIfIdle();
          }
        }
      }
      if (succeeded) discardDiagnosticSpeculation(diagnostics);
      Parsed result = succeeded ? Parsed.SUCCEEDED : Parsed.FAILED;
      endParse(owner, result, this, TokenKind.consumed, false);
      return result;
    } catch (RuntimeException | Error failure) {
      failParserCall(failure);
      throw failure;
    } finally {
      leaveParserCall();
    }
  }

  /**
   * Classic MatchOnly publishes the child's tokens and cursor result, while
   * restoring registered semantic state. Unlike PEG assertions, syntax
   * diagnostics remain visible. A throwing child cannot leave abandoned frames.
   */
  public Parsed parseMatchOnly(Parser owner, Parser child, TokenKind kind, boolean invert) {
    enterParserCall();
    try {
      startParse(owner, this, kind, invert);
      ParseFrame frame = parseFrames.peekFirst();
      int tokensBefore = tokenStack.size();
      int framesBefore = parseFrames.size();
      int terminalsBefore = terminalFrames.size();
      int deferredBefore = deferredFrameDepth;
      int diagnosticsBefore = memoDiagnosticFrames.size();
      int transactionFramesBefore = memoTransactionFrameCount;
      boolean completed = false;
      try {
        begin(owner);
        TransactionElement stateBoundary = getCurrent();
        Parsed parsed = child.parse(this, TokenKind.matchOnly, invert);
        Parsed result;
        if (parsed.isFailed()) {
          rollback(owner);
          result = Parsed.FAILED;
        } else {
          try {
            result = new Parsed(commit(owner, TokenKind.matchOnly));
          } finally {
            if (parserCallFailure == null && observerFailure == null && parseLimitFailure == null) stateBoundary.restoreState();
          }
        }
        endParse(owner, result, this, kind, invert);
        completed = true;
        return result;
      } catch (RuntimeException | Error failure) {
        failParserCall(failure);
        throw failure;
      } finally {
        if (!completed && parserCallFailure == null && observerFailure == null && parseLimitFailure == null) {
          // State owners obey the checkpoint/restore no-throw contract. Keep the
          // original callback or resource exception; do not synthesize callbacks.
          while (tokenStack.size() > tokensBefore) {
            TransactionElement abandoned = tokenStack.pollFirst();
            abandoned.restoreSelectionChanges(chosenParserByChoice, orderedParsersByNonOrdered);
            finishTransactionalState(abandoned, true);
          }
          while (parseFrames.size() > framesBefore) parseFrames.pollFirst();
          while (terminalFrames.size() > terminalsBefore) terminalFrames.pollFirst();
          while (memoDiagnosticFrames.size() > diagnosticsBefore) memoDiagnosticFrames.pollFirst();
          while (memoTransactionFrameCount > transactionFramesBefore) {
            memoTransactionFrames[--memoTransactionFrameCount] = null;
          }
          deferredFrameDepth = deferredBefore;
          if (frame != null && parseFrames.peekFirst() == frame) parseFrames.pollFirst();
          if (frame != null && terminalFrames.peekFirst() == frame) terminalFrames.pollFirst();
          if (deferredDiagnostics) deferredFrameDepth--;
          releaseObserverBoundaryIfIdle();
        }
      }
    } catch (RuntimeException | Error failure) {
      failParserCall(failure);
      throw failure;
    } finally {
      leaveParserCall();
    }
  }

  private CaptureBindings captureBindings;

  private CaptureBindings captureBindings() {
    if (captureBindings == null) captureBindings = new CaptureBindings(this);
    return captureBindings;
  }

  /** Latest general capture; lexical and AST mapping captures use separate stores. */
  public java.util.Optional<org.unlaxer.CapturedValue> captured(String name) {
    java.util.Objects.requireNonNull(name, "name");
    return captureBindings == null ? java.util.Optional.empty() : captureBindings.get(name);
  }

  /** Define an immutable general capture as owned transactional state. */
  public void capture(String name, org.unlaxer.CapturedValue value) {
    java.util.Objects.requireNonNull(value, "value");
    int length = source.codePointLength().value();
    if (value.start() > length || value.provenance() == org.unlaxer.CapturedValue.Provenance.INPUT
        && (value.end() > length || !peek(new CodePointIndex(value.start()),
            new CodePointLength(value.end() - value.start())).sourceAsString().equals(value.text()))) {
      throw new IllegalArgumentException("capture provenance does not belong to this input");
    }
    captureBindings().put(name, value);
  }

  /** Internal transparent capture/scope boundary, including exceptional child cleanup. */
  public Parsed parseCaptureBoundary(Parser owner, Parser child, String binding,
      boolean scoped, TokenKind kind, boolean invert) {
    enterParserCall();
    try {
      startParse(owner, this, kind, invert);
      ParseFrame frame = parseFrames.peekFirst();
      int tokensBefore = tokenStack.size();
      int framesBefore = parseFrames.size();
      int terminalsBefore = terminalFrames.size();
      int deferredBefore = deferredFrameDepth;
      int diagnosticsBefore = memoDiagnosticFrames.size();
      int transactionFramesBefore = memoTransactionFrameCount;
      Runnable restoreScope = scoped ? captureBindings().checkpoint() : null;
      boolean completed = false;
      try {
        begin(owner);
        int anchor = getPosition(kind).value();
        Parsed result = child.parse(this, kind, invert);
        if (result.isFailed()) rollback(owner);
        else {
          if (!scoped) {
            Source capturedSource = result.getTokenOptional().isEmpty() && result.getOriginalTokens().isEmpty()
                ? peek(getPosition(kind), new CodePointLength(0)) : result.getRootToken().source;
            capture(binding, org.unlaxer.CapturedValue.from(capturedSource, source, anchor));
          }
          if (restoreScope != null) restoreScope.run();
          commit(owner, kind);
        }
        endParse(owner, result, this, kind, invert);
        completed = true;
        return result;
      } catch (RuntimeException | Error failure) {
        failParserCall(failure);
        throw failure;
      } finally {
        if (!completed && parserCallFailure == null && observerFailure == null && parseLimitFailure == null) {
          while (tokenStack.size() > tokensBefore) {
            TransactionElement abandoned = tokenStack.pollFirst();
            abandoned.restoreSelectionChanges(chosenParserByChoice, orderedParsersByNonOrdered);
            finishTransactionalState(abandoned, true);
          }
          while (parseFrames.size() > framesBefore) parseFrames.pollFirst();
          while (terminalFrames.size() > terminalsBefore) terminalFrames.pollFirst();
          while (memoDiagnosticFrames.size() > diagnosticsBefore) memoDiagnosticFrames.pollFirst();
          while (memoTransactionFrameCount > transactionFramesBefore)
            memoTransactionFrames[--memoTransactionFrameCount] = null;
          deferredFrameDepth = deferredBefore;
          if (frame != null && parseFrames.peekFirst() == frame) parseFrames.pollFirst();
          if (frame != null && terminalFrames.peekFirst() == frame) terminalFrames.pollFirst();
          if (deferredDiagnostics) deferredFrameDepth--;
          releaseObserverBoundaryIfIdle();
        }
      }
    } catch (RuntimeException | Error failure) {
      failParserCall(failure);
      throw failure;
    } finally {
      leaveParserCall();
    }
  }

  private FailureDiagnostic globalFailureDiagnostic() {
    FailureDiagnostic result = new FailureDiagnostic();
    result.farthestConsumedOffset = farthestConsumedOffset;
    result.farthestMatchedOffset = farthestMatchedOffset;
    result.maxReachedOffset = maxReachedOffset;
    result.farthestFailureOffset = farthestFailureOffset;
    result.maxReachedStackElements = maxReachedStackElements;
    result.farthestFailureStackElements = farthestFailureStackElements;
    if (ruleState != null && ruleState.elements != null) {
      rules(result).select(ruleState.offset, ruleState.elements, ruleState.depth, 0);
    }
    if (expectedAtFarthestFailure.size() > 0) result.expected().copyFrom(expectedAtFarthestFailure);
    if (false == trialHistory.isEmpty()) result.trials().addAll(trialHistory);
    return result;
  }

  private static FailureDiagnostic copyOf(FailureDiagnostic source) {
    FailureDiagnostic result = new FailureDiagnostic();
    restoreFailureDiagnostic(result, source);
    return result;
  }

  private static void restoreFailureDiagnostic(FailureDiagnostic target, FailureDiagnostic source) {
    target.stackBaseDepth = source.stackBaseDepth;
    target.farthestConsumedOffset = source.farthestConsumedOffset;
    target.farthestMatchedOffset = source.farthestMatchedOffset;
    target.maxReachedOffset = source.maxReachedOffset;
    target.farthestFailureOffset = source.farthestFailureOffset;
    target.maxReachedStackElements = source.maxReachedStackElements;
    target.farthestFailureStackElements = source.farthestFailureStackElements;
    target.rules = source.rules == null ? null : source.rules.copy();
    if (source.expected == null) {
      if (target.expected != null) target.expected.clear();
    } else {
      target.expected().copyFrom(source.expected);
    }
    if (target.trials != null) {
      target.trialCapacityHighWater = Math.max(target.trialCapacityHighWater, target.trials.size());
      target.trials.clear();
    }
    if (source.trials != null) target.trials().addAll(source.trials);
  }

  private void restoreGlobalFailureDiagnostic(FailureDiagnostic source) {
    farthestConsumedOffset = source.farthestConsumedOffset;
    farthestMatchedOffset = source.farthestMatchedOffset;
    maxReachedOffset = source.maxReachedOffset;
    farthestFailureOffset = source.farthestFailureOffset;
    maxReachedStackElements = source.maxReachedStackElements;
    farthestFailureStackElements = source.farthestFailureStackElements;
    StackSnapshot sourceRules = ruleElements(source);
    if (sourceRules != null) ruleState().select(source.rules.offset, sourceRules, source.rules.depth);
    else if (ruleState != null) ruleState.select(-1, null, 0);
    expectedAtFarthestFailure.copyFrom(source.expectedOrEmpty());
    trialHistory.clear();
    trialHistory.addAll(source.trialsOrEmpty());
  }

  /** A memoized frame is only ever read from here on, so its de-dup indexes can be dropped. */
  static void sealMemoDiagnostic(FailureDiagnostic diagnostic) {
    if (diagnostic.expected != null) diagnostic.expected.releaseIndexes();
  }

  /** The memo budgets, each of which charges a retained stack node once (see {@link #retainStacks}). */
  enum MemoPool { FAILURE, SUCCESS }

  /**
   * Retains a memoized diagnostic's stack nodes in a pool and returns the bytes that adds.
   * Snapshots are chains that share their common part, so entries on one path would be charged
   * quadratically by their depth although the nodes exist once (#1188). Each node counts its
   * retaining children and entries; only the first retention charges it and walks on.
   */
  static long retainStacks(FailureDiagnostic diagnostic, MemoPool pool) {
    return 64L * (diagnostic.maxReachedStackElements.retain(pool)
        + diagnostic.farthestFailureStackElements.retain(pool)
        + (ruleElements(diagnostic) == null ? 0 : ruleElements(diagnostic).retain(pool)));
  }

  /** Reverses {@link #retainStacks}; returns the bytes no other entry of the pool retains. */
  static long releaseStacks(FailureDiagnostic diagnostic, MemoPool pool) {
    return 64L * (diagnostic.maxReachedStackElements.release(pool)
        + diagnostic.farthestFailureStackElements.release(pool)
        + (ruleElements(diagnostic) == null ? 0 : ruleElements(diagnostic).release(pool)));
  }

  /** Bytes {@link #retainStacks} would add now. */
  static long stackCharge(FailureDiagnostic diagnostic, MemoPool pool) {
    retainStacks(diagnostic, pool);
    return releaseStacks(diagnostic, pool);
  }

  /**
   * Structural charge an entry owns alone; excludes the shared stack nodes ({@link #retainStacks}),
   * shared parser definitions and active diagnostics.
   */
  static long failureMemoCharge(FailureDiagnostic diagnostic, long limit) {
    long bytes = 512; // entry, key, diagnostic, map/index links and object headers
    if (diagnostic.expected != null) {
      ExpectedSources expected = diagnostic.expected;
      bytes = addFailureCharge(bytes, 64L + 8L * expected.parsers.length
          + expected.terminal.length + (expected.index == null ? 0 : 4L * expected.index.length), limit);
    }
    if (diagnostic.transactionEvents != null)
      bytes = addFailureCharge(bytes, 16L + diagnostic.transactionEvents.length, limit);
    if (diagnostic.trials != null) {
      // Charge slack as well as logical elements, without reflective JDK access.
      long retainedSlots = Math.max(diagnostic.trials.size(), diagnostic.trialCapacityHighWater);
      bytes = addFailureCharge(bytes, 128L + 16L * retainedSlots, limit);
      for (var trial : diagnostic.trials) {
        if (bytes > limit) break;
        String name = trial.getParserName();
        bytes = addFailureCharge(bytes, 64L + (name == null ? 0 : 2L * name.length()), limit);
      }
    }
    return bytes;
  }

  private static long addFailureCharge(long bytes, long addition, long limit) {
    return bytes > limit || addition > limit - bytes ? limit + 1 : bytes + addition;
  }

  /** One nested operation's code-point diagnostic, without an automatic reparse.
   * Deferred-diagnostic contexts return offset zero, matching the existing deferred diagnostic policy. */
  public record LocalDiagnostic<T>(T value, int offset, List<String> expected) {}

  public <T> LocalDiagnostic<T> withLocalDiagnostic(java.util.function.Supplier<T> operation) {
    FailureDiagnostic frame = beginMemoDiagnosticFrame();
    try {
      T value = operation.get();
      int offset = deferredDiagnostics ? 0 : Math.max(0,
          frame.farthestFailureOffset >= 0 ? frame.farthestFailureOffset : frame.maxReachedOffset);
      return new LocalDiagnostic<>(value, offset, List.copyOf(expectedParsersOf(frame)));
    } finally { discardMemoDiagnosticFrame(frame); }
  }

  FailureDiagnostic beginMemoDiagnosticFrame() {
    FailureDiagnostic frame = new FailureDiagnostic();
    frame.memoParseDepth = activeParseDepth();
    if (memoTransactionFrameCount > 0) {
      FailureDiagnostic outer = memoTransactionFrames[memoTransactionFrameCount - 1];
      outer.memoDeepestDepth = Math.max(outer.memoDeepestDepth, deepestParseDepth);
    }
    deepestParseDepth = frame.memoParseDepth;
    frame.transactionBaseDepth = tokenStack.size();
    if (memoTransactionFrameCount == memoTransactionFrames.length) {
      memoTransactionFrames = Arrays.copyOf(memoTransactionFrames, memoTransactionFrameCount * 2);
    }
    memoTransactionFrames[memoTransactionFrameCount++] = frame;
    if (false == deferredDiagnostics) {
      frame.stackBaseDepth = parseFrames.size();
      memoDiagnosticFrames.push(frame);
    }
    return frame;
  }

  void discardMemoDiagnosticFrame(FailureDiagnostic frame) {
    if (observerFailure != null) return;
    if (memoTransactionFrameCount == 0) {
      throw new IllegalStateException("memo transaction frame nesting is illegal");
    }
    FailureDiagnostic innermost = memoTransactionFrames[--memoTransactionFrameCount];
    memoTransactionFrames[memoTransactionFrameCount] = null;
    if (innermost != frame) {
      throw new IllegalStateException("memo transaction frame nesting is illegal");
    }
    frame.memoDeepestDepth = deepestParseDepth = Math.max(frame.memoDeepestDepth, deepestParseDepth);
    if (deferredDiagnostics) return;
    if (memoDiagnosticFrames.pollFirst() != frame) {
      throw new IllegalStateException("memo diagnostic frame nesting is illegal");
    }
    FailureDiagnostic parent = memoDiagnosticFrames.peekFirst();
    if (parent != null) mergeFrame(parent, frame);
  }

  /** Folds a popped child frame into its parent: max offsets, deeper stack on ties, sources, trials. */
  private void mergeFrame(FailureDiagnostic parent, FailureDiagnostic child) {
    parent.farthestConsumedOffset = Math.max(parent.farthestConsumedOffset, child.farthestConsumedOffset);
    parent.farthestMatchedOffset = Math.max(parent.farthestMatchedOffset, child.farthestMatchedOffset);
    if (child.maxReachedOffset > parent.maxReachedOffset
        || child.maxReachedOffset == parent.maxReachedOffset
            && child.maxReachedStackElements.size() > parent.maxReachedStackElements.size()) {
      parent.maxReachedOffset = child.maxReachedOffset;
      parent.maxReachedStackElements = child.maxReachedStackElements;
    }
    RuleSelection childRules = child.rules;
    if (childRules != null && childRules.elements != null
        && (parent.rules == null || parent.rules.replacedBy(childRules.offset, childRules.depth))) {
      rules(parent).select(childRules.offset, childRules.elements, childRules.depth, openRuleDepthAt(parent.stackBaseDepth));
    }
    if (child.farthestFailureOffset > parent.farthestFailureOffset) {
      parent.farthestFailureOffset = child.farthestFailureOffset;
      parent.farthestFailureStackElements = child.farthestFailureStackElements;
      parent.expected().clear();
      parent.expected().addAll(child.expectedOrEmpty());
    } else if (child.farthestFailureOffset >= 0
        && child.farthestFailureOffset == parent.farthestFailureOffset) {
      if (child.farthestFailureStackElements.size() > parent.farthestFailureStackElements.size()) {
        parent.farthestFailureStackElements = child.farthestFailureStackElements;
      }
      parent.expected().addAll(child.expectedOrEmpty());
    }
    if (child.trials != null) parent.trials().addAll(child.trials);
  }

  /**
   * Merges a memoized rule failure into the global diagnostic and every open memo frame, as if
   * the rule had just failed here. Rebased stacks have a known size (current depth plus the
   * memoized local suffix), so they are only built when a merge below keeps them, and the
   * memoized expected lists are read in place instead of being copied per frame.
   */
  void replayFailureDiagnostic(FailureDiagnostic diagnostic) {
    if (deferredDiagnostics) return;
    int depth = parseFrames.size();
    int rebasedMaxSize = rebasedStackSize(diagnostic, diagnostic.maxReachedStackElements, depth);
    int rebasedFarthestSize = rebasedStackSize(diagnostic, diagnostic.farthestFailureStackElements, depth);
    StackSnapshot rebasedMax = null;
    StackSnapshot rebasedFarthest = null;
    // The memoized failure belongs to the open frame that the replay stands in for.
    ParseFrame open = parseFrames.peekFirst();
    if (open != null && diagnostic.farthestFailureOffset > open.reach) open.reach = diagnostic.farthestFailureOffset;
    StackSnapshot memoRules = ruleElements(diagnostic);
    StackSnapshot rebasedRules = null;
    int memoRuleOffset = memoRules == null ? -1 : diagnostic.rules.offset;
    // The rule-local frames of the memoized candidate follow the rules open at the replay.
    int rebasedRuleDepth = memoRules == null ? 0
        : openRuleDepth() + diagnostic.rules.depth - diagnostic.rules.baseDepth;
    if (memoRules != null) {
      RuleStackState state = ruleState();
      if (state.elements == null || memoRuleOffset > state.offset
          || memoRuleOffset == state.offset && rebasedRuleDepth > state.depth) {
        rebasedRules = rebaseMemoStack(diagnostic, memoRules);
        state.select(memoRuleOffset, rebasedRules, rebasedRuleDepth);
      }
    }

    farthestConsumedOffset = Math.max(farthestConsumedOffset, diagnostic.farthestConsumedOffset);
    farthestMatchedOffset = Math.max(farthestMatchedOffset, diagnostic.farthestMatchedOffset);
    if (diagnostic.maxReachedOffset > maxReachedOffset
        || diagnostic.maxReachedOffset == maxReachedOffset
            && rebasedMaxSize > maxReachedStackElements.size()) {
      maxReachedOffset = diagnostic.maxReachedOffset;
      if (rebasedMax == null) rebasedMax = rebaseMemoStack(diagnostic, diagnostic.maxReachedStackElements);
      maxReachedStackElements = rebasedMax;
    }
    if (diagnostic.farthestFailureOffset > farthestFailureOffset) {
      farthestFailureOffset = diagnostic.farthestFailureOffset;
      if (rebasedFarthest == null) rebasedFarthest = rebaseMemoStack(diagnostic, diagnostic.farthestFailureStackElements);
      farthestFailureStackElements = rebasedFarthest;
      expectedAtFarthestFailure.clear();
    }
    if (diagnostic.farthestFailureOffset == farthestFailureOffset) {
      if (rebasedFarthestSize > farthestFailureStackElements.size()) {
        if (rebasedFarthest == null) rebasedFarthest = rebaseMemoStack(diagnostic, diagnostic.farthestFailureStackElements);
        farthestFailureStackElements = rebasedFarthest;
      }
      expectedAtFarthestFailure.addAll(diagnostic.expectedOrEmpty());
    }
    if (recordingTrials && diagnostic.trials != null) trialHistory.addAll(diagnostic.trials);

    FailureDiagnostic active = memoDiagnosticFrames.peekFirst();
    if (active == null) return;
    if (memoRules != null && (active.rules == null || active.rules.replacedBy(memoRuleOffset, rebasedRuleDepth))) {
      if (rebasedRules == null) rebasedRules = rebaseMemoStack(diagnostic, memoRules);
      rules(active).select(memoRuleOffset, rebasedRules, rebasedRuleDepth, openRuleDepthAt(active.stackBaseDepth));
    }
    active.farthestConsumedOffset = Math.max(active.farthestConsumedOffset, diagnostic.farthestConsumedOffset);
    active.farthestMatchedOffset = Math.max(active.farthestMatchedOffset, diagnostic.farthestMatchedOffset);
    if (diagnostic.maxReachedOffset > active.maxReachedOffset
        || diagnostic.maxReachedOffset == active.maxReachedOffset
            && rebasedMaxSize > active.maxReachedStackElements.size()) {
      active.maxReachedOffset = diagnostic.maxReachedOffset;
      if (rebasedMax == null) rebasedMax = rebaseMemoStack(diagnostic, diagnostic.maxReachedStackElements);
      active.maxReachedStackElements = rebasedMax;
    }
    if (diagnostic.farthestFailureOffset > active.farthestFailureOffset) {
      active.farthestFailureOffset = diagnostic.farthestFailureOffset;
      if (rebasedFarthest == null) rebasedFarthest = rebaseMemoStack(diagnostic, diagnostic.farthestFailureStackElements);
      active.farthestFailureStackElements = rebasedFarthest;
      active.expected().clear();
    }
    if (diagnostic.farthestFailureOffset == active.farthestFailureOffset) {
      if (rebasedFarthestSize > active.farthestFailureStackElements.size()) {
        if (rebasedFarthest == null) rebasedFarthest = rebaseMemoStack(diagnostic, diagnostic.farthestFailureStackElements);
        active.farthestFailureStackElements = rebasedFarthest;
      }
      active.expected().addAll(diagnostic.expectedOrEmpty());
    }
    if (diagnostic.trials != null) active.trials().addAll(diagnostic.trials);
  }

  /**
   * A failed GrammarRule frame, still open, is a rule-stack candidate at its reach (#703). The
   * farther reach wins, then strictly more rule frames, so the earliest of the deepest wins.
   */
  private void offerRuleCandidate(ParseFrame frame) {
    FailureDiagnostic diagnostic = memoDiagnosticFrames.peekFirst();
    int depth = openRuleDepth();
    RuleStackState state = ruleState();
    boolean global = state.elements == null || frame.reach > state.offset
        || frame.reach == state.offset && depth > state.depth;
    boolean local = diagnostic != null && (diagnostic.rules == null || diagnostic.rules.replacedBy(frame.reach, depth));
    if (false == global && false == local) return;
    StackSnapshot snapshot = snapshotStackElements();
    if (global) state.select(frame.reach, snapshot, depth);
    if (local) rules(diagnostic).select(frame.reach, snapshot, depth, openRuleDepthAt(diagnostic.stackBaseDepth));
  }

  /*
   * Whether a parser class is a GrammarRule, decided once per class: an interface instanceof that
   * fails scans every interface of the class on each call, and most parse frames are not rules.
   */
  private static final ClassValue<Boolean> IS_GRAMMAR_RULE = new ClassValue<>() {
    @Override
    protected Boolean computeValue(Class<?> type) {
      return org.unlaxer.parser.GrammarRule.class.isAssignableFrom(type);
    }
  };

  /** GrammarRule frames among the open parse frames. */
  private int openRuleDepth() {
    return openRuleDepthAt(parseFrames.size());
  }

  /** GrammarRule frames among the first {@code frames} open parse frames (root first). */
  private int openRuleDepthAt(int frames) {
    return frames <= 0 || ruleState == null ? 0 : ruleState.openDepths[frames - 1];
  }

  /** Size {@link #rebaseMemoStack} would produce for a memoized absolute stack at {@code depth} open frames. */
  private static int rebasedStackSize(FailureDiagnostic memoized, StackSnapshot absolute, int depth) {
    int suffix = localSize(memoized, absolute.size());
    return suffix == 0 ? 0 : depth + suffix;
  }

  /** Number of elements above the frame's base in an absolute stack of {@code absoluteSize}. */
  private static int localSize(FailureDiagnostic diagnostic, int absoluteSize) {
    return absoluteSize - Math.min(diagnostic.stackBaseDepth, absoluteSize);
  }

  /** Replays only registered-state hooks; token/cursor transactions remain untouched on a hit. */
  void replayMemoTransactionEvents(FailureDiagnostic diagnostic) {
    if (diagnostic.transactionEventCount == 0) return;
    Deque<List<Runnable>> restoresByTransaction = new ArrayDeque<>();
    for (int index = 0; index < diagnostic.transactionEventCount; index++) {
      switch (MEMO_TRANSACTION_EVENTS[diagnostic.transactionEvents[index]]) {
        case BEGIN -> {
          List<Runnable> restores = new ArrayList<>(transactionalStates.size());
          for (TransactionalState state : transactionalStates) restores.add(state.checkpoint());
          restoresByTransaction.push(restores);
        }
        case COMMIT -> {
          if (restoresByTransaction.pollFirst() == null) {
            throw new IllegalStateException("memo transaction trace is unbalanced");
          }
        }
        case ROLLBACK -> {
          List<Runnable> restores = restoresByTransaction.pollFirst();
          if (restores == null) throw new IllegalStateException("memo transaction trace is unbalanced");
          restores.forEach(Runnable::run);
        }
      }
    }
    if (false == restoresByTransaction.isEmpty()) {
      throw new IllegalStateException("memo transaction trace is unbalanced");
    }
  }

  private void recordMemoTransactionBegin() {
    recordMemoTransactionEvent(MemoTransactionEvent.BEGIN, tokenStack.size() - 1);
  }

  private void recordMemoTransactionFinish(MemoTransactionEvent event) {
    recordMemoTransactionEvent(event, tokenStack.size());
  }

  /**
   * Appends {@code event} to every open memo frame whose own transaction depth is the one being
   * recorded. Frames are stored innermost last and a frame's base depth never exceeds that of a
   * frame opened after it, so the walk stops as soon as it reaches a frame that started outside
   * the transaction; frames opened deeper than it are skipped.
   */
  private void recordMemoTransactionEvent(MemoTransactionEvent event, int baseDepth) {
    for (int index = memoTransactionFrameCount - 1; index >= 0; index--) {
      FailureDiagnostic diagnostic = memoTransactionFrames[index];
      if (diagnostic.transactionBaseDepth < baseDepth) return;
      if (diagnostic.transactionBaseDepth == baseDepth) {
        diagnostic.addTransactionEvent(event);
      }
    }
  }

  /**
   * Places a memoized frame's rule-local stack suffix on top of the current parse stack, as if
   * the memoized rule had just failed here.
   */
  private StackSnapshot rebaseMemoStack(FailureDiagnostic memoized, StackSnapshot absolute) {
    int base = Math.min(memoized.stackBaseDepth, absolute.size());
    if (base == absolute.size()) return StackSnapshot.EMPTY;
    return snapshotStackElements().concat(absolute, base);
  }

  /**
   * Expands hint sources into the ordered, de-duplicated lists reported by
   * {@link ParseFailureDiagnostics}: candidates in source order, then each new display hint.
   */
  private void materializeExpected(
      ExpectedSources sources,
      List<String> parsersOut,
      List<ParseFailureDiagnostics.ExpectedHintCandidate> hintsOut) {
    Set<String> hintKeys = new HashSet<>();
    Set<String> parserKeys = new HashSet<>();
    for (int i = 0, n = sources.size(); i < n; i++) {
      Parser parser = sources.parserAt(i);
      if (sources.isTerminalAt(i)) {
        java.util.Optional<ParseFailureDiagnostics.ExpectedHintCandidate> hint = terminalHintFor(parser);
        if (hint.isPresent()) addMaterialized(hint.get(), hintKeys, parserKeys, parsersOut, hintsOut);
      } else {
        for (ParseFailureDiagnostics.ExpectedHintCandidate hint : expectedHintCandidatesFor(parser)) {
          addMaterialized(hint, hintKeys, parserKeys, parsersOut, hintsOut);
        }
      }
    }
  }

  /** Display names a memo frame would report at its farthest failure (materialized on demand). */
  List<String> expectedParsersOf(FailureDiagnostic diagnostic) {
    List<String> parsers = new ArrayList<>();
    materializeExpected(diagnostic.expectedOrEmpty(), parsers, new ArrayList<>());
    return parsers;
  }

  private static void addMaterialized(
      ParseFailureDiagnostics.ExpectedHintCandidate candidate,
      Set<String> hintKeys,
      Set<String> parserKeys,
      List<String> parsersOut,
      List<ParseFailureDiagnostics.ExpectedHintCandidate> hintsOut) {
    String hint = candidate.getDisplayHint();
    if (hint == null || hint.isBlank()) {
      return;
    }
    if (false == hintKeys.add(candidate.dedupeKey())) {
      return;
    }
    hintsOut.add(candidate);
    if (parserKeys.add(hint)) {
      parsersOut.add(hint);
    }
  }

  public boolean isRecordingTrials() {
    return recordingTrials;
  }

	@Override
	public Map<Name, TransactionListener> getTransactionListenerByName() {
		return listenerByName;
	}

	@Override
	public Map<Parser, Map<Name, Object>> getParserContextScopeTreeMap() {
		return scopeTreeMapByParser;
	}

	@Override
	public Map<Name, Object> getGlobalScopeTreeMap() {
		return globalScopeTreeMap;
	}

	@Override
	public Map<Name, ParserListener> getParserListenerByName() {
		return parserListenerByName;
	}

	@Override
	public ParseContext get() {
		return this;
	}

	@Override
	public boolean doCreateMetaToken() {
		return createMetaToken;
	}

	@Override
	public Map<ChoiceInterface, Parser> getChosenParserByChoice() {
		return chosenParserByChoice;
	}

	@Override
	public Map<NonOrdered, Parsers> getOrderedParsersByNonOrdered() {
		return orderedParsersByNonOrdered;
	}

	@Override
	public Source getSource() {
		return source;
	}

  private org.unlaxer.source.GraphemeBoundaryTable graphemeBoundaries;

  /** Immutable original-input boundaries, lazily built once; independent of parser rollback. */
  public org.unlaxer.source.GraphemeBoundaryTable graphemeBoundaries() {
    if (graphemeBoundaries == null) {
      graphemeBoundaries = new org.unlaxer.source.DocumentSnapshot("parse:input", 0, sourceText()).graphemes();
    }
    return graphemeBoundaries;
  }

  /**
   * Format-2 adapter accessor: complete immutable input text.
   * This is observational only and does not create a transaction frame.
   */
  public String sourceText() {
    return source.toString();
  }

  /**
   * Format-2 adapter accessor: input from the consumed cursor to EOF.
   * The returned offset unit is Unicode code points, matching {@link #position()}.
   */
  public String remainingText() {
    int start = getConsumedPosition().value();
    return source.peek(new CodePointIndex(start),
        new CodePointLength(source.codePointLength().value() - start)).toString();
  }

  /** Format-2 adapter accessor: consumed-cursor Unicode code-point offset. */
  public int position() {
    return getConsumedPosition().value();
  }

  /** Format-2 adapter accessor: match-only-cursor Unicode code-point offset. */
  public int matchedPosition() {
    return getMatchedPosition().value();
  }

  @Override
  public Collection<AdditionalCommitAction> getActions() {
    return actions;
  }

  @Override
  public void addActions(List<AdditionalCommitAction> additionalCommitActions) {
    if (false == additionalCommitActions.isEmpty()) disableMemoizationPermanently();
    actions.addAll(additionalCommitActions);
  }
  
  public Source peekLast(CodePointIndex endIndexInclusive, CodePointLength length) {
    return getSource().peekLast(endIndexInclusive, length);
  }
  
  public Source peek(CodePointIndex startIndexInclusive, CodePointLength length) {
    return getSource().peek(startIndexInclusive, length);
  }
  
  public  Source peek(CodePointIndex startIndexInclusive, CodePointIndex endIndexExclusive) {
    return getSource().peek(startIndexInclusive, endIndexExclusive);
  }
  
  static ThreadLocal<ParseContext> parseContextByThread = new ThreadLocal<>();
  
  public static ParseContext getParseContextWithCurrentThread() {
    return parseContextByThread.get();
  }

  @Override
  public void consume(CodePointLength length) {
    requireObserverHealthy();
    Transaction.super.consume(length);
    trackCursorProgress();
  }

  @Override
  public void matchOnly(CodePointLength length) {
    requireObserverHealthy();
    Transaction.super.matchOnly(length);
    trackCursorProgress();
  }

  /** Active resource budget is part of a memoized parser invocation. */
  int activeParseDepth() {
    return deferredDiagnostics ? deferredFrameDepth : parseFrames.size();
  }

  /** Deepest active depth since the innermost open memo frame started. */
  private int deepestParseDepth;

  /**
   * Whether evaluating the recorded invocation from the current depth stays within
   * {@link #MAX_PARSE_DEPTH}. The recorded extent is exact, so a replay never hides the resource
   * failure an evaluation here would report. The enclosing frame inherits the replayed extent.
   */
  boolean replayFitsParseDepth(FailureDiagnostic recorded) {
    int deepest = activeParseDepth() + recorded.memoDeepestDepth - recorded.memoParseDepth;
    if (deepest > MAX_PARSE_DEPTH) return false;
    if (deepest > deepestParseDepth) deepestParseDepth = deepest;
    return true;
  }

  /**
   * Charges a trial or replay of {@code choice} started at {@code start} before its transaction
   * starts. Rollback does not refund work. The budget is per choice instance and start offset, so
   * a document that applies a choice at many offsets stays linear, while re-evaluating one nested
   * choice at the same offset (exponential winner replays) ends with a typed resource failure.
   */
  public void countLongestChoiceAttempt(Parser choice, int start, TokenKind tokenKind) {
    requireParseHealthy();
    int limit = options.longestChoiceAttemptLimit();
    int[] attempts = longestChoiceAttempts
        .computeIfAbsent(choice, ignored -> new HashMap<>())
        .computeIfAbsent(start, ignored -> new int[1]);
    if (attempts[0] == limit) {
      abortForParseLimit(ParseLimitException::longestChoiceAttempts, limit, getPosition(tokenKind).value());
    }
    attempts[0]++;
  }

  private interface LimitFailure {
    ParseLimitException create(int limit, int offset, int farthestFailureOffset, List<String> farthestExpected);
  }

  /**
   * Every failure so far, those inside frames still open included, is already in the session-wide
   * farthest failure, so it is read only here and costs an ordinary parse nothing (#1194).
   */
  private void abortForParseLimit(LimitFailure limitFailure, int limit, int offset) {
    ParseLimitException failure = farthestFailureOffset > offset
        ? limitFailure.create(limit, offset, farthestFailureOffset, computeExpectedTokens().stream().sorted().toList())
        : limitFailure.create(limit, offset, -1, List.of());
    parseLimitFailure = failure;
    disableMemoizationPermanently();
    abortPublication();
    throw failure;
  }

  @Override
  public void startParse(Parser parser, ParseContext parseContext, TokenKind tokenKind, boolean invertMatch) {
    ParseCancellation.check();
    requireParseHealthy();
    // Every parser attempt starts here, terminals included (they begin no transaction).
    // A raised failure still pending was ignored by its caller and must not leak (#700).
    raisedFailure = null;
    int activeDepth = activeParseDepth();
    if (activeDepth == 0 && (!observerBoundaryActive || observerExplicitTransaction)) beginObserverBoundary(false);
    if (activeDepth >= MAX_PARSE_DEPTH) {
      abortForParseLimit(ParseLimitException::depth, MAX_PARSE_DEPTH, getPosition(tokenKind).value());
    }
    if (activeDepth >= deepestParseDepth) deepestParseDepth = activeDepth + 1;
    int consumed = Transaction.super.getConsumedPosition().value();
    int matched = Transaction.super.getMatchedPosition().value();
    if (deferredDiagnostics) {
      if (deferredFrameDepth == deferredFrameStarts.length) {
        deferredFrameStarts = Arrays.copyOf(deferredFrameStarts, deferredFrameDepth * 2);
      }
      deferredFrameStarts[deferredFrameDepth++] = Math.max(consumed, matched);
    } else {
      ParseFrame frame = new ParseFrame(parser, parseFrames.peekFirst(), consumed, matched);
      int depth = parseFrames.size();
      RuleStackState rules = ruleState();
      if (depth == rules.openDepths.length) rules.openDepths = Arrays.copyOf(rules.openDepths, depth * 2);
      rules.openDepths[depth] = openRuleDepthAt(depth) + (IS_GRAMMAR_RULE.get(parser.getClass()) ? 1 : 0);
      parseFrames.push(frame);
      if (parser instanceof TerminalSymbol) terminalFrames.push(frame);
      trackCursorProgress();
    }
    ParserListenerContainer.super.startParse(parser, parseContext, tokenKind, invertMatch);
  }

  @Override
  public void endParse(Parser parser, Parsed parsed, ParseContext parseContext, TokenKind tokenKind, boolean invertMatch) {
    requireParseHealthy();
    if (deferredDiagnostics) {
      endDeferredParse(parser, parsed);
      ParserListenerContainer.super.endParse(parser, parsed, parseContext, tokenKind, invertMatch);
      if (deferredFrameDepth == 0) releaseObserverBoundaryIfIdle();
      return;
    }
    trackCursorProgress();
    ParseFrame frame = parseFrames.peekFirst();
    if (frame != null) {
      frame.updateMax(
          Transaction.super.getConsumedPosition().value(),
          Transaction.super.getMatchedPosition().value());
      if (parsed != null && parsed.isFailed()) {
        registerFailureCandidate(frame);
        // A rule frame is one that added a rule level; no type check per failed frame.
        int frames = parseFrames.size();
        if (openRuleDepthAt(frames) > openRuleDepthAt(frames - 1)) {
          if (frame.reach >= 0) offerRuleCandidate(frame);
          if (raisedFailure != null) ruleState().raised = new RaisedRule(frame.parser, frame.startOffset, raisedRules());
        }
      }
      // Record trial if trial recording is active
      if (recordingTrials) {
        int endPos = Transaction.super.getConsumedPosition().value();
        boolean succeeded = parsed != null && parsed.isSucceeded();
        int consumed = endPos - frame.startOffset;
        ParseFailureDiagnostics.TrialRecord trial = new ParseFailureDiagnostics.TrialRecord(
            parser.getClass().getSimpleName(),
            frame.startOffset,
            endPos,
            succeeded,
            consumed);
        trialHistory.add(trial);
        FailureDiagnostic innermost = memoDiagnosticFrames.peekFirst();
        if (innermost != null) innermost.trials().add(trial);
      }
      parseFrames.pollFirst();
      if (frame.parser instanceof TerminalSymbol) terminalFrames.pollFirst();
      // Failures inside a frame were registered while its parent was open as well (#703).
      ParseFrame parent = parseFrames.peekFirst();
      if (parent != null && frame.reach > parent.reach) parent.reach = frame.reach;
      if (parent == null) ruleState().lastParseSucceeded = parsed != null && parsed.isSucceeded();
    }
    ParserListenerContainer.super.endParse(parser, parsed, parseContext, tokenKind, invertMatch);
    if (parseFrames.isEmpty()) releaseObserverBoundaryIfIdle();
  }

  /**
   * The endParse half of the deferred-mode frame stack. Only explicit trial recording reads it,
   * and no memo diagnostic frame is ever open in this mode, so a trial goes to the session
   * history alone — exactly what the ParseFrame path recorded for the same events.
   */
  private void endDeferredParse(Parser parser, Parsed parsed) {
    if (deferredFrameDepth == 0) {
      return;
    }
    int startOffset = deferredFrameStarts[--deferredFrameDepth];
    if (false == recordingTrials) {
      return;
    }
    int endPos = Transaction.super.getConsumedPosition().value();
    boolean succeeded = parsed != null && parsed.isSucceeded();
    trialHistory.add(new ParseFailureDiagnostics.TrialRecord(
        parser.getClass().getSimpleName(), startOffset, endPos, succeeded, endPos - startOffset));
  }

  /**
   * Returns syntax diagnostics without reparsing. With DETAILED_ON_FAILURE this is empty:
   * offset zero, empty expected/stack/trial lists, and no failure candidate. Explicit trial
   * recording remains available separately through getTrialHistory().
   */
  public ParseFailureDiagnostics getParseFailureDiagnostics() {
    if (raisedFailure != null) {
      // A committed or labeled failure is the final error whatever the diagnostic policy:
      // its position and message are structural, never the farthest speculative failure.
      CodePointIndex at = new CodePointIndex(raisedFailure.offset());
      return new ParseFailureDiagnostics(raisedFailure.offset(), raisedFailure.offset(),
          raisedFailure.offset(), source.lineNumberFrom(at).value(),
          source.codePointIndexInLineFrom(at).value(), List.of(), List.of(), List.of(), true,
          List.of(), Set.of(raisedFailure.message()), "", 0, raisedFailure, getRuleStack().orElse(null));
    }
    if (deferredDiagnostics) {
      CodePointIndex start = new CodePointIndex(0);
      return new ParseFailureDiagnostics(0, 0, 0, source.lineNumberFrom(start).value(),
          source.codePointIndexInLineFrom(start).value(), List.of(), List.of(), List.of(), false);
    }
    int effectiveOffset = Math.max(0, farthestFailureOffset >= 0 ? farthestFailureOffset : maxReachedOffset);
    CodePointIndex codePointIndex = new CodePointIndex(effectiveOffset);
    int line = source.lineNumberFrom(codePointIndex).value();
    int column = source.codePointIndexInLineFrom(codePointIndex).value();
    List<ParseFailureDiagnostics.ParseStackElement> maxReached = maxReachedStackElements.materialize();
    List<ParseFailureDiagnostics.ParseStackElement> farthestFailure = farthestFailureStackElements.materialize();
    List<ParseFailureDiagnostics.ParseStackElement> stack = farthestFailure.isEmpty() ? maxReached : farthestFailure;

    List<String> expectedParsers = new ArrayList<>();
    List<ParseFailureDiagnostics.ExpectedHintCandidate> expectedHints = new ArrayList<>();
    materializeExpected(expectedAtFarthestFailure, expectedParsers, expectedHints);

    // Compute expected tokens from trial history and hint candidates
    Set<String> expectedTokens = computeExpectedTokens(expectedParsers, expectedHints);

    // Find deepest matched rule and position
    String deepestRule = "";
    int deepestPos = 0;
    for (ParseFailureDiagnostics.TrialRecord trial : trialHistory) {
      if (trial.isSucceeded() && trial.getConsumed() > deepestPos) {
        deepestPos = trial.getConsumed();
        deepestRule = trial.getParserName();
      }
    }
    // Also check stack elements for deepest matched rule
    if (deepestRule.isEmpty() && !stack.isEmpty()) {
      ParseFailureDiagnostics.ParseStackElement deepest = stack.get(stack.size() - 1);
      deepestRule = deepest.getParserClassName();
      deepestPos = Math.max(deepest.getMaxConsumedOffset(), deepest.getMaxMatchedOffset());
    }

    return new ParseFailureDiagnostics(
        effectiveOffset,
        farthestConsumedOffset,
        farthestMatchedOffset,
        line,
        column,
        stack,
        expectedParsers,
        expectedHints,
        farthestFailureOffset >= 0,
        trialHistory,
        expectedTokens,
        deepestRule,
        deepestPos,
        null,
        getRuleStack().orElse(null));
  }

  /**
   * The grammar rules active at the final error, outermost first (#703).
   *
   * <p>For a committed or labeled failure it is the stack where the raising operator ran.
   * Otherwise it is the stack of the failed {@link org.unlaxer.parser.GrammarRule} invocation that
   * reached the farthest failure: the one with the most rule frames, the earliest on ties.
   * Memoized failures are rebased onto the rules active at the replay, so memoization never
   * changes the stack. Empty with DETAILED_ON_FAILURE, before any failure and when no failed rule
   * reached the farthest failure.
   */
  public java.util.Optional<RuleStack> getRuleStack() {
    if (deferredDiagnostics || ruleState != null && ruleState.lastParseSucceeded) return java.util.Optional.empty();
    return finalRuleStack();
  }

  /**
   * For a successful parse that did not consume the whole input: the rule stack a full-input
   * parse reports for the unconsumed input, i.e. the stack of the failed GrammarRule invocation
   * that reached the farthest failure (#703). The generated LSP server reports it with a
   * trailing-input diagnostic, as Rust's {@code parse_detailed_shared_with_rule_stack} does.
   * Empty unless DETAILED, after a failed parse, and when the whole input was consumed.
   */
  public java.util.Optional<RuleStack> getUnconsumedInputRuleStack() {
    if (deferredDiagnostics || ruleState == null || false == ruleState.lastParseSucceeded
        || getConsumedPosition().value() >= source.codePointLength().value()
        // The unconsumed input is a failure at the cursor, outside every rule: past the farthest
        // failure it leaves no failed rule at the error.
        || getConsumedPosition().value() > farthestFailureOffset) {
      return java.util.Optional.empty();
    }
    return finalRuleStack();
  }

  private java.util.Optional<RuleStack> finalRuleStack() {
    if (raisedFailure != null) {
      List<RuleStack.Frame> frames = new ArrayList<>();
      for (RaisedRule rule = raisedRules(); rule != null; rule = rule.inner()) {
        frames.add(new RuleStack.Frame(org.unlaxer.parser.GrammarRule.nameOf(rule.rule()), rule.start()));
      }
      return java.util.Optional.ofNullable(RuleStack.bounded(raisedFailure.offset(), frames));
    }
    RuleStackState state = ruleState;
    if (state == null || state.elements == null || state.offset != farthestFailureOffset) return java.util.Optional.empty();
    return java.util.Optional.ofNullable(RuleStack.bounded(state.offset, state.elements.ruleFrames()));
  }


  /**
   * Compute expected tokens at the failure point by analyzing trial history
   * and expected hint candidates.
   */
  Set<String> computeExpectedTokens() {
    List<String> expectedParsers = new ArrayList<>();
    List<ParseFailureDiagnostics.ExpectedHintCandidate> expectedHints = new ArrayList<>();
    materializeExpected(expectedAtFarthestFailure, expectedParsers, expectedHints);
    return computeExpectedTokens(expectedParsers, expectedHints);
  }

  private Set<String> computeExpectedTokens(
      List<String> expectedParsers, List<ParseFailureDiagnostics.ExpectedHintCandidate> expectedHints) {
    Set<String> tokens = new HashSet<>();

    // Add from expected hint candidates (these come from TerminalSymbol analysis)
    for (ParseFailureDiagnostics.ExpectedHintCandidate candidate : expectedHints) {
      String hint = candidate.getDisplayHint();
      if (hint != null && !hint.isBlank()) {
        tokens.add(hint);
      }
    }

    // Add from the expected parser display names
    for (String parser : expectedParsers) {
      if (parser != null && !parser.isBlank()) {
        tokens.add(parser);
      }
    }

    // Analyze trial history: failed trials at the farthest failure offset
    // indicate what was expected there
    int failOffset = farthestFailureOffset >= 0 ? farthestFailureOffset : maxReachedOffset;
    for (ParseFailureDiagnostics.TrialRecord trial : trialHistory) {
      if (!trial.isSucceeded() && trial.getStartPosition() == failOffset && trial.getConsumed() == 0) {
        tokens.add(trial.getParserName());
      }
    }

    return tokens;
  }

  /*
   * Progress tracking runs on every startParse/endParse/consume. A parse stack snapshot has
   * exactly one element per open parse frame, so depth comparisons happen before a snapshot
   * is built, and one snapshot is shared by the global and memo-frame views. Iterating the
   * memo diagnostic frames allocates an iterator, so the loop is skipped while none are open.
   */
  void trackCursorProgress() {
    if (deferredDiagnostics) return;
    int consumed = Transaction.super.getConsumedPosition().value();
    int matched = Transaction.super.getMatchedPosition().value();
    if (consumed > farthestConsumedOffset) {
      farthestConsumedOffset = consumed;
    }
    if (matched > farthestMatchedOffset) {
      farthestMatchedOffset = matched;
    }
    ParseFrame frame = parseFrames.peekFirst();
    if (frame != null) {
      frame.updateMax(consumed, matched);
    }
    int reached = Math.max(consumed, matched);
    int depth = parseFrames.size();
    StackSnapshot snapshot = null;
    if (reached > maxReachedOffset) {
      maxReachedOffset = reached;
      snapshot = snapshotStackElements();
      maxReachedStackElements = snapshot;
    } else if (reached == maxReachedOffset && depth > maxReachedStackElements.size()) {
      snapshot = snapshotStackElements();
      maxReachedStackElements = snapshot;
    }
    FailureDiagnostic diagnostic = memoDiagnosticFrames.peekFirst();
    if (diagnostic == null) {
      return;
    }
    diagnostic.farthestConsumedOffset = Math.max(diagnostic.farthestConsumedOffset, consumed);
    diagnostic.farthestMatchedOffset = Math.max(diagnostic.farthestMatchedOffset, matched);
    if (reached > diagnostic.maxReachedOffset) {
      if (snapshot == null) snapshot = snapshotStackElements();
      diagnostic.maxReachedOffset = reached;
      diagnostic.maxReachedStackElements = snapshot;
    } else if (reached == diagnostic.maxReachedOffset
        && depth > diagnostic.maxReachedStackElements.size()) {
      if (snapshot == null) snapshot = snapshotStackElements();
      diagnostic.maxReachedStackElements = snapshot;
    }
  }

  /**
   * Records a failed parse frame as an expected-token candidate. Hint collection and stack
   * snapshots are only built when the candidate can reach the global or a memo frame's
   * farthest failure; a failure behind every frontier changes nothing and allocates nothing.
   */
  void registerFailureCandidate(ParseFrame frame) {
    if (deferredDiagnostics) return;
    int candidateOffset = frame.maxOffset();
    if (candidateOffset > frame.reach) frame.reach = candidateOffset;
    FailureDiagnostic diagnostic = memoDiagnosticFrames.peekFirst();
    if (candidateOffset < farthestFailureOffset
        && (diagnostic == null || candidateOffset < diagnostic.farthestFailureOffset)) {
      return;
    }
    Parser terminalParser = deepestTerminalParser();
    int depth = parseFrames.size();
    StackSnapshot snapshot = null;
    if (candidateOffset > farthestFailureOffset) {
      farthestFailureOffset = candidateOffset;
      expectedAtFarthestFailure.clear();
      recordSources(expectedAtFarthestFailure, frame.parser, terminalParser);
      snapshot = snapshotStackElements();
      farthestFailureStackElements = snapshot;
    } else if (candidateOffset == farthestFailureOffset) {
      recordSources(expectedAtFarthestFailure, frame.parser, terminalParser);
      if (depth > farthestFailureStackElements.size()) {
        snapshot = snapshotStackElements();
        farthestFailureStackElements = snapshot;
      }
    }
    if (diagnostic == null) {
      return;
    }
    if (candidateOffset > diagnostic.farthestFailureOffset) {
      if (snapshot == null) snapshot = snapshotStackElements();
      diagnostic.farthestFailureOffset = candidateOffset;
      diagnostic.farthestFailureStackElements = snapshot;
      diagnostic.expected().clear();
    }
    if (candidateOffset == diagnostic.farthestFailureOffset) {
      if (depth > diagnostic.farthestFailureStackElements.size()) {
        if (snapshot == null) snapshot = snapshotStackElements();
        diagnostic.farthestFailureStackElements = snapshot;
      }
      recordSources(diagnostic.expected(), frame.parser, terminalParser);
    }
  }

  /** The failed parser's candidates come first, then the innermost terminal's hint, as before. */
  private static void recordSources(ExpectedSources sources, Parser failed, Parser terminalParser) {
    sources.addFailed(failed);
    if (terminalParser != null) sources.addTerminal(terminalParser);
  }

  List<ParseFailureDiagnostics.ExpectedHintCandidate> expectedHintCandidatesFor(Parser parser) {
    List<ParseFailureDiagnostics.ExpectedHintCandidate> cached = hintCandidatesByParser.get(parser);
    if (cached != null) {
      return cached;
    }
    LinkedHashMap<String, ParseFailureDiagnostics.ExpectedHintCandidate> candidates =
        new LinkedHashMap<String, ParseFailureDiagnostics.ExpectedHintCandidate>();
    collectExpectedCandidatesIterative(parser, candidates, 2);
    if (candidates.isEmpty()) {
      ParseFailureDiagnostics.ExpectedHintCandidate fallback = newExpectedHintCandidate(
          parser,
          parser.getClass().getSimpleName(),
          0);
      candidates.put(expectedCandidateKey(fallback), fallback);
    }
    List<ParseFailureDiagnostics.ExpectedHintCandidate> result = Collections.unmodifiableList(
        new ArrayList<ParseFailureDiagnostics.ExpectedHintCandidate>(candidates.values()));
    hintCandidatesByParser.put(parser, result);
    return result;
  }

  void collectExpectedCandidatesIterative(
      Parser parser,
      LinkedHashMap<String, ParseFailureDiagnostics.ExpectedHintCandidate> candidates,
      int maxDepth) {
    Deque<ParserDepth> queue = new ArrayDeque<ParserDepth>();
    Map<Parser, Integer> minDepthByParser = new IdentityHashMap<Parser, Integer>();
    queue.addLast(new ParserDepth(parser, 0));
    while (false == queue.isEmpty()) {
      ParserDepth current = queue.pollFirst();
      Integer minDepth = minDepthByParser.get(current.parser);
      if (minDepth != null && minDepth.intValue() <= current.depth) {
        continue;
      }
      minDepthByParser.put(current.parser, Integer.valueOf(current.depth));
      if (current.parser instanceof TerminalSymbol) {
        for (String hint : ((TerminalSymbol) current.parser).expectedDisplayTexts()) {
          ParseFailureDiagnostics.ExpectedHintCandidate candidate =
              newExpectedHintCandidate(current.parser, hint, current.depth);
          if (isValidExpectedHintCandidate(candidate)) {
            candidates.put(expectedCandidateKey(candidate), candidate);
          }
        }
      }
      if (current.depth >= maxDepth) {
        continue;
      }
      if (shouldExpandForExpected(current.parser)) {
        for (Parser child : current.parser.getChildren()) {
          queue.addLast(new ParserDepth(child, current.depth + 1));
        }
      }
    }
  }

  boolean shouldExpandForExpected(Parser parser) {
    if (parser instanceof org.unlaxer.parser.combinator.Occurs occurs && !occurs.isZeroMatchCheck()
        && (occurs.max() == 0 || occurs.min() < 0 || occurs.max() < occurs.min())) return false;
    if (parser instanceof TerminalSymbol) {
      return false;
    }
    return false == parser.getChildren().isEmpty();
  }

  java.util.Optional<String> deepestTerminalHint() {
    java.util.Optional<ParseFailureDiagnostics.ExpectedHintCandidate> candidate = deepestTerminalHintCandidate();
    if (candidate.isPresent()) {
      return java.util.Optional.of(candidate.get().getDisplayHint());
    }
    return java.util.Optional.empty();
  }

  java.util.Optional<ParseFailureDiagnostics.ExpectedHintCandidate> deepestTerminalHintCandidate() {
    Parser parser = deepestTerminalParser();
    return parser == null ? java.util.Optional.empty() : terminalHintFor(parser);
  }

  /** The innermost open TerminalSymbol that has a non-blank display text, or null. */
  private Parser deepestTerminalParser() {
    if (terminalFrames.isEmpty()) {
      return null;
    }
    for (ParseFrame frame : terminalFrames) {
      if (terminalHintFor(frame.parser).isPresent()) {
        return frame.parser;
      }
    }
    return null;
  }

  /** The first non-blank display text of a TerminalSymbol as a depth-0 candidate, computed once. */
  private java.util.Optional<ParseFailureDiagnostics.ExpectedHintCandidate> terminalHintFor(Parser parser) {
    java.util.Optional<ParseFailureDiagnostics.ExpectedHintCandidate> cached = terminalHintByParser.get(parser);
    if (cached != null) {
      return cached;
    }
    java.util.Optional<ParseFailureDiagnostics.ExpectedHintCandidate> result = java.util.Optional.empty();
    for (String expected : ((TerminalSymbol) parser).expectedDisplayTexts()) {
      if (expected != null && false == expected.isBlank()) {
        result = java.util.Optional.of(newExpectedHintCandidate(parser, expected, 0));
        break;
      }
    }
    terminalHintByParser.put(parser, result);
    return result;
  }

  ParseFailureDiagnostics.ExpectedHintCandidate newExpectedHintCandidate(
      Parser parser,
      String displayHint,
      int parserDepth) {
    return new ParseFailureDiagnostics.ExpectedHintCandidate(
        displayHint,
        parser.getClass().getSimpleName(),
        parser.getClass().getName(),
        parserDepth,
        parser instanceof TerminalSymbol);
  }

  boolean isValidExpectedHintCandidate(ParseFailureDiagnostics.ExpectedHintCandidate candidate) {
    if (candidate == null) {
      return false;
    }
    String hint = candidate.getDisplayHint();
    return hint != null && false == hint.isBlank();
  }

  String expectedCandidateKey(ParseFailureDiagnostics.ExpectedHintCandidate candidate) {
    return candidate.dedupeKey();
  }

  void addIfPresent(LinkedHashSet<String> hints, String hint) {
    if (hint == null || hint.isBlank()) {
      return;
    }
    hints.add(hint);
  }

  /**
   * Snapshot of the open parse frames (root first). Snapshots are taken every time the frontier
   * advances and most are superseded before anyone reads them, so instead of copying the stack
   * into arrays each time, a snapshot is a persistent chain of one immutable node per frame. A
   * frame caches the node built from its current offsets and drops it when {@link
   * ParseFrame#updateMax} changes them; only the top frame is ever updated, so a cached node's
   * parent chain is never stale. Taking a snapshot therefore allocates one node per frame that
   * changed (or was pushed) since the previous snapshot, rather than one array per open frame.
   */
  StackSnapshot snapshotStackElements() {
    ParseFrame top = parseFrames.peekFirst();
    return top == null ? StackSnapshot.EMPTY : top.snapshot();
  }

  /**
   * Immutable parse-stack snapshot: a node per frame linked to the node of the frame below it,
   * ending at {@link #EMPTY}. Materializes root first with the same content as the former
   * array-backed snapshot.
   */
  static final class StackSnapshot {
    static final StackSnapshot EMPTY = new StackSnapshot(null, null, 0, 0, 0);

    private final StackSnapshot parent;
    private final Parser parser;
    private final int startOffset;
    private final int maxConsumedOffset;
    private final int maxMatchedOffset;
    private final int size;
    /** Memo entries and retained children holding this node, per {@link MemoPool}. */
    private int failureHolders;
    private int successHolders;

    StackSnapshot(
        StackSnapshot parent,
        Parser parser,
        int startOffset,
        int maxConsumedOffset,
        int maxMatchedOffset) {
      this.parent = parent;
      this.parser = parser;
      this.startOffset = startOffset;
      this.maxConsumedOffset = maxConsumedOffset;
      this.maxMatchedOffset = maxMatchedOffset;
      this.size = parent == null ? 0 : parent.size + 1;
    }

    int size() {
      return size;
    }

    private int addHolders(MemoPool pool, int change) {
      return pool == MemoPool.FAILURE ? (failureHolders += change) : (successHolders += change);
    }

    /** Holds this chain and returns the number of nodes the pool did not retain before. */
    private int retain(MemoPool pool) {
      int added = 0;
      for (StackSnapshot node = this; node.size > 0; node = node.parent, added++) {
        if (node.addHolders(pool, 1) > 1) break;
      }
      return added;
    }

    /** Drops one hold and returns the number of nodes the pool no longer retains. */
    private int release(MemoPool pool) {
      int removed = 0;
      for (StackSnapshot node = this; node.size > 0; node = node.parent, removed++) {
        if (node.addHolders(pool, -1) > 0) break;
      }
      return removed;
    }

    /** The GrammarRule frames, outermost first, with code-point start offsets (#703). */
    List<RuleStack.Frame> ruleFrames() {
      List<RuleStack.Frame> frames = new ArrayList<>();
      for (StackSnapshot node = this; node.size > 0; node = node.parent) {
        if (node.parser instanceof org.unlaxer.parser.GrammarRule) {
          frames.add(new RuleStack.Frame(org.unlaxer.parser.GrammarRule.nameOf(node.parser), node.startOffset));
        }
      }
      java.util.Collections.reverse(frames);
      return frames;
    }

    boolean isEmpty() {
      return size == 0;
    }

    /** This snapshot followed by {@code suffix}'s frames from {@code base} on (a memo rebase). */
    StackSnapshot concat(StackSnapshot suffix, int base) {
      if (suffix.size <= base) return this;
      return concat(suffix.parent, base).push(suffix);
    }

    private StackSnapshot push(StackSnapshot node) {
      return new StackSnapshot(
          this, node.parser, node.startOffset, node.maxConsumedOffset, node.maxMatchedOffset);
    }

    /** Expands to the public element list; depth is the position from the root. */
    List<ParseFailureDiagnostics.ParseStackElement> materialize() {
      ParseFailureDiagnostics.ParseStackElement[] elements =
          new ParseFailureDiagnostics.ParseStackElement[size];
      for (StackSnapshot node = this; node.size > 0; node = node.parent) {
        int depth = node.size - 1;
        elements[depth] = new ParseFailureDiagnostics.ParseStackElement(
            node.parser.getClass().getSimpleName(),
            depth,
            node.startOffset,
            node.maxConsumedOffset,
            node.maxMatchedOffset);
      }
      return new ArrayList<>(java.util.Arrays.asList(elements));
    }
  }

  static class ParseFrame {
    final Parser parser;
    /** The frame below this one on the parse stack, or null for the root frame. */
    final ParseFrame below;
    final int startOffset;
    int maxConsumedOffset;
    int maxMatchedOffset;
    /** Snapshot node built from the current offsets; null once they change. */
    private StackSnapshot snapshot;
    /** Farthest failure registered while this frame was open, or -1 (#703). */
    int reach = -1;

    ParseFrame(Parser parser, ParseFrame below, int startConsumedOffset, int startMatchedOffset) {
      this.parser = parser;
      this.below = below;
      this.startOffset = Math.max(startConsumedOffset, startMatchedOffset);
      this.maxConsumedOffset = startConsumedOffset;
      this.maxMatchedOffset = startMatchedOffset;
    }

    void updateMax(int consumedOffset, int matchedOffset) {
      if (consumedOffset > maxConsumedOffset) {
        maxConsumedOffset = consumedOffset;
        snapshot = null;
      }
      if (matchedOffset > maxMatchedOffset) {
        maxMatchedOffset = matchedOffset;
        snapshot = null;
      }
    }

    /**
     * The snapshot of the stack up to and including this frame. Frames below the top are never
     * updated while a frame sits above them, so their cached nodes stay valid; the recursion is
     * bounded by the number of frames whose node has not been built since their last change.
     */
    StackSnapshot snapshot() {
      StackSnapshot cached = snapshot;
      if (cached == null) {
        StackSnapshot parent = below == null ? StackSnapshot.EMPTY : below.snapshot();
        cached = new StackSnapshot(parent, parser, startOffset, maxConsumedOffset, maxMatchedOffset);
        snapshot = cached;
      }
      return cached;
    }

    int maxOffset() {
      return Math.max(maxConsumedOffset, maxMatchedOffset);
    }
  }

  static class ParserDepth {
    final Parser parser;
    final int depth;

    ParserDepth(Parser parser, int depth) {
      this.parser = parser;
      this.depth = depth;
    }
  }
}
