package org.unlaxer.dsl.codegen;

import java.util.ArrayList;
import java.util.List;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;

/**
 * Flat field captures whose target is a container nested in a one-element group (#1155).
 *
 * <p>A flat capture (a rule without {@code @nestedCaptures}) on a quantifier denotes its
 * elements. When the captured expression, or the element of a captured quantifier, is a
 * one-element group around another optional, repetition or separated list (for example
 * {@code (('a' % ',')) @f}, {@code [['a']] @f}, {@code [{'a'}] @f}, {@code ('a'+) @f}), the
 * flat API has no faithful value: the Java generator used to type it as {@code Object} or
 * {@code Optional<String>} and drop elements, while both Rust paths rejected it. All hosts now
 * reject it with {@value #CODE}: name the inner element, use a mapped wrapper rule, or
 * {@code @nestedCaptures} to keep the structure.
 *
 * <p>The decision mirrors the Rust lowering ({@code RustGrammarLowering.capture} and native
 * {@code lowering.rs} {@code capture}) on the source tree: a one-element sequence wrapping (through
 * further one-element sequences) a container is rejected, and a container is descended into.
 * {@code FlatContainerCapturesConformanceTest} compares both decisions on generated grammars.
 */
public final class FlatContainerCaptures {
    public static final String CODE = "E-NESTED-CONTAINER-CAPTURE";
    public static final String DETAIL = "name the inner element or a mapped wrapper rule";
    public static final String HINT =
        "Capture the inner element, capture a mapped wrapper rule, or use @nestedCaptures to keep the structure.";

    private FlatContainerCaptures() {}

    /** The lowered shape of an element, as far as the decision needs it. */
    private sealed interface Shape permits Other, Single, Container {}
    /** Anything the capture wraps whole: a leaf, a choice, a multi-element sequence. */
    private record Other() implements Shape {}
    /** A one-element sequence. */
    private record Single(Shape child) implements Shape {}
    /** An optional, a repetition or a separated list; {@code child} is its element. */
    private record Container(Shape child) implements Shape {}

    private static final Shape OTHER = new Other();

    /** The lowering's message for capture {@code name}. */
    public static String message(String name) {
        return CODE + ": nested container capture @" + name + "; " + DETAIL;
    }

    /** The validator's message: the owning rule, then the lowering's text. */
    public static String message(String rule, String name) {
        return CODE + ": " + rule + ": nested container capture @" + name + "; " + DETAIL;
    }

    public static void requireValid(GrammarDecl grammar) {
        var issues = problems(grammar);
        if (!issues.isEmpty()) throw new IllegalArgumentException(issues.get(0).message());
    }

    /** One issue per flat rule that has such a capture, naming its first rejected capture. */
    public static List<GrammarValidator.ValidationIssue> problems(GrammarDecl grammar) {
        var result = new ArrayList<GrammarValidator.ValidationIssue>();
        for (RuleDecl rule : grammar.rules()) {
            if (NestedCaptures.enabled(rule)) continue;
            String name = rejected(rule.body(), 0);
            if (name != null) result.add(new GrammarValidator.ValidationIssue(CODE, message(rule.name(), name), HINT, rule.name()));
        }
        return List.copyOf(result);
    }

    /** The first rejected capture in {@code body}, in source order, else null. */
    private static String rejected(RuleBody body, int depth) {
        if (depth > 256) return null; // deeper source shapes are refused by the depth checks
        if (body instanceof ChoiceBody choice) {
            for (SequenceBody alternative : choice.alternatives()) {
                String name = rejected(alternative, depth + 1);
                if (name != null) return name;
            }
            return null;
        }
        if (body instanceof SequenceBody sequence) {
            for (AnnotatedElement element : sequence.elements()) {
                // The lowering lowers the captured element before capturing it.
                String inner = rejected(element.element(), depth + 1);
                if (inner != null) return inner;
                if (element.captureName().isPresent() && rejectsCapture(shape(element.element(), depth + 1)))
                    return element.captureName().get();
            }
        }
        return null;
    }

    /** The first rejected capture nested inside an element, else null. */
    private static String rejected(AtomicElement element, int depth) {
        if (element instanceof GroupElement group) return rejected(group.body(), depth);
        if (element instanceof OptionalElement optional) return rejected(optional.body(), depth);
        if (element instanceof RepeatElement repeat) return rejected(repeat.body(), depth);
        if (element instanceof OneOrMoreElement repeat) return rejected(repeat.body(), depth + 1);
        if (element instanceof BoundedRepeatElement repeat) return rejected(repeat.body(), depth + 1);
        if (element instanceof SeparatedElement separated)
            return first(rejected(separated.element(), depth + 1), rejected(separated.separator(), depth + 1));
        if (element instanceof OwnedCaptureElement capture) return rejected(capture.body(), depth);
        if (element instanceof CaptureScopeElement scope) return rejected(scope.body(), depth);
        if (element instanceof CommitElement commit) return rejected(commit.body(), depth);
        if (element instanceof LabelElement label) return rejected(label.body(), depth);
        if (element instanceof CatchElement caught)
            return first(rejected(caught.child().body(), depth), rejected(caught.alternative().body(), depth));
        return null;
    }

    private static String first(String a, String b) {
        return a != null ? a : b;
    }

    /** {@code capture(name, expression)} of the Rust lowering: rejected or not. */
    private static boolean rejectsCapture(Shape shape) {
        if (shape instanceof Single single) {
            Shape inner = single.child();
            while (inner instanceof Single nested) inner = nested.child();
            return inner instanceof Container;
        }
        if (shape instanceof Container container) return rejectsCapture(container.child());
        return false;
    }

    private static Shape shape(AtomicElement element, int depth) {
        if (depth > 256) return OTHER;
        if (element instanceof GroupElement group) return body(group.body(), depth + 1);
        // Optional and {...} bodies: the lowering unwraps only a single literal or rule reference,
        // which cannot change the decision (a one-element sequence of a leaf is captured whole).
        if (element instanceof OptionalElement optional) return new Container(body(optional.body(), depth + 1));
        if (element instanceof RepeatElement repeat) return new Container(body(repeat.body(), depth + 1));
        if (element instanceof OneOrMoreElement repeat) return new Container(repeatedAtom(repeat.body(), depth + 1));
        if (element instanceof BoundedRepeatElement repeat) return new Container(repeatedAtom(repeat.body(), depth + 1));
        if (element instanceof SeparatedElement separated) return new Container(shape(separated.element(), depth + 1));
        return OTHER;
    }

    private static Shape body(RuleBody body, int depth) {
        if (body instanceof ChoiceBody choice)
            return choice.alternatives().size() == 1 ? body(choice.alternatives().get(0), depth + 1) : OTHER;
        if (body instanceof SequenceBody sequence && sequence.elements().size() == 1) {
            AnnotatedElement element = sequence.elements().get(0);
            Shape child = shape(element.element(), depth + 1);
            return new Single(element.captureName().isPresent() ? captured(child) : child);
        }
        return OTHER;
    }

    /** The shape after {@code capture}: it descends into containers and wraps everything else. */
    private static Shape captured(Shape shape) {
        return shape instanceof Container container ? new Container(captured(container.child())) : OTHER;
    }

    /** The lowering's {@code repeatedAtom}: a choice or literal is delimited, a sequence stays, others are wrapped. */
    private static Shape repeatedAtom(AtomicElement atom, int depth) {
        if (atom instanceof RuleRefElement) return OTHER;
        Shape child = shape(atom, depth + 1);
        if (child instanceof Single) return child;
        if (child instanceof Container) return new Single(child);
        return OTHER;
    }
}
