package org.unlaxer.dsl.codegen.rust;

import java.util.LinkedHashMap;
import java.util.Map;
import org.unlaxer.dsl.runtime.LexicalExpression;

/**
 * Lexical definitions of one {@code parser.rs}: each distinct program is written once as a private
 * function, and every use site calls it (#1210). Numbers follow the first use in rule order, which
 * the native generator ({@code unlaxer-codegen}) shares.
 */
final class LexicalDefinitions {
    private final Map<String, Integer> numbers = new LinkedHashMap<>();
    /** The definitions already exist in the parent module ({@code __preferred_cst}). */
    private final boolean inParent;

    LexicalDefinitions(boolean inParent) {
        this.inParent = inParent;
    }

    String reference(LexicalExpression program) {
        String source = RustBackend.lexicalExpression(program);
        Integer number = numbers.get(source);
        if (number == null) {
            number = numbers.size();
            numbers.put(source, number);
        }
        return call(number);
    }

    /** A call when the grammar already defines the program, otherwise the program itself. */
    String referenceOrInline(LexicalExpression program) {
        String source = RustBackend.lexicalExpression(program);
        Integer number = numbers.get(source);
        return number == null ? source : call(number);
    }

    String functions() {
        if (inParent || numbers.isEmpty()) return "";
        var out = new StringBuilder("\n// Lexical definitions, written once and called by every reference.\n");
        numbers.forEach((program, number) -> out.append("fn __lexical_").append(number)
            .append("() -> unlaxer_runtime::lexical::LexicalExpression {\n    ").append(program).append("\n}\n"));
        return out.toString();
    }

    private String call(int number) {
        return (inParent ? "super::" : "") + "__lexical_" + number + "()";
    }
}
