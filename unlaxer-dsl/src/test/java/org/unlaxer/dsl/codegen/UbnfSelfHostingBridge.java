package org.unlaxer.dsl.codegen;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Optional;
import java.util.function.Function;
import org.unlaxer.dsl.bootstrap.CodePointEscapes;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.runtime.LexicalExpression;
import org.unlaxer.dsl.runtime.LexicalExpression.Op;

/**
 * The generators' input from what the parser and mapper generated from {@code ubnf.ubnf} produced (#1069):
 * their canonical JSON, the same in Java and Rust. The twin is {@code ubnf_self_hosting.rs}.
 */
final class UbnfSelfHostingBridge {
    /** Character classes of a format 2 grammar have code point escapes. */
    private boolean formatTwo;

    static UBNFFile file(JsonObject node) {
        return new UBNFFile(list(node, "grammars", grammar -> new UbnfSelfHostingBridge().grammar(grammar)));
    }

    private GrammarDecl grammar(JsonObject node) {
        var settings = list(node, "settings", UbnfSelfHostingBridge::setting);
        formatTwo = settings.contains(new GlobalSetting("ubnf", new StringSettingValue("v2")));
        return org.unlaxer.dsl.bootstrap.LexicalCompiler.resolveScalarBuiltins(new GrammarDecl(text(node, "name"),
            list(node, "imports", value -> new ImportDecl(text(value, "alias"), literal(value, "path"))),
            settings, list(node, "tokens", this::token), list(node, "rules", this::rule)));
    }

    private static GlobalSetting setting(JsonObject node) {
        String key = text(node, "key");
        var value = node(node, "value");
        if (type(value).equals("BlockSettingValue")) return new GlobalSetting(key, new BlockSettingValue(
            list(value, "entries", entry -> new KeyValuePair(text(entry, "key"), literal(entry, "value")))));
        var name = fields(value).get("value");
        String text = name.isJsonPrimitive() ? name.getAsString() : dotted(name.getAsJsonObject());
        return new GlobalSetting(key, new StringSettingValue(key.equals("ubnf") && text.equals("2") ? "v2" : text));
    }

    private TokenDecl token(JsonObject node) {
        String name = text(node, "name");
        if (fields(node).get("value").isJsonPrimitive())
            return new TokenDecl.Declarative(name, LexicalExpression.leaf(Op.XID_IDENTIFIER, ""));
        var value = node(node, "value");
        return switch (type(value)) {
            case "DeclarativeTokenValue" -> new TokenDecl.Declarative(name, lexical(node(value, "source")));
            case "UntilExpression" -> new TokenDecl.Until(name, literal(value, "terminator"));
            case "NegationExpression" -> new TokenDecl.Negation(name, formatTwo ? characters(value, "chars") : literal(value, "chars"));
            case "LookaheadExpression" -> new TokenDecl.Lookahead(name, literal(value, "pattern"));
            case "NegativeLookaheadExpression" -> new TokenDecl.NegativeLookahead(name, literal(value, "pattern"));
            case "CharRangeExpression" -> {
                int min = CodePointEscapes.boundary(formatTwo ? characters(value, "min") : literal(value, "min"));
                int max = CodePointEscapes.boundary(formatTwo ? characters(value, "max") : literal(value, "max"));
                yield max > 0xffff
                    ? new TokenDecl.Declarative(name, new LexicalExpression(Op.RANGE, "", min, max, List.of()))
                    : new TokenDecl.CharRange(name, (char) min, (char) max);
            }
            case "CIExpression" -> new TokenDecl.CaseInsensitive(name, literal(value, "word"));
            case "AdapterExpression" -> new TokenDecl.Adapter(name, literal(value, "id"), text(value, "version"));
            case "AnyExpression" -> new TokenDecl.Any(name);
            case "EofExpression" -> new TokenDecl.Eof(name);
            case "EmptyExpression" -> new TokenDecl.Empty(name);
            case "DottedIdentifier" -> new TokenDecl.Simple(name, dotted(value));
            default -> throw new AssertionError(value);
        };
    }

