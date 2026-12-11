package org.unlaxer.dsl.bootstrap;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import java.util.Set;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFSourceSnapshot.Span;

/**
 * Explicit error recovery (#1069). The strict entry points of {@link UBNFMapper} are unaffected:
 * only a caller that asks for a partial AST gets one, always together with what it leaves out.
 *
 * <p>After a strict failure the source is cut into declarations at their terminators. Each one that
 * the strict frontend accepts by itself stays, at its original position. The native frontend's
 * {@code recovery} module follows the same steps.
 */
public final class UBNFRecovery {
    /** What a problem leaves out of the partial AST; UNKNOWN is text without a recognizable declaration. */
    public enum Construct {
        GRAMMAR, IMPORT, SETTING, TOKEN, RULE, UNKNOWN;
        @Override public String toString() { return name().toLowerCase(Locale.ROOT); }
    }

    /**
     * @param name the declared name, when there is one
     * @param span the text left out; for a grammar without its closing brace, the header
     */
    public record Problem(Construct construct, Optional<String> name, Span span) {}

    /** A partial AST with the problems in source order; complete exactly when there are none. */
    public record Recovered(UBNFSourceSnapshot snapshot, List<Problem> problems) {
        public Recovered { problems = List.copyOf(problems); }
    }

    /** Parse as {@link UBNFMapper#parseWithSource}, or keep the declarations that can be parsed. */
    public static Recovered parse(String source) {
        try {
            return new Recovered(UBNFMapper.parseWithSource(source), List.of());
        } catch (RuntimeException strictFailure) {
            var recovery = new UBNFRecovery(source);
            var builder = new UBNFSourceSnapshot.Builder(source);
            var grammars = recovery.file(builder);
            var problems = recovery.problems;
            problems.sort(Comparator.comparingInt((Problem problem) -> problem.span().start())
                .thenComparingInt(problem -> problem.span().end()));
            if (problems.isEmpty()) problems.add(new Problem(Construct.UNKNOWN, Optional.empty(),
                new Span(0, source.codePointCount(0, source.length()))));
            return new Recovered(UBNFMapper.snapshot(grammars, builder), problems);
        }
    }

    /** Offsets are UTF-16 units ({@code from}, {@code to}) and code points; {@code first} on its line. */
    private record Lexeme(String text, int from, int to, int start, int end, boolean first) {
        boolean word() {
            char c = text.charAt(0);
            return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c == '_';
        }
    }

    /** Lexeme indices, end exclusive. */
    private record Item(Construct construct, Optional<String> name, int start, int end) {}

    private final String source;
    private final List<Lexeme> lexemes;
    /** Indices of the braces that close a grammar. */
    private final Set<Integer> closing = new HashSet<>();
    private final List<Problem> problems = new ArrayList<>();

    private UBNFRecovery(String source) {
        this.source = source;
        lexemes = scan(source);
        boolean last = true;
        for (int at = lexemes.size() - 1; at >= 0; at--) {
            last |= header(at) || is(at, "}") && is(at + 1, "grammar");
            if (is(at, "}") && last) {
                closing.add(at);
                last = false;
            }
        }
    }

    /** The lexemes of any text. A quote that its line does not close ends with the line. */
    private static List<Lexeme> scan(String source) {
        var out = new ArrayList<Lexeme>();
        boolean first = true;
        for (int from = 0, start = 0, to; from < source.length(); from = to) {
            char c = source.charAt(from);
            int line = from;
            boolean lexeme = true;
            to = from + 1;
            if (" \t\n\r\u000b\f".indexOf(c) >= 0) {
                first |= c == '\r' || c == '\n';
                lexeme = false;
            } else if (source.startsWith("//", from)) {
                to = lineEnd(source, from);
                lexeme = false;
            } else if (source.startsWith("/*", from) && source.indexOf("*/", from + 2) >= 0) {
                to = source.indexOf("*/", from + 2) + 2;
                lexeme = false;
            } else if (letter(c)) {
                while (to < source.length() && (letter(source.charAt(to)) || digit(source.charAt(to)))) to++;
            } else if (digit(c)) {
                while (to < source.length() && digit(source.charAt(to))) to++;
            } else if (source.startsWith("::=", from)) {
                to = from + 3;
            } else if (c == '\'') {
                line = lineEnd(source, from);
                while (to < line && source.charAt(to) != '\'') to += source.charAt(to) == '\\' ? 2 : 1;
                to = Math.min(line, to + 1);
            } else {
                to = source.offsetByCodePoints(from, 1);
            }
            int end = start + source.codePointCount(from, to);
            if (lexeme) {
                out.add(new Lexeme(source.substring(from, to), from, to, start, end, first));
                first = false;
            }
            start = end;
        }
        return out;
    }
    private static int lineEnd(String source, int at) {
        while (at < source.length() && source.charAt(at) != '\r' && source.charAt(at) != '\n') at++;
        return at;
    }
    private static boolean letter(char c) { return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c == '_'; }
    private static boolean digit(char c) { return c >= '0' && c <= '9'; }

