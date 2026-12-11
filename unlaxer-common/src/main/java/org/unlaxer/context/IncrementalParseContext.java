package org.unlaxer.context;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

import org.unlaxer.CodePointIndex;
import org.unlaxer.CodePointLength;
import org.unlaxer.Parsed;
import org.unlaxer.Source;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.TokenKind;
import org.unlaxer.TokenList;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.combinator.ChoiceInterface;
import org.unlaxer.parser.combinator.LongestChoiceInterface;
import org.unlaxer.parser.combinator.PredictiveChoiceInterface;
import org.unlaxer.parser.elementary.StartOfLineParser;
import org.unlaxer.parser.elementary.StartOfSourceParser;
import org.unlaxer.source.DocumentSnapshot.Span;

/**
 * One parse of an edited document that splices the subtrees retained by {@link Reuse}. Internal
 * support of {@code org.unlaxer.parser.incremental.IncrementalParser} (#1062).
 *
 * <p>The context records the furthest cursor of every rule it evaluates, abandoned alternatives
 * and lookahead included. A read farther than the margin, or of the rest of the input, extends
 * that record, so a parser this class does not know about only loses reuse.
 */
public final class IncrementalParseContext extends ParseContext {
  private final Reuse reuse;
  private final ArrayDeque<Frame> frames = new ArrayDeque<>();
  private int reached;

  public IncrementalParseContext(StringSource source, Reuse reuse) {
    super(source);
    this.reuse = reuse;
    reuse.begin();
  }

  @Override
  IncrementalParseContext incremental() {
    return this;
  }

  @Override
  public void consume(CodePointLength length) {
    super.consume(length);
    observeCursor();
  }

  @Override
  public void matchOnly(CodePointLength length) {
    super.matchOnly(length);
    observeCursor();
  }

  @Override
  public Source peek(TokenKind tokenKind, CodePointLength length) {
    observe(getPosition(tokenKind).value() + length.value() - Reuse.EXAMINED_MARGIN);
    return super.peek(tokenKind, length);
  }

  @Override
  public Source peek(CodePointIndex start, CodePointLength length) {
    observe(start.value() + length.value() - Reuse.EXAMINED_MARGIN);
    return super.peek(start, length);
  }

  @Override
  public Source peek(CodePointIndex start, CodePointIndex end) {
    observe(end.value() - Reuse.EXAMINED_MARGIN);
    return super.peek(start, end);
  }

  /** What precedes the cursor is not part of the record, so no open rule can be retained. */
  @Override
  public Source peekLast(CodePointIndex end, CodePointLength length) {
    frames.forEach(frame -> frame.eligible = false);
    return super.peekLast(end, length);
  }

  @Override
  public Source getRemain(TokenKind tokenKind) {
    observeAll();
    return super.getRemain(tokenKind);
  }

  @Override
  public String sourceText() {
    observeAll();
    return super.sourceText();
  }

  @Override
  public String remainingText() {
    observeAll();
    return super.remainingText();
  }

  @Override
  public org.unlaxer.source.GraphemeBoundaryTable graphemeBoundaries() {
    observeAll();
    return super.graphemeBoundaries();
  }

  private void observe(int position) {
    if (position > reached) reached = position;
  }

  private void observeCursor() {
    observe(Math.max(getConsumedPosition().value(), getMatchedPosition().value()));
  }

  private void observeAll() {
    observe(getSource().codePointLength().value() + 1);
  }

  private static final class Frame {
    private final Parser parser;
    private final int start;
    private final int depth;
    private final boolean resetMatched;
    /** The furthest cursor of the enclosing unit when this one started. */
    private final int outer;
    private boolean eligible;

    private Frame(Parser parser, int start, int depth, boolean resetMatched, int outer, boolean eligible) {
      this.parser = parser;
      this.start = start;
      this.depth = depth;
      this.resetMatched = resetMatched;
      this.outer = outer;
      this.eligible = eligible;
    }
  }

  private boolean eligible(TokenKind tokenKind, boolean invertMatch) {
    return tokenKind.isConsumed() && false == invertMatch
        && getConsumedPosition().value() == getMatchedPosition().value();
  }

