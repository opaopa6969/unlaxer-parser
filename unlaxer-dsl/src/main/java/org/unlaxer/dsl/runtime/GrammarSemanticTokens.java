package org.unlaxer.dsl.runtime;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import org.unlaxer.Token;
import org.unlaxer.TokenKind;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.ascii.BackSlashParser;
import org.unlaxer.parser.ascii.DoubleQuoteParser;
import org.unlaxer.parser.elementary.NumberParser;
import org.unlaxer.parser.elementary.SingleQuoteParser;
import org.unlaxer.parser.elementary.WildCardStringParser;
import org.unlaxer.parser.elementary.WildCardStringTerminatorParser;
import org.unlaxer.parser.elementary.WordParser;
import org.unlaxer.parser.posix.AlphabetNumericUnderScoreParser;
import org.unlaxer.parser.posix.AlphabetUnderScoreParser;

/**
 * Default LSP coloring of generated servers: the terminals a full successful parse committed,
 * classified by the grammar's own literals and built-in token parsers. Other terminals stay uncolored.
 */
public final class GrammarSemanticTokens {
    private GrammarSemanticTokens() {}

    /** The generated legend. The first two entries keep the indices of the legend before grammar coloring. */
    public static final List<String> TYPES = List.of("valid", "invalid", "keyword", "operator", "number", "string", "variable");
    /** The Rust token trace's hard ceiling; a larger parse stays uncolored in both servers. */
    private static final int MAX_LEAVES = 65_536;

    private record Visit(Token token, boolean number) {}
    private record Colored(String type, int start, int end) {}

    /** Encode {@code [deltaLine, deltaStart, UTF-16 length, type, 0]} groups; types missing from {@code legend} are skipped. */
    public static int[] encode(String source, Token root, List<String> legend) {
        int[] points = source.codePoints().toArray();
        var pending = new ArrayDeque<Visit>();
        pending.push(new Visit(root, false));
        var colored = new ArrayList<Colored>();
        int leaves = 0, end = 0;
        while (!pending.isEmpty()) {
            var visit = pending.pop();
            var token = visit.token();
            boolean number = visit.number() || token.parser instanceof NumberParser;
            // UNTIL text has no Rust trace; leave it uncolored in both servers.
            if (token.parser instanceof WildCardStringTerminatorParser) continue;
            var children = token.filteredChildren;
            if (children != null && !children.isEmpty()) {
                for (int index = children.size(); --index >= 0;) pending.push(new Visit(children.get(index), number));
                continue;
            }
            if (++leaves > MAX_LEAVES) return new int[0];
            if (token.tokenKind != TokenKind.consumed || token.source.sourceKind().isDetached()) continue;
            String text = token.source.sourceAsString();
            int from = token.source.offsetFromRoot().value(), to = from + text.codePointCount(0, text.length());
            if (from == to || from < end || to > points.length) continue;
            String type = type(token.parser, number, text);
            if (type == null) continue;
            var previous = colored.isEmpty() ? null : colored.get(colored.size() - 1);
            boolean mergeable = type.equals("number") || type.equals("string") || type.equals("variable");
            if (mergeable && previous != null && previous.end() == from && previous.type().equals(type))
                colored.set(colored.size() - 1, new Colored(type, previous.start(), to));
            else colored.add(new Colored(type, from, to));
            end = to;
        }
        return encode(points, colored, legend);
    }

    private static String type(Parser parser, boolean number, String text) {
        if (number) return "number";
        if (parser instanceof AlphabetUnderScoreParser || parser instanceof AlphabetNumericUnderScoreParser) return "variable";
        if (parser instanceof SingleQuoteParser || parser instanceof DoubleQuoteParser
                || parser instanceof BackSlashParser || parser instanceof WildCardStringParser) return "string";
        if (!(parser instanceof WordParser) && !(parser instanceof Lexing.LiteralParser)) return null;
        if (text.chars().allMatch(unit -> unit == ' ' || unit == '\t' || unit == '\r' || unit == '\n')) return null;
        char first = text.charAt(0);
        return first >= 128 || first == '_' || first >= 'a' && first <= 'z' || first >= 'A' && first <= 'Z' ? "keyword" : "operator";
    }

    /** One entry per line of each span: clients need not support multiline tokens. */
    private static int[] encode(int[] points, List<Colored> colored, List<String> legend) {
        var data = new ArrayList<Integer>();
        int point = 0, line = 0, column = 0, previousLine = 0, previousStart = 0;
        for (var token : colored) {
            int type = legend.indexOf(token.type());
            while (point < token.end()) {
                boolean inside = point >= token.start();
                int start = column;
                // Scan to the span boundary or the next line terminator, whichever comes first.
                int limit = inside ? token.end() : token.start();
                while (point < limit && points[point] != '\r' && points[point] != '\n') column += Character.charCount(points[point++]);
                if (inside && column > start && type >= 0) {
                    data.add(line - previousLine);
                    data.add(line == previousLine ? start - previousStart : start);
                    data.add(column - start);
                    data.add(type);
                    data.add(0);
                    previousLine = line;
                    previousStart = start;
                }
                if (point < limit) {
                    boolean crlf = points[point] == '\r' && point + 1 < points.length && points[point + 1] == '\n';
                    point += crlf ? 2 : 1;
                    line++;
                    column = 0;
                }
            }
        }
        return data.stream().mapToInt(Integer::intValue).toArray();
    }
}
