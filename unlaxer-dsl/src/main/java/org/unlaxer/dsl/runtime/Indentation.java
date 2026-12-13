package org.unlaxer.dsl.runtime;

import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.function.Supplier;
import org.unlaxer.CodePointIndex;
import org.unlaxer.CodePointLength;
import org.unlaxer.Name;
import org.unlaxer.Parsed;
import org.unlaxer.Source;
import org.unlaxer.StringIndex;
import org.unlaxer.Token;
import org.unlaxer.TokenKind;
import org.unlaxer.context.DiagnosticsAgnostic;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.TerminalSymbol;
import org.unlaxer.parser.combinator.NoneChildParser;

/**
 * Indentation-sensitive layout of {@code @indentation: enabled} grammars (#1113, docs/indentation.md).
 *
 * <p>The indentation stack is parse-local state. A block rule runs inside {@link #block}, which
 * restores the caller's stack on success, failure and speculative parses alike. Every change
 * marks the memoization state so that a result computed at one level is never reused at another.
 * The three markers read the raw source: horizontal whitespace is space and tab, a line break is
 * CR or LF, and an indentation level is the exact leading whitespace string.
 *
 * <p>{@link AutomaticSemicolonParser} is the stateless ASI marker of {@code @automaticSemicolon:
 * enabled} grammars (docs/automatic-semicolon.md); it shares the raw-source marker base.
 */
public final class Indentation {
    private Indentation() {}
    private static final Name KEY = Name.of(Indentation.class);

    @SuppressWarnings("unchecked")
    static List<String> levels(ParseContext context) {
        Object levels = context.getGlobalScopeTreeMap().get(KEY);
        return levels == null ? List.of() : (List<String>) levels;
    }
    private static void set(ParseContext context, List<String> levels) {
        if (levels.isEmpty()) context.getGlobalScopeTreeMap().remove(KEY);
        else context.getGlobalScopeTreeMap().put(KEY, levels);
        context.markMemoizationStateChanged();
    }
    /** The caller's indentation stack is always restored, including failed and speculative parses. */
    public static Parsed block(ParseContext context, Supplier<Parsed> operation) {
        List<String> previous = levels(context);
        try { return operation.get(); }
        finally { if (levels(context) != previous) set(context, previous); }
    }

    /** Skips spaces, tabs and line breaks. */
    static int skip(CharSequence source, int position) {
        while (position < source.length() && isLayout(source.charAt(position))) position++;
        return position;
    }
    private static boolean isLayout(char c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; }
    private static boolean isHorizontal(char c) { return c == ' ' || c == '\t'; }
    /** The leading whitespace of the line, when {@code at} is the first non-blank column of a line; otherwise null. */
    static String indentation(CharSequence source, int at) {
        int start = at;
        while (start > 0 && isHorizontal(source.charAt(start - 1))) start--;
        if (start > 0 && source.charAt(start - 1) != '\n' && source.charAt(start - 1) != '\r') return null;
        return source.subSequence(start, at).toString();
    }
    private static String current(List<String> levels) { return levels.isEmpty() ? "" : levels.get(levels.size() - 1); }
    private static boolean deeper(String outer, String inner) { return inner.length() > outer.length() && inner.startsWith(outer); }

    /** INDENT: the next line is strictly deeper than the current level, which it extends. */
    static int indent(List<String> levels, CharSequence source, int start, List<String> pushed) {
        int end = skip(source, start);
        if (end >= source.length()) return -1;
        String level = indentation(source, end);
        if (level == null || !deeper(current(levels), level)) return -1;
        if (pushed != null) pushed.add(level);
        return end;
    }
    /** NEWLINE: the next line continues the current level; at the end of input only at the base level. */
    static int newline(List<String> levels, CharSequence source, int start) {
        int end = skip(source, start);
        if (end >= source.length()) return levels.isEmpty() ? end : -1;
        String level = indentation(source, end);
        return level != null && level.equals(current(levels)) ? end : -1;
    }
    /** DEDENT: zero width; the next line (or the end of input) returns exactly to an enclosing level. */
    static int dedent(List<String> levels, CharSequence source, int start) {
        if (levels.isEmpty()) return -1;
        int end = skip(source, start);
        String level = end >= source.length() ? "" : indentation(source, end);
        if (level == null || !deeper(level, current(levels))) return -1;
        if (!level.isEmpty() && !levels.subList(0, levels.size() - 1).contains(level)) return -1;
        return start;
    }

