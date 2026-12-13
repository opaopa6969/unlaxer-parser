package org.unlaxer.dsl.codegen;

import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;

/**
 * The {@code @indentation: enabled} profile (#1113, docs/indentation.md). Only an opted-in grammar
 * reserves INDENT, DEDENT and NEWLINE; every other grammar is unchanged.
 */
public final class Indentations {
    private Indentations() {}
    public static final String SETTING = "indentation";
    public static final String INDENT = "INDENT", DEDENT = "DEDENT", NEWLINE = "NEWLINE";
    public static final Set<String> MARKERS = Set.of(INDENT, DEDENT, NEWLINE);

    public static boolean enabled(GrammarDecl grammar) {
        return grammar.settings().stream().anyMatch(setting -> setting.key().equals(SETTING));
    }
    public static boolean isMarker(GrammarDecl grammar, String name) {
        return MARKERS.contains(name) && enabled(grammar);
    }
    /** A block rule opens one INDENT ... DEDENT region; its parse restores the caller's stack. */
    public static boolean isBlock(GrammarDecl grammar, RuleDecl rule) {
        if (!enabled(grammar)) return false;
        SequenceBody sequence = single(rule.body());
        return sequence != null && sequence.elements().stream().anyMatch(element -> marker(element, INDENT));
    }
    /** Fully qualified runtime parser class of a marker. */
    public static String parserClass(String name) {
        return "org.unlaxer.dsl.runtime.Indentation." + switch (name) {
            case INDENT -> "IndentParser";
            case DEDENT -> "DedentParser";
            default -> "NewlineParser";
        };
    }

    public record Problem(String code, String subject, Object node) {}

    /** Diagnostics in declaration order; the Rust generator reports the same codes and subjects. */
    public static List<Problem> problems(GrammarDecl grammar) {
        List<Problem> problems = new ArrayList<>();
        if (!enabled(grammar)) return problems;
        boolean first = true;
        for (GlobalSetting setting : grammar.settings()) {
            if (!setting.key().equals(SETTING)) continue;
            if (!first || !(setting.value() instanceof StringSettingValue value && value.value().equals("enabled")))
                problems.add(new Problem("E-INDENTATION-SETTING", SETTING, setting));
            first = false;
        }
        for (GlobalSetting setting : grammar.settings()) {
            if (setting.key().equals("tokenStream")) problems.add(new Problem("E-INDENTATION-MODE", "tokenStream", setting));
        }
        for (RuleDecl rule : grammar.rules()) {
            if (MARKERS.contains(rule.name())) problems.add(new Problem("E-INDENTATION-NAME", rule.name(), rule));
            for (Annotation annotation : rule.annotations()) {
                if (annotation instanceof LexicalContextAnnotation) problems.add(new Problem("E-INDENTATION-MODE", "lexicalContext", annotation));
            }
        }
        for (TokenDecl token : grammar.tokens()) {
            if (MARKERS.contains(token.name())) problems.add(new Problem("E-INDENTATION-NAME", token.name(), token));
        }
        for (RuleDecl rule : grammar.rules()) {
            List<AnnotatedElement> captured = new ArrayList<>();
            int[] nested = new int[1];
            walk(rule.body(), true, captured, nested);
            for (AnnotatedElement element : captured) problems.add(new Problem("E-INDENTATION-CAPTURE", rule.name(), element));
            SequenceBody sequence = single(rule.body());
            int indent = -1, dedent = -1, indents = 0, dedents = 0;
            if (sequence != null) for (int i = 0; i < sequence.elements().size(); i++) {
                if (marker(sequence.elements().get(i), INDENT)) { indents++; indent = i; }
                if (marker(sequence.elements().get(i), DEDENT)) { dedents++; dedent = i; }
            }
            if (nested[0] > 0 || indents > 1 || dedents > 1 || indents != dedents || indent > dedent)
                problems.add(new Problem("E-INDENTATION-BLOCK", rule.name(), rule));
        }
        return problems;
    }
    public static void requireValid(GrammarDecl grammar) {
        List<Problem> problems = problems(grammar);
        if (!problems.isEmpty()) throw new IllegalArgumentException(problems.get(0).code() + ": " + problems.get(0).subject());
    }

    private static SequenceBody single(RuleBody body) {
        if (body instanceof SequenceBody sequence) return sequence;
        if (body instanceof ChoiceBody choice && choice.alternatives().size() == 1) return choice.alternatives().get(0);
        return null;
    }
    private static boolean marker(AnnotatedElement element, String name) {
        return element.element() instanceof RuleRefElement ref && ref.namespace().isEmpty() && ref.name().equals(name);
    }
    /** Collects captured markers and counts INDENT / DEDENT outside the rule's own top-level sequence. */
    private static void walk(RuleBody body, boolean top, List<AnnotatedElement> captured, int[] nested) {
        List<SequenceBody> sequences = body instanceof ChoiceBody choice ? choice.alternatives() : List.of((SequenceBody) body);
        boolean direct = top && sequences.size() == 1;
        for (SequenceBody sequence : sequences) for (AnnotatedElement element : sequence.elements()) {
            if (element.element() instanceof RuleRefElement ref && ref.namespace().isEmpty() && MARKERS.contains(ref.name())) {
                if (element.captureName().isPresent() || element.typeofConstraint().isPresent()) captured.add(element);
                if (!direct && !ref.name().equals(NEWLINE)) nested[0]++;
            } else {
                atomic(element.element(), captured, nested);
            }
        }
    }
    private static void atomic(AtomicElement element, List<AnnotatedElement> captured, int[] nested) {
        if (element instanceof TransparentElement transparent) walk(transparent.body(), false, captured, nested);
        else if (element instanceof OptionalElement optional) walk(optional.body(), false, captured, nested);
        else if (element instanceof RepeatElement repeat) walk(repeat.body(), false, captured, nested);
        else if (element instanceof OneOrMoreElement repeat) nestedAtom(repeat.body(), captured, nested);
        else if (element instanceof BoundedRepeatElement repeat) nestedAtom(repeat.body(), captured, nested);
        else if (element instanceof SeparatedElement separated) {
            nestedAtom(separated.element(), captured, nested);
            nestedAtom(separated.separator(), captured, nested);
        }
    }
    private static void nestedAtom(AtomicElement element, List<AnnotatedElement> captured, int[] nested) {
        if (element instanceof RuleRefElement ref && ref.namespace().isEmpty() && MARKERS.contains(ref.name())) {
            if (!ref.name().equals(NEWLINE)) nested[0]++;
        } else {
            atomic(element, captured, nested);
        }
    }
}