  /** The subtree to replay for a unit rule, or null after opening the record of its evaluation. */
  PackratMemoTable.Entry enter(Parser parser, TokenKind tokenKind, boolean invertMatch) {
    if (false == reuse.isUnit(parser)) return null;
    int start = getConsumedPosition().value();
    boolean resetMatched = getCurrent().isResetMatchedWithConsumed();
    boolean eligible = eligible(tokenKind, invertMatch);
    if (eligible) {
      Retained retained = reuse.find(parser, start);
      if (retained != null && activeParseDepth() <= retained.depth && retained.resetMatched == resetMatched) {
        TokenList tokens = Token.rebase(retained.tokens, retained.text, (StringSource) getSource(), start);
        if (tokens != null) {
          retained.live = true;
          observe(retained.reached);
          if (false == retained.fresh) reuse.hits.add(new Hit(parser, new Span(start, retained.end)));
          return new PackratMemoTable.Entry(tokens, retained.end, retained.chosenChild, retained.choices);
        }
      }
    }
    frames.push(new Frame(parser, start, activeParseDepth(), resetMatched, reached, eligible));
    reached = start;
    return null;
  }

  /** Called just before the commit of a successful rule. */
  void leave(Parser parser, Parser chosenChild, Parsed returned) {
    Frame frame = close(parser);
    if (frame == null || false == frame.eligible
        // Replay returns the committed token, so the caller must not see anything else.
        || returned != null && returned.status != Parsed.Status.succeeded
        || getConsumedPosition().value() != getMatchedPosition().value()
        || false == getActions().isEmpty()) return;
    int end = getConsumedPosition().value();
    StringSource text = StringSource.createRootSource(
        getSource().peek(new CodePointIndex(frame.start), new CodePointLength(end - frame.start)).toString());
    TokenList tokens = Token.rebase(getCurrent().getTokens(), getSource(), text, -frame.start);
    if (tokens == null) return;
    reuse.retain(parser, new Retained(frame, end, closedReach, text, tokens, chosenChild,
        getCurrent().snapshotChosenParsers(getChosenParserByChoice())));
  }

  /** Called after the rollback of a failed rule. */
  void abandon(Parser parser) {
    close(parser);
  }

  private int closedReach;

  private Frame close(Parser parser) {
    if (frames.isEmpty() || false == reuse.isUnit(parser)) return null;
    observeCursor();
    Frame frame = frames.pop();
    closedReach = reached;
    observe(frame.outer);
    // A rule that left without a result keeps its record in the enclosing one.
    return frame.parser == parser ? frame : close(parser);
  }

  private record Hit(Parser parser, Span span) {}

  private static final class Retained {
    /** Nesting at the start: from here or above, no resource limit stops the rule. */
    private final int depth;
    private final boolean resetMatched;
    /** The subtree's own text: a retained token must not keep a whole earlier document alive. */
    private final StringSource text;
    private final TokenList tokens;
    private final Parser chosenChild;
    private final Map<ChoiceInterface, Parser> choices;
    private int start;
    private int end;
    private int reached;
    /** Built or reused by the latest parse. */
    private boolean live = true;
    /** Built by the latest parse, so using it again there saves no work of an earlier one. */
    private boolean fresh = true;

    private Retained(Frame frame, int end, int reached, StringSource text, TokenList tokens,
        Parser chosenChild, Map<ChoiceInterface, Parser> choices) {
      this.depth = frame.depth;
      this.resetMatched = frame.resetMatched;
      this.start = frame.start;
      this.end = end;
      this.reached = reached;
      this.text = text;
      this.tokens = tokens;
      this.chosenChild = chosenChild;
      this.choices = choices;
    }
  }

  /** The subtrees of unit rules retained across the edits of one document. Not thread-safe. */
  public static final class Reuse {
    /**
     * Code points a rule may examine past the furthest cursor it reached: the next character of a
     * terminal that failed there. A longer read counts from its own end.
     */
    public static final int EXAMINED_MARGIN = 8;
    private static final int MAX_RETAINED_SUBTREES = 65_536;

    private final Set<Parser> units;
    private final Map<Parser, Map<Integer, Retained>> retained = new IdentityHashMap<>();
    /** Spliced subtrees, including those of abandoned alternatives. */
    private final List<Hit> hits = new ArrayList<>();
    private int count;

    private Reuse(Set<Parser> units) {
      this.units = units;
    }

    /**
     * Retains subtrees of the parsers of the given rule classes. Throws if {@code root} does not
     * reach one of them.
     */
    public static Reuse of(Parser root, Set<? extends Class<? extends Parser>> units) {
      Set<Parser> selected = Collections.newSetFromMap(new IdentityHashMap<>());
      for (Parser parser : reachable(root)) {
        if (units.contains(parser.getClass())) selected.add(parser);
      }
      for (Class<?> unit : units) {
        if (selected.stream().noneMatch(parser -> parser.getClass() == unit)) {
          throw new IllegalArgumentException("unknown unit rule: " + unit.getName());
        }
      }
      return new Reuse(selected);
    }