    private boolean is(int at, String text) { return at < lexemes.size() && lexemes.get(at).text().equals(text); }
    private boolean word(int at) { return at < lexemes.size() && lexemes.get(at).word(); }
    private String text(int start, int end) { return source.substring(lexemes.get(start).from(), lexemes.get(end - 1).to()); }
    private Optional<String> name(int at) { return word(at) ? Optional.of(lexemes.get(at).text()) : Optional.empty(); }
    private void problem(Construct construct, Optional<String> name, int start, int end) {
        problems.add(new Problem(construct, name, new Span(lexemes.get(start).start(), lexemes.get(end - 1).end())));
    }

    private boolean header(int at) { return is(at, "grammar") && word(at + 1) && is(at + 2, "{"); }
    /** Only the last brace before the next grammar closes one: others belong to broken rules. */
    private boolean closes(int at) { return closing.contains(at); }
    private boolean token(int at) { return is(at, "token") && word(at + 1) && (is(at + 2, "=") || is(at + 2, "::=")); }
    /** The index of {@code ::=} when {@code name ::=} or {@code name(parameters) ::=} starts here, or -1. */
    private int rule(int at) {
        if (!word(at)) return -1;
        int end = at + 1;
        if (is(end, "(")) {
            end++;
            while (word(end) || is(end, ",") || is(end, "=")) end++;
            if (!is(end, ")")) return -1;
            end++;
        }
        return is(end, "::=") ? end : -1;
    }

    private List<GrammarDecl> file(UBNFSourceSnapshot.Builder builder) {
        var grammars = new ArrayList<GrammarDecl>();
        for (int at = 0; at < lexemes.size();) {
            if (header(at)) {
                at = grammar(at, builder, grammars);
                continue;
            }
            int start = at;
            while (at < lexemes.size() && !header(at)) at++;
            problem(is(start, "grammar") ? Construct.GRAMMAR : Construct.UNKNOWN, Optional.empty(), start, at);
        }
        return grammars;
    }

    /** The index after the grammar that starts here. */
    private int grammar(int start, UBNFSourceSnapshot.Builder builder, List<GrammarDecl> grammars) {
        var name = name(start + 1);
        var items = new ArrayList<Item>();
        int at = start + 3;
        while (at < lexemes.size() && !closes(at) && !header(at)) {
            var item = item(at);
            at = item.end();
            items.add(item);
        }
        boolean closed = closes(at);
        int end = closed ? at + 1 : at;
        if (!closed) problem(Construct.GRAMMAR, name, start, start + 3);
        var kept = select(text(start, start + 3), items);
        build(start, kept, end, closed, builder).ifPresentOrElse(grammars::add,
            () -> problem(Construct.GRAMMAR, name, start, end));
        return end;
    }

    private Item item(int start) {
        if (is(start, "@") && is(start + 1, "import")) {
            boolean shaped = word(start + 2) && is(start + 3, "from")
                && start + 4 < lexemes.size() && lexemes.get(start + 4).text().startsWith("'");
            return new Item(Construct.IMPORT, name(start + 2), start, shaped ? start + 5 : resume(start + 2));
        }
        if (is(start, "@") && word(start + 1) && is(start + 2, ":"))
            return new Item(Construct.SETTING, name(start + 1), start, setting(start + 3));
        if (is(start, "token") && word(start + 1))
            return new Item(Construct.TOKEN, name(start + 1), start, is(start + 2, "::=") ? terminator(start + 3, true)
                : is(start + 2, "=") && word(start + 3) ? tokenValue(start + 4) : resume(start + 2));
        int end = terminator(start, false);
        for (int at = start; at < end; at++)
            if (rule(at) >= 0) return new Item(Construct.RULE, name(at), start, end);
        return new Item(Construct.UNKNOWN, Optional.empty(), start, end);
    }

    private int dotted(int at) {
        while (is(at, ".") && word(at + 1)) at += 2;
        return at;
    }

    /** After {@code key :}. */
    private int setting(int at) {
        if (!is(at, "{")) {
            if (at >= lexemes.size()) return at;
            char c = lexemes.get(at).text().charAt(0);
            return c != '_' && letter(c) || digit(c) ? dotted(at + 1) : resume(at);
        }
        int end = at + 1;
        while (word(end) && is(end + 1, ":") && end + 2 < lexemes.size()) end += 3;
        return is(end, "}") ? end + 1 : resume(end);
    }