    private LexicalExpression lexical(JsonObject node) {
        return switch (type(node)) {
            case "LexicalChoice" -> children(Op.CHOICE, list(node, "alternatives", this::lexical));
            case "LexicalSequence" -> children(Op.SEQUENCE, list(node, "elements", this::lexical));
            case "LexicalElement" -> {
                var atom = lexical(node(node, "atom"));
                var postfix = optional(node, "postfix");
                if (postfix.isPresent()) yield LexicalExpression.repeat(atom, postfix.get().equals("+") ? 1 : 0, postfix.get().equals("?") ? 1 : -1);
                if (absent(node, "bounds")) yield atom;
                var bounds = node(node, "bounds");
                int min = Integer.parseInt(text(bounds, "min"));
                yield LexicalExpression.repeat(atom, min, optional(bounds, "max").map(Integer::parseInt).orElse(absent(bounds, "open") ? min : -1));
            }
            case "LexicalLiteral" -> LexicalExpression.leaf(Op.LITERAL, literal(node, "value"));
            case "LexicalGroup" -> lexical(node(node, "body"));
            case "LexicalOptional" -> LexicalExpression.repeat(lexical(node(node, "body")), 0, 1);
            case "LexicalRepeat" -> LexicalExpression.repeat(lexical(node(node, "body")), 0, -1);
            case "LexicalLookahead" -> LexicalExpression.node(Op.LOOK, lexical(node(node, "body")));
            case "LexicalNegativeLookahead" -> LexicalExpression.node(Op.NOT, lexical(node(node, "body")));
            case "LexicalCapture" -> new LexicalExpression(Op.CAPTURE, text(node, "name"), 0, 0, List.of(lexical(node(node, "body"))));
            case "LexicalSameAs" -> LexicalExpression.leaf(Op.BACKREF, text(node, "name"));
            case "LexicalNegation" -> LexicalExpression.leaf(Op.EXCEPT, characters(node, "chars"));
            case "LexicalRange" -> new LexicalExpression(Op.RANGE, "", CodePointEscapes.boundary(characters(node, "min")),
                CodePointEscapes.boundary(characters(node, "max")), List.of());
            case "LexicalXidIdentifier" -> LexicalExpression.leaf(Op.XID_IDENTIFIER, "");
            case "LexicalReference" -> {
                String name = dotted(node(node, "name"));
                yield List.of("ANY", "EOF", "BOF", "BOL", "EOL").contains(name)
                    ? LexicalExpression.leaf(Op.valueOf(name), "") : LexicalExpression.leaf(Op.REF, name);
            }
            default -> throw new AssertionError(node);
        };
    }
    private static LexicalExpression children(Op op, List<LexicalExpression> values) {
        return LexicalExpression.node(op, values.toArray(LexicalExpression[]::new));
    }

    private RuleDecl rule(JsonObject node) {
        return new RuleDecl(list(node, "annotations", UbnfSelfHostingBridge::annotation), text(node, "name"), body(node, "body"));
    }

    private static Annotation annotation(JsonObject node) {
        return switch (type(node)) {
            case "RootAnnotation" -> new RootAnnotation();
            case "MappingAnnotation" -> new MappingAnnotation(dotted(node(node, "className")), texts(node, "paramNames"));
            case "EvalAnnotation" -> {
                var params = new LinkedHashMap<String, String>();
                for (var entry : list(node, "params", value -> value)) params.put(text(entry, "key"), literal(entry, "value"));
                String strategy = params.remove("strategy");
                yield new EvalAnnotation(literal(node, "kind"), strategy == null ? "default" : strategy, params);
            }
            case "WhitespaceAnnotation" -> new WhitespaceAnnotation(optional(node, "style"));
            case "InterleaveAnnotation" -> new InterleaveAnnotation(text(node, "profile"));
            case "LexicalContextAnnotation" -> new LexicalContextAnnotation(literals(node, "tokens"), literals(node, "literals"));
            case "BackrefAnnotation" -> new BackrefAnnotation(text(node, "name"));
            case "ScopeTreeAnnotation" -> new ScopeTreeAnnotation(text(node, "mode"));
            case "DeclaresAnnotation" -> new DeclaresAnnotation(text(node, "symbol"), optional(node, "description").orElse(null));
            case "CatalogAnnotation" -> new CatalogAnnotation(literal(node, "context"));
            case "LeftAssocAnnotation" -> new LeftAssocAnnotation();
            case "RightAssocAnnotation" -> new RightAssocAnnotation();
            case "LongestChoiceAnnotation" -> new LongestChoiceAnnotation();
            case "UniqueLongestChoiceAnnotation" -> new UniqueLongestChoiceAnnotation();
            case "NamePredicateAnnotation" -> new NamePredicateAnnotation(literal(node, "snapshot"), literal(node, "version"),
                literal(node, "name"), literal(node, "kind"));
            case "PredicateAnnotation" -> new PredicateAnnotation(literal(node, "name"));
            case "PredictiveChoiceAnnotation" -> new PredictiveChoiceAnnotation();
            case "PrecedenceAnnotation" -> new PrecedenceAnnotation(Integer.parseInt(text(node, "level")));
            case "DocAnnotation" -> new DocAnnotation(literal(node, "text"));
            case "RecoveryAnnotation" -> absent(node, "syncTokens")
                ? new RecoveryAnnotation(RecoveryMode.valueOf(text(node, "mode").toUpperCase(java.util.Locale.ROOT)), List.of())
                : new RecoveryAnnotation(RecoveryMode.SYNC, Arrays.stream(literal(node, "syncTokens").split(","))
                    .map(String::trim).filter(value -> !value.isEmpty()).toList());
            case "SkipAnnotation" -> new SkipAnnotation();
            case "CommonFieldAnnotation" -> new CommonFieldAnnotation(texts(node, "fieldNames"));
            case "EnumAnnotation" -> new EnumAnnotation();
            case "SimpleAnnotation" -> new SimpleAnnotation(text(node, "name"));
            default -> throw new AssertionError(node);
        };
    }