    /**
     * Whether what a rule depends on can be bounded: the generator proved the root context-free,
     * and no parser spends a budget shared with its context, looks ahead on its own or depends
     * on what precedes it.
     */
    public static boolean isBounded(Parser root) {
      if (false == PackratMemoTable.isExactSuccessSafeClass(root)) return false;
      for (Parser parser : reachable(root)) {
        if (parser instanceof LongestChoiceInterface || parser instanceof PredictiveChoiceInterface
            || parser instanceof StartOfSourceParser || parser instanceof StartOfLineParser) return false;
      }
      return true;
    }

    private static Set<Parser> reachable(Parser root) {
      Set<Parser> seen = Collections.newSetFromMap(new IdentityHashMap<>());
      var pending = new ArrayDeque<Parser>(List.of(root));
      while (false == pending.isEmpty()) {
        Parser parser = pending.pop();
        if (seen.add(parser)) pending.addAll(parser.getChildren());
      }
      return seen;
    }

    public boolean isEmpty() {
      return count == 0;
    }

    public void clear() {
      retained.clear();
      count = 0;
    }

    private boolean isUnit(Parser parser) {
      return units.contains(parser);
    }

    private Retained find(Parser parser, int start) {
      Map<Integer, Retained> byStart = retained.get(parser);
      return byStart == null ? null : byStart.get(start);
    }

    private void retain(Parser parser, Retained entry) {
      // At the bound the first subtrees win; the rest are simply parsed again.
      if (count >= MAX_RETAINED_SUBTREES && find(parser, entry.start) == null) return;
      if (retained.computeIfAbsent(parser, ignored -> new HashMap<>()).put(entry.start, entry) == null) count++;
    }

    private void begin() {
      hits.clear();
      retained.values().forEach(byStart -> byStart.values().forEach(entry -> entry.live = entry.fresh = false));
    }

    /**
     * Keeps what the accepted parse built or reused, with everything nested in a reused subtree.
     * Returns the outermost reused ones in source order.
     */
    public List<Span> accepted(Token root) {
      var built = new HashSet<Hit>();
      var pending = new ArrayDeque<Token>(List.of(root));
      while (false == pending.isEmpty()) {
        Token token = pending.pop();
        pending.addAll(token.getOriginalChildren());
        if (units.contains(token.parser)) {
          int start = token.source.offsetFromRoot().value();
          built.add(new Hit(token.parser, new Span(start, start + token.source.codePointLength().value())));
        }
      }
      hits.removeIf(hit -> false == built.contains(hit));
      List<Span> reused = outermost(hits.stream().map(Hit::span).toList());
      retained.values().forEach(byStart -> byStart.values().removeIf(
          entry -> false == entry.live && false == within(reused, entry)));
      count = retained.values().stream().mapToInt(Map::size).sum();
      return reused;
    }

    private static boolean within(List<Span> spans, Retained entry) {
      int low = 0;
      int high = spans.size();
      while (low < high) {
        int middle = (low + high) >>> 1;
        if (spans.get(middle).start() <= entry.start) low = middle + 1;
        else high = middle;
      }
      return low > 0 && entry.end <= spans.get(low - 1).end();
    }

    /**
     * Drops the subtrees that depend on {@code [start, end)} of the document and moves the ones
     * after it, for a replacement of {@code length} code points. Returns how many were dropped.
     */
    public int edited(int start, int end, int length) {
      int before = count;
      int moved = length - (end - start);
      count = 0;
      for (var slot : retained.entrySet()) {
        Map<Integer, Retained> kept = new HashMap<>();
        for (Retained entry : slot.getValue().values()) {
          if (entry.start >= end) {
            entry.start += moved;
            entry.end += moved;
            entry.reached += moved;
          } else if (entry.reached + EXAMINED_MARGIN > start) {
            continue;
          }
          kept.put(entry.start, entry);
        }
        slot.setValue(kept);
        count += kept.size();
      }
      return before - count;
    }

    private static List<Span> outermost(List<Span> spans) {
      var sorted = new ArrayList<>(spans);
      sorted.sort(Comparator.comparingInt(Span::start).thenComparing(Span::end, Comparator.reverseOrder()));
      var result = new ArrayList<Span>();
      for (Span span : sorted) {
        if (result.isEmpty() || span.end() > result.get(result.size() - 1).end()) result.add(span);
      }
      return List.copyOf(result);
    }
  }
}
