//! Java `FlatContainerCaptures` (#1155): a flat field capture whose target is a container
//! nested in a one-element group, such as `(('a' % ',')) @f` or `[['a']] @f`. Lowering's
//! `capture` rejects the same captures; this mirrors its decision on the source tree so that
//! authoring diagnostics report it with the owning rule, as the Java validator does.
use super::*;
use crate::nested_captures::enabled;

const CODE: &str = "E-NESTED-CONTAINER-CAPTURE";
const DETAIL: &str = "name the inner element or a mapped wrapper rule";
const HINT: &str = "Capture the inner element, capture a mapped wrapper rule, or use @nestedCaptures to keep the structure.";
const DEPTH: usize = 256;

/// Lowering's message for capture `name` (Java `FlatContainerCaptures.message(name)`).
pub(crate) fn capture_message(name: &str) -> String {
    format!("{CODE}: nested container capture @{name}; {DETAIL}")
}

/// One issue per flat rule that has such a capture, naming its first rejected capture.
pub(super) fn collect(grammar: &GrammarDecl, out: &mut Vec<Issue>) {
    for rule in grammar.rules.iter().filter(|rule| !enabled(rule)) {
        if let Some(name) = rejected(&rule.body, 0) {
            out.push(Issue::new(
                CODE,
                format!(
                    "{CODE}: {}: nested container capture @{name}; {DETAIL}",
                    rule.name
                ),
                HINT,
                Some(&rule.name),
            ));
        }
    }
}

/// The lowered shape of an element, as far as the decision needs it.
enum Shape {
    /// A leaf, a choice or a multi-element sequence: captured whole.
    Other,
    /// A one-element sequence.
    Single(Box<Shape>),
    /// An optional, a repetition or a separated list, with its element.
    Container(Box<Shape>),
}

fn rejected(body: &RuleBody, depth: usize) -> Option<String> {
    if depth > DEPTH {
        return None;
    }
    for sequence in &body.alternatives {
        for element in &sequence.elements {
            // Lowering lowers the captured element before capturing it.
            if let Some(name) = rejected_in(&element.element, depth + 1) {
                return Some(name);
            }
            if let Some(name) = &element.capture {
                if rejects(&shape(&element.element, depth + 1)) {
                    return Some(name.clone());
                }
            }
        }
    }
    None
}

fn rejected_in(element: &AtomicElement, depth: usize) -> Option<String> {
    match &element.kind {
        ElementKind::Group(body)
        | ElementKind::Optional(body)
        | ElementKind::Repeat(body)
        | ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. } => rejected(body, depth),
        ElementKind::OneOrMore(child) | ElementKind::BoundedRepeat { element: child, .. } => {
            rejected_in(child, depth + 1)
        }
        ElementKind::Separated { element, separator } => {
            rejected_in(element, depth + 1).or_else(|| rejected_in(separator, depth + 1))
        }
        _ => None,
    }
}

/// Lowering's `capture(name, expression)`: rejected or not.
fn rejects(shape: &Shape) -> bool {
    match shape {
        Shape::Single(child) => {
            let mut inner = child.as_ref();
            while let Shape::Single(nested) = inner {
                inner = nested;
            }
            matches!(inner, Shape::Container(_))
        }
        Shape::Container(child) => rejects(child),
        Shape::Other => false,
    }
}

fn shape(element: &AtomicElement, depth: usize) -> Shape {
    if depth > DEPTH {
        return Shape::Other;
    }
    match &element.kind {
        ElementKind::Group(body) => body_shape(body, depth + 1),
        // Optional and {...} bodies: lowering unwraps only a single literal or rule reference,
        // which cannot change the decision (a one-element sequence of a leaf is captured whole).
        ElementKind::Optional(body) | ElementKind::Repeat(body) => {
            Shape::Container(Box::new(body_shape(body, depth + 1)))
        }
        ElementKind::OneOrMore(atom) | ElementKind::BoundedRepeat { element: atom, .. } => {
            Shape::Container(Box::new(repeated_atom(atom, depth + 1)))
        }
        ElementKind::Separated { element, .. } => {
            Shape::Container(Box::new(shape(element, depth + 1)))
        }
        _ => Shape::Other,
    }
}

fn body_shape(body: &RuleBody, depth: usize) -> Shape {
    match body.alternatives.as_slice() {
        [sequence] if sequence.elements.len() == 1 => {
            let element = &sequence.elements[0];
            let child = shape(&element.element, depth + 1);
            Shape::Single(Box::new(if element.capture.is_some() {
                captured(child)
            } else {
                child
            }))
        }
        _ => Shape::Other,
    }
}

/// The shape after `capture`: it descends into containers and wraps everything else.
fn captured(shape: Shape) -> Shape {
    match shape {
        Shape::Container(child) => Shape::Container(Box::new(captured(*child))),
        _ => Shape::Other,
    }
}

/// Lowering's `repeated_atom`: a choice or literal is delimited, a sequence stays, others are wrapped.
fn repeated_atom(atom: &AtomicElement, depth: usize) -> Shape {
    if matches!(atom.kind, ElementKind::RuleRef { .. }) {
        return Shape::Other;
    }
    match shape(atom, depth + 1) {
        single @ Shape::Single(_) => single,
        container @ Shape::Container(_) => Shape::Single(Box::new(container)),
        Shape::Other => Shape::Other,
    }
}
