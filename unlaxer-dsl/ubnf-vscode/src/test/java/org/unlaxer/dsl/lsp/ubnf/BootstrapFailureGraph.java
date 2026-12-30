package org.unlaxer.dsl.lsp.ubnf;

import java.util.ArrayList;
import java.util.IdentityHashMap;
import com.google.gson.*;
import org.unlaxer.parser.*;
import org.unlaxer.parser.combinator.*;
import org.unlaxer.parser.elementary.*;
import org.unlaxer.dsl.bootstrap.UBNFParsers;

/** Exports parser structure, never observed responses or fixture expectations. */
public final class BootstrapFailureGraph {
    private final IdentityHashMap<Parser, Integer> ids = new IdentityHashMap<>();
    private final ArrayList<Parser> parsers = new ArrayList<>();

    private int id(Parser parser) {
        Integer previous = ids.get(parser);
        if (previous != null) return previous;
        int index = parsers.size();
        ids.put(parser, index);
        parsers.add(parser);
        return index;
    }

    public JsonArray export() {
        id(UBNFParsers.getRootParser());
        JsonArray result = new JsonArray();
        for (int i = 0; i < parsers.size(); i++) {
            Parser parser = parsers.get(i);
            JsonObject node = new JsonObject();
            node.addProperty("name", parser.getClass().getSimpleName());
            JsonArray children = new JsonArray();
            for (Parser child : parser.getChildren()) children.add(id(child));
            node.add("children", children);
            node.addProperty("terminal", parser instanceof TerminalSymbol);
            JsonArray hints = new JsonArray();
            if (parser instanceof TerminalSymbol terminal)
                terminal.expectedDisplayTexts().forEach(hints::add);
            node.add("hints", hints);
            if (parser.getClass().getSimpleName().equals("DeclarationChoice")) {
                node.addProperty("kind", "declarations");
            } else if (parser instanceof WordParser word) {
                node.addProperty("kind", "word");
                node.addProperty("word", word.word.sourceAsString());
                if (word.ignoreCase) throw new IllegalStateException("unexpected insensitive word");
            } else if (parser instanceof SingleCharacterParser || parser instanceof SingleStringParser) {
                node.addProperty("kind", "character");
                // Preserve the Java character predicate, including supplementary input.
                JsonArray ranges = new JsonArray();
                int start = -1;
                for (int cp = 0; cp <= Character.MAX_CODE_POINT + 1; cp++) {
                    boolean match = cp <= Character.MAX_CODE_POINT && (parser instanceof SingleCharacterParser single
                        ? single.isMatch(cp) : ((SingleStringParser) parser).isMatch(new String(Character.toChars(cp))));
                    if (match && start < 0) start = cp;
                    if (!match && start >= 0) {
                        JsonArray range = new JsonArray(); range.add(start); range.add(cp - 1);
                        ranges.add(range); start = -1;
                    }
                }
                node.add("ranges", ranges);
            } else if (parser instanceof UBNFParsers.CommentParser) node.addProperty("kind", "comment");
            else if (parser instanceof ChainInterface) node.addProperty("kind", "chain");
            else if (parser instanceof ChoiceInterface) node.addProperty("kind", "choice");
            else if (parser instanceof Occurs occurs) {
                node.addProperty("kind", occurs.isZeroMatchCheck() ? "zero" : "repeat");
                node.addProperty("min", occurs.min());
                node.addProperty("max", occurs.max());
                occurs.getTerminator().ifPresent(terminator -> node.addProperty("terminator", id(terminator)));
            } else if (parser instanceof Not) node.addProperty("kind", "not");
            else if (parser instanceof NotPropagatableSource) node.addProperty("kind", "invert");
            else if (parser instanceof MatchOnly) node.addProperty("kind", "look");
            else if (parser instanceof ParserWrapper wrapper) {
                node.addProperty("kind", "wrapper");
                if (wrapper.invertMatch || !wrapper.tokenKind.isConsumed())
                    throw new IllegalStateException("unexpected wrapper mode");
            } else if (parser instanceof UBNFParsers.AdjacentLeftParenthesisParser) node.addProperty("kind", "adjacent");
            else if (parser instanceof UBNFParsers.ParameterizedRuleNameParser) node.addProperty("kind", "parameterized");
            else if (parser instanceof org.unlaxer.dsl.bootstrap.LexicalBodyParser) node.addProperty("kind", "lexical");
            else throw new IllegalStateException("unsupported parser " + parser.getClass());
            result.add(node);
        }
        return result;
    }

    public static void main(String[] args) {
        System.out.println(new GsonBuilder().disableHtmlEscaping().create().toJson(new BootstrapFailureGraph().export()));
    }
}
