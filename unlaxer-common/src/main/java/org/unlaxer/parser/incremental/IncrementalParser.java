package org.unlaxer.parser.incremental;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Objects;
import java.util.Optional;
import java.util.Set;

import org.unlaxer.Parsed;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.context.IncrementalParseContext;
import org.unlaxer.context.ParseContext;
import org.unlaxer.context.ParseFailureDiagnostics;
import org.unlaxer.parser.Parser;
import org.unlaxer.source.DocumentSnapshot;
import org.unlaxer.source.DocumentSnapshot.Span;
import org.unlaxer.source.LanguageRegions;
import org.unlaxer.source.LanguageRegions.Edit;

/**
 * Reparses one document across edits, rebasing and splicing subtrees of the given unit rules.
 *
 * <p>A unit's subtree is reused only when no edit touches the text its parse examined, which
 * includes lookahead and abandoned alternatives. {@link Outcome#token()} therefore equals the token
 * of a full parse of the current text. A grammar that the generator does not mark
 * {@link org.unlaxer.context.SafeSuccessMemoizable} down from the root, or that contains
 * a longest or predictive choice, is always parsed in full ({@link Mode#UNKNOWN_DEPENDENCY}).
 * Offsets are code points. Not thread-safe.
 */
public final class IncrementalParser {
    /** How a result was obtained. */
    public enum Mode {
        /** First parse of the document, or the first one after an invalidation. */
        INITIAL("initial"),
        /** Subtrees outside the edits' dependency ranges were eligible for reuse. */
        INCREMENTAL("incremental"),
        /** The dependency range of some rule cannot be bounded, so every parse is a full one. */
        UNKNOWN_DEPENDENCY("unknown-dependency"),
        /** The edited document does not parse; the diagnostics come from a full parse. */
        FAILURE("failure");

        private final String label;

        Mode(String label) { this.label = label; }

        public String label() { return label; }
    }

    /**
     * The complete result for the current text: exactly one of {@code token} and {@code failure}.
     *
     * @param reused outermost reused subtrees at their positions in the current text, in source order
     * @param reparsed maximal ranges of the current text that were parsed again
     * @param invalidated retained subtrees dropped because an edit touched the range they depend on
     */
    public record Outcome(Optional<Token> token, Optional<ParseFailureDiagnostics> failure, Mode mode,
            List<Span> reused, List<Span> reparsed, int invalidated) {}

    private final Parser root;
    private final IncrementalParseContext.Reuse reuse;
    private final boolean bounded;
    private DocumentSnapshot document;

    /** {@code units} are the rule classes whose subtrees may be reused, usually the repeated ones. */
    public IncrementalParser(Parser root, Set<? extends Class<? extends Parser>> units) {
        this.root = Objects.requireNonNull(root);
        this.reuse = IncrementalParseContext.Reuse.of(root, units);
        this.bounded = IncrementalParseContext.Reuse.isBounded(root);
    }

    /** The text the next edits apply to, whether or not it parsed. */
    public Optional<String> document() {
        return Optional.ofNullable(document).map(DocumentSnapshot::text);
    }

    /** Forgets every subtree, for example after a change of state the parse depends on. */
    public void invalidate() {
        reuse.clear();
    }

    /** Replaces the document; the edit is the part between the common prefix and suffix. */
    public Outcome parse(String text) {
        var next = new DocumentSnapshot("parse:incremental", 0, text);
        int invalidated = document == null || document.equals(next) ? 0 : difference(document.text(), text);
        return reparse(next, invalidated);
    }

    /**
     * Applies non-overlapping edits, all in code points of the current document. Invalid edits
     * leave the document and the retained subtrees unchanged.
     */
    public Outcome edit(List<Edit> edits) {
        if (document == null) throw new IllegalStateException("no document");
        LanguageRegions.validateEdits(edits);
        var ordered = new ArrayList<>(edits);
        ordered.sort(Comparator.comparingInt((Edit edit) -> edit.span().start()).reversed());
        var text = new StringBuilder(document.text());
        for (Edit edit : ordered) {
            document.check(edit.span());
            text.replace(document.utf16(edit.span().start()), document.utf16(edit.span().end()), edit.replacement());
        }
        var next = new DocumentSnapshot(document.uri(), 0, text.toString());
        int invalidated = 0;
        for (Edit edit : ordered) {
            invalidated += reuse.edited(edit.span().start(), edit.span().end(),
                edit.replacement().codePointCount(0, edit.replacement().length()));
        }
        return reparse(next, invalidated);
    }

    private int difference(String oldText, String newText) {
        int[] before = oldText.codePoints().toArray();
        int[] after = newText.codePoints().toArray();
        int limit = Math.min(before.length, after.length);
        int start = 0;
        while (start < limit && before[start] == after[start]) start++;
        int tail = 0;
        while (tail < limit - start && before[before.length - 1 - tail] == after[after.length - 1 - tail]) tail++;
        return reuse.edited(start, before.length - tail, after.length - tail - start);
    }

    private Outcome reparse(DocumentSnapshot next, int invalidated) {
        boolean initial = reuse.isEmpty() && invalidated == 0;
        document = next;
        var source = StringSource.createRootSource(next.text());
        int length = source.codePointLength().value();
        if (bounded) {
            Optional<Token> token = splice(source, length);
            if (token.isPresent()) {
                return new Outcome(token, Optional.empty(), initial ? Mode.INITIAL : Mode.INCREMENTAL,
                    reuse.reused(), complement(reuse.reused(), length), invalidated);
            }
        }
        var all = complement(List.of(), length);
        try (var context = new ParseContext(source)) {
            Optional<Token> token = accepted(context, length);
            if (token.isPresent()) {
                return new Outcome(token, Optional.empty(), bounded ? Mode.INITIAL : Mode.UNKNOWN_DEPENDENCY,
                    List.of(), all, invalidated);
            }
            return new Outcome(Optional.empty(), Optional.of(context.getParseFailureDiagnostics()),
                bounded ? Mode.FAILURE : Mode.UNKNOWN_DEPENDENCY, List.of(), all, invalidated);
        }
    }

    /** Parses with the retained subtrees. A failure leaves the diagnostics, or a limit, to a full parse. */
    private Optional<Token> splice(StringSource source, int length) {
        try (var context = new IncrementalParseContext(source, reuse)) {
            Optional<Token> token = accepted(context, length);
            if (token.isPresent()) reuse.accepted();
            return token;
        } catch (org.unlaxer.context.ParseLimitException limit) {
            return Optional.empty();
        }
    }

    private Optional<Token> accepted(ParseContext context, int length) {
        Parsed parsed = root.parse(context);
        var tokens = context.getCurrent().getTokens();
        return parsed.isSucceeded() && context.getConsumedPosition().value() == length && tokens.size() == 1
            ? Optional.of(tokens.get(0)) : Optional.empty();
    }

    private static List<Span> complement(List<Span> spans, int length) {
        var result = new ArrayList<Span>();
        int start = 0;
        for (Span span : spans) {
            if (start < span.start()) result.add(new Span(start, span.start()));
            start = Math.max(start, span.end());
        }
        if (start < length) result.add(new Span(start, length));
        return List.copyOf(result);
    }
}