    /**
     * ASI: the statement ends here when the next token starts a later line, is a closing brace,
     * or is the end of input. Consumes the spaces, tabs and line breaks up to that token.
     */
    static int automaticSemicolon(CharSequence source, int start) {
        int end = skip(source, start);
        if (end >= source.length() || source.charAt(end) == '}') return end;
        for (int at = end; at > 0 && isLayout(source.charAt(at - 1)); at--) {
            char c = source.charAt(at - 1);
            if (c == '\n' || c == '\r') return end;
        }
        return -1;
    }

    /** Atomic marker over raw source; a failure is reported at its start position. */
    abstract static class Marker extends NoneChildParser implements TerminalSymbol, DiagnosticsAgnostic {
        private static final long serialVersionUID = 1L;
        private final String label;
        Marker(String label) { this.label = label; }
        /** End char offset, or -1. Applies the stack change only when {@code apply}. */
        abstract int end(ParseContext context, CharSequence source, int start, boolean apply);
        @Override public Parsed parse(ParseContext context, TokenKind kind, boolean invert) {
            context.startParse(this, context, kind, invert);
            Source source = context.getSource();
            int cp = context.getPosition(kind).value();
            int start = source.toStringIndex(new CodePointIndex(cp)).value();
            // Inverted use is a pure assertion; it changes no level and consumes nothing.
            int end = end(context, source.sourceAsString(), start, !invert);
            boolean success = (end >= 0) != invert;
            if (!success) {
                context.endParse(this, Parsed.FAILED, context, kind, invert);
                return Parsed.FAILED;
            }
            var length = new CodePointLength(invert ? 0 : source.toCodePointIndex(new StringIndex(end)).value() - cp);
            var token = new Token(kind, context.peek(context.getPosition(kind), length), this);
            context.getCurrent().addToken(token, kind);
            if (length.value() > 0) {
                if (kind.isConsumed()) context.consume(length); else context.matchOnly(length);
            }
            Parsed parsed = new Parsed(token);
            context.endParse(this, parsed, context, kind, invert);
            return parsed;
        }
        @Override public Optional<String> expectedDisplayText() { return Optional.of(label); }
        @Override public org.unlaxer.parser.Parser createParser() { return this; }
        @Override public org.unlaxer.parser.Parser getParser() { return this; }
    }
    public static final class IndentParser extends Marker {
        private static final long serialVersionUID = 1L;
        public IndentParser() { super("INDENT"); }
        @Override int end(ParseContext context, CharSequence source, int start, boolean apply) {
            List<String> levels = levels(context);
            List<String> pushed = new ArrayList<>(1);
            int end = indent(levels, source, start, pushed);
            if (end >= 0 && apply) {
                List<String> next = new ArrayList<>(levels);
                next.add(pushed.get(0));
                set(context, List.copyOf(next));
            }
            return end;
        }
    }
    public static final class DedentParser extends Marker {
        private static final long serialVersionUID = 1L;
        public DedentParser() { super("DEDENT"); }
        @Override int end(ParseContext context, CharSequence source, int start, boolean apply) {
            List<String> levels = levels(context);
            int end = dedent(levels, source, start);
            if (end >= 0 && apply) set(context, List.copyOf(levels.subList(0, levels.size() - 1)));
            return end;
        }
    }
    public static final class NewlineParser extends Marker {
        private static final long serialVersionUID = 1L;
        public NewlineParser() { super("NEWLINE"); }
        @Override int end(ParseContext context, CharSequence source, int start, boolean apply) {
            return newline(levels(context), source, start);
        }
    }
    public static final class AutomaticSemicolonParser extends Marker {
        private static final long serialVersionUID = 1L;
        public AutomaticSemicolonParser() { super("ASI"); }
        @Override int end(ParseContext context, CharSequence source, int start, boolean apply) {
            return automaticSemicolon(source, start);
        }
    }
}