    private static RuleBody body(JsonObject node, String field) {
        return new ChoiceBody(list(node(node, field), "alternatives",
            sequence -> new SequenceBody(list(sequence, "elements", UbnfSelfHostingBridge::element))));
    }

    private static AnnotatedElement element(JsonObject node) {
        AtomicElement element = atom(node(node, "element"));
        var postfix = optional(node, "postfix");
        if (postfix.isPresent()) element = switch (postfix.get()) {
            case "+" -> new OneOrMoreElement(element);
            case "*" -> new RepeatElement(wrap(element));
            default -> new OptionalElement(wrap(element));
        };
        else if (!absent(node, "bounds")) {
            var bounds = node(node, "bounds");
            int min = Integer.parseInt(text(bounds, "min"));
            element = new BoundedRepeatElement(element, min, optional(bounds, "max").map(Integer::parseInt)
                .orElse(absent(bounds, "open") ? min : BoundedRepeatElement.UNBOUNDED));
        } else if (!absent(node, "separator")) element = new SeparatedElement(element, atom(node(node, "separator")));
        return new AnnotatedElement(element, optional(node, "captureName"), absent(node, "typeofConstraint") ? Optional.empty()
            : Optional.of(new TypeofElement(text(node(node, "typeofConstraint"), "captureName"))));
    }
    private static RuleBody wrap(AtomicElement element) {
        return new SequenceBody(List.of(new AnnotatedElement(element, Optional.empty(), Optional.empty())));
    }

    private static AtomicElement atom(JsonObject node) {
        return switch (type(node)) {
            case "OwnedCaptureElement" -> new OwnedCaptureElement(text(node, "name"), body(node, "body"));
            case "ReplayElement" -> new ReplayElement(text(node, "name"));
            case "CaptureScopeElement" -> new CaptureScopeElement(body(node, "body"));
            case "CommitElement" -> new CommitElement(body(node, "body"),
                absent(node, "message") ? Optional.empty() : Optional.of(literal(node, "message")));
            case "LabelElement" -> new LabelElement(text(node, "label"), body(node, "body"));
            case "CatchElement" -> new CatchElement(new GroupElement(body(node, "body")),
                new GroupElement(body(node, "alternative")), texts(node, "labels"));
            case "GroupElement" -> new GroupElement(body(node, "body"));
            case "OptionalElement" -> new OptionalElement(body(node, "body"));
            case "RepeatElement" -> new RepeatElement(body(node, "body"));
            case "ErrorElement" -> new ErrorElement(literal(node, "message"));
            case "TerminalElement" -> new TerminalElement(literal(node, "value"));
            case "RuleRefElement" -> {
                var namespace = texts(node, "namespace");
                yield new RuleRefElement(namespace.isEmpty() ? Optional.empty()
                    : Optional.of(String.join(".", namespace)), text(node, "name"));
            }
            default -> throw new AssertionError(node);
        };
    }

    private static String type(JsonObject node) { return node.get("type").getAsString(); }
    private static JsonObject fields(JsonObject node) { return node.getAsJsonObject("fields"); }
    private static JsonObject node(JsonObject node, String field) { return fields(node).getAsJsonObject(field); }
    private static boolean absent(JsonObject node, String field) { return fields(node).get(field).isJsonNull(); }
    private static String text(JsonObject node, String field) { return fields(node).get(field).getAsString(); }
    private static Optional<String> optional(JsonObject node, String field) {
        return absent(node, field) ? Optional.empty() : Optional.of(text(node, field));
    }
    /** A mapped string literal has no quotes, but still its escapes. */
    private static String literal(JsonObject node, String field) { return UBNFMapper.processEscapes(text(node, field)); }
    private static String characters(JsonObject node, String field) { return CodePointEscapes.decode("'" + text(node, field) + "'"); }
    private static String dotted(JsonObject node) { return String.join(".", texts(node, "parts")); }
    private static List<String> texts(JsonObject node, String field) {
        var result = new ArrayList<String>();
        for (JsonElement value : fields(node).getAsJsonArray(field)) result.add(value.getAsString());
        return List.copyOf(result);
    }
    private static List<String> literals(JsonObject node, String field) {
        return texts(node, field).stream().map(UBNFMapper::processEscapes).toList();
    }
    private static <T> List<T> list(JsonObject node, String field, Function<JsonObject, T> map) {
        JsonArray values = fields(node).getAsJsonArray(field);
        var result = new ArrayList<T>();
        for (JsonElement value : values) result.add(map.apply(value.getAsJsonObject()));
        return List.copyOf(result);
    }
}
