package org.unlaxer.dsl.codegen;

import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;

/** A distinct sum keeps legacy flat Object fields and their consumers unchanged. */
final class NestedMixedEmitter {
    private NestedMixedEmitter() {}
    static String ast(GrammarDecl grammar) {
        String ast=grammar.name()+"AST";
        var variants=new java.util.ArrayList<String>(java.util.List.of("NestedValue.Text","NestedValue.Integer","NestedValue.Node"));
        for(var rule:grammar.rules())if(EnumSchema.isEnum(rule))variants.add("NestedValue.Enum"+rule.name());
        boolean containers=NestedCaptures.hasMixedContainers(grammar);
        if(containers)variants.addAll(java.util.List.of("NestedValue.Optional","NestedValue.List"));
        var out=new StringBuilder("    /** One typed nested scalar occurrence; wrappers retain source identity. */\n    sealed interface NestedValue permits "+String.join(", ",variants)+" {\n");
        out.append("        record Text(java.lang.String value) implements NestedValue { public Text { java.util.Objects.requireNonNull(value); } }\n")
            .append("        record Integer(int value) implements NestedValue {}\n")
            .append("        record Node(").append(ast).append(" value) implements NestedValue { public Node { java.util.Objects.requireNonNull(value); } }\n");
        for(var rule:grammar.rules())if(EnumSchema.isEnum(rule))out.append("        record Enum").append(rule.name()).append('(').append(ast).append('.').append(rule.name())
            .append(" value) implements NestedValue { public Enum").append(rule.name()).append(" { java.util.Objects.requireNonNull(value); } }\n");
        if(containers)out.append("        record Optional(java.util.Optional<NestedValue> value) implements NestedValue { public Optional { java.util.Objects.requireNonNull(value); } }\n")
            .append("        record List(java.util.List<NestedValue> value) implements NestedValue { public List { value = java.util.List.copyOf(value); } }\n");
        return out.append("    }\n\n").toString();
    }
    static String mapper(GrammarDecl grammar) {
        String ast=grammar.name()+"AST", value=ast+".NestedValue";
        var out=new StringBuilder("    private static java.lang.String nestedMixedSourceText(Token token) {\n        if (MAPPING_GUARD != null) MAPPING_GUARD.text(token);\n        return token.source.sourceAsString();\n    }\n\n");
        out.append("    private static ").append(value).append(" mapNestedValue(Token token) {\n        guardVisit(token);\n");
        out.append("        if (hasCaptureBinding(token, \"#nested:text\")) return registerNodeSourceSpan(new ").append(value).append(".Text(nestedMixedSourceText(token)), token);\n")
            .append("        if (hasCaptureBinding(token, \"#nested:integer\")) {\n            try { return registerNodeSourceSpan(new ").append(value).append(".Integer(java.lang.Integer.parseInt(nestedMixedSourceText(token).trim())), token); }\n")
            .append("            catch (java.lang.NumberFormatException error) { throw new java.lang.IllegalArgumentException(\"invalid i32 nested mixed capture at \" + token.source.offsetFromRoot().value(), error); }\n        }\n");
        for(var rule:grammar.rules())if(EnumSchema.isEnum(rule))out.append("        if (token.parser instanceof ").append(grammar.name()).append("Parsers.").append(rule.name()).append("Parser) return registerNodeSourceSpan(new ")
            .append(value).append(".Enum").append(rule.name()).append('(').append(ast).append('.').append(rule.name()).append(".fromText(tokenTextCompat(token))), token);\n");
        boolean containers=NestedCaptures.hasMixedContainers(grammar);
        if(containers)out.append("        if (token.parser instanceof org.unlaxer.parser.combinator.CaptureBoundaryParser boundary) switch (boundary.boundaryKind()) {\n")
            .append("            case OPTIONAL -> {\n                var items = mapNestedItems(token);\n                if (items.size() > 1) throw new java.lang.IllegalArgumentException(\"expected nested optional boundary\");\n")
            .append("                return registerNodeSourceSpan(new ").append(value).append(".Optional(items.stream().findFirst()), token);\n            }\n")
            .append("            case LIST -> { return registerNodeSourceSpan(new ").append(value).append(".List(mapNestedItems(token)), token); }\n            default -> { }\n        }\n");
        out.append("        var node=mapToken(token);\n        return node==null?null:registerNodeSourceSpan(new ").append(value).append(".Node(node), token);\n    }\n\n");
        if(containers)out.append(ITEMS.replace("__VALUE__",value));
        return out.toString();
    }
    /** Items of a container alternative: each direct boundary is one value; separators are opaque. */
    private static final String ITEMS = """
        private static java.util.List<__VALUE__> mapNestedItems(Token container) {
            var result = new java.util.ArrayList<__VALUE__>();
            var pending = new java.util.ArrayDeque<Token>();
            pushNestedChildren(container, pending);
            while (!pending.isEmpty()) {
                Token token = pending.pop();
                guardVisit(token);
                if (!(token.parser instanceof org.unlaxer.parser.combinator.CaptureBoundaryParser boundary)) pushNestedChildren(token, pending);
                else switch (boundary.boundaryKind()) {
                    case SEPARATOR -> { }
                    case VALUE -> result.add(mapNestedItem(token));
                    default -> result.add(mapNestedValue(token));
                }
            }
            return result;
        }
        private static __VALUE__ mapNestedItem(Token leaf) {
            __VALUE__ result = null;
            var pending = new java.util.ArrayDeque<Token>();
            pushNestedChildren(leaf, pending);
            while (!pending.isEmpty()) {
                Token token = pending.pop();
                var value = mapNestedValue(token);
                if (value == null) pushNestedChildren(token, pending);
                else if (result != null) throw new java.lang.IllegalArgumentException("expected one nested mixed value at " + leaf.source.offsetFromRoot().value());
                else result = value;
            }
            if (result == null) throw new java.lang.IllegalArgumentException("expected one nested mixed value at " + leaf.source.offsetFromRoot().value());
            return result;
        }
        private static void pushNestedChildren(Token token, java.util.ArrayDeque<Token> pending) {
            var children = token.getOriginalChildren();
            for (int i = children.size() - 1; i >= 0; i--) pending.push(children.get(i));
        }

    """.replaceAll("(?m)^    (?=\\S)", "    ");
}