    /** After {@code token name = value}, whose value is a class name or a call. */
    private int tokenValue(int at) {
        int end = dotted(at);
        if (!is(end, "(")) return end;
        while (end < lexemes.size() && !is(end, ")")) {
            if (is(end, ";") || token(end) || rule(end) >= 0 || closes(end)) return resume(at);
            end++;
        }
        return Math.min(lexemes.size(), end + 1);
    }

    /** Where the next declaration can start, for one that has no terminator. */
    private int resume(int at) {
        while (at < lexemes.size() && !closes(at)) {
            if (is(at, ";")) return at + 1;
            if (is(at, "@") || token(at) || rule(at) >= 0 || header(at)) break;
            at++;
        }
        return at;
    }

    /** After {@code ;}, or before the declaration that follows a missing one. */
    private int terminator(int start, boolean defined) {
        int at = start;
        while (at < lexemes.size() && !closes(at)) {
            if (is(at, ";")) return at + 1;
            if (at > start && (is(at, "@") && is(at + 1, "import") || token(at) || header(at))) break;
            if (rule(at) >= 0) {
                if (defined) return annotated(start, at);
                defined = true;
            }
            at++;
        }
        return at;
    }

    /** The start of the annotations of the rule name at {@code at}: those written on their own lines. */
    private int annotated(int start, int at) {
        int first = at;
        for (int end = at;;) {
            int name = end - 1;
            if (is(name, ")")) {
                for (int depth = 1; depth > 0 && name > start;) {
                    name--;
                    if (is(name, ")")) depth++;
                    if (is(name, "(")) depth--;
                }
                name--;
            }
            if (name <= start + 1 || !word(name) || !is(name - 1, "@")) return first;
            end = name - 1;
            if (lexemes.get(end).first()) first = end;
        }
    }

    /** The items that the strict frontend accepts, in its order of declarations; the rest are problems. */
    private List<Item> select(String header, List<Item> items) {
        // A call needs the declaration of its parameterized rule, but not a correct one.
        record Stub(String name, String text) {}
        var stubs = new ArrayList<Stub>();
        for (var item : items) if (item.construct() == Construct.RULE) {
            for (int at = item.start(); at < item.end(); at++) {
                int define = rule(at);
                if (define < 0) continue;
                if (define > at + 1) stubs.add(new Stub(lexemes.get(at).text(), text(at, define) + " ::= 'x';\n"));
                break;
            }
        }
        var kept = new ArrayList<Item>();
        var settings = new StringBuilder();
        for (var item : items) {
            String text = text(item.start(), item.end());
            boolean ordered = kept.isEmpty() || kept.get(kept.size() - 1).construct().compareTo(item.construct()) <= 0;
            String context = header + "\n" + settings;
            if (item.construct() == Construct.RULE) {
                var stubbed = new StringBuilder(context);
                for (var stub : stubs) if (!item.name().equals(Optional.of(stub.name()))) stubbed.append(stub.text());
                if (strict(stubbed + "}")) context = stubbed.toString();
            }
            if (ordered && item.construct() != Construct.UNKNOWN && strict(context + text + "\n}")) {
                if (item.construct() == Construct.SETTING) settings.append(text).append('\n');
                kept.add(item);
            } else {
                problem(item.construct(), item.name(), item.start(), item.end());
            }
        }
        return kept;
    }

    private static boolean strict(String source) {
        try {
            UBNFMapper.parse(source);
            return true;
        } catch (RuntimeException failure) {
            return false;
        }
    }

    /** Parse the kept items where they are: everything else becomes as many spaces as code points. */
    private Optional<GrammarDecl> build(int start, List<Item> kept, int end, boolean closed, UBNFSourceSnapshot.Builder builder) {
        var text = new StringBuilder();
        int written = 0;
        written = keep(text, written, start, start + 3);
        for (var item : kept) written = keep(text, written, item.start(), item.end());
        if (closed) written = keep(text, written, end - 1, end);
        else text.append(" ".repeat(lexemes.get(end - 1).end() - written)).append('}');
        try {
            return Optional.of(UBNFMapper.recoverGrammar(text.toString(), builder,
                new Span(lexemes.get(start).start(), lexemes.get(end - 1).end())));
        } catch (RuntimeException failure) {
            return Optional.empty();
        }
    }

    /** Append lexemes at their code point positions, after {@code written} code points. */
    private int keep(StringBuilder text, int written, int start, int end) {
        var first = lexemes.get(start);
        var last = lexemes.get(end - 1);
        text.append(" ".repeat(first.start() - written)).append(source, first.from(), last.to());
        return last.end();
    }
}
