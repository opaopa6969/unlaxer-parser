//! Java `NestedCaptures.problems`: every rejected owner, in declaration order. The shapes
//! themselves come from the shared analysis; only the order, the owning rule and the text
//! (without the generator's code point suffix) are the validator's own.
use super::*;
use crate::common_fields::grouped_sum;
use crate::nested_captures::{associative, enabled, expand_aliases, nominal_leaf, shape, spine};
use unlaxer_codegen::{Cardinality, Kind};

const CODE: &str = "E-NESTED-SHAPE";

pub(super) fn collect(grammar: &GrammarDecl, out: &mut Vec<Issue>) {
    let first = out.len();
    for rule in grammar.rules.iter().filter(|rule| enabled(rule)) {
        if let Err(message) = owner(grammar, rule) {
            out.push(Issue::new(
                CODE,
                message,
                "Use supported explicit nested scalar containers.",
                Some(&rule.name),
            ));
        }
    }
    // Cross-rule comparison only follows bounded validation of every owner.
    if out.len() > first {
        return;
    }
    let mut checked = vec![];
    for rule in grammar.rules.iter().filter(|rule| enabled(rule)) {
        let Some((class, params)) = crate::common_fields::mapping(rule) else {
            continue;
        };
        if checked.contains(&class) {
            continue;
        }
        checked.push(class);
        if let Err(message) = shared(grammar, rule, class, params) {
            out.push(Issue::new(
                CODE,
                message,
                "Use identical recursive field schemas.",
                Some(&rule.name),
            ));
        }
    }
}

fn invalid(rule: &RuleDecl, detail: impl std::fmt::Display) -> String {
    format!("{CODE}: {}: {detail}", rule.name)
}
fn shaped(grammar: &GrammarDecl, atom: &AtomicElement) -> Result<Kind, String> {
    shape(grammar, atom, 0).map_err(|detail| format!("{CODE}: {detail}"))
}

fn owner(grammar: &GrammarDecl, rule: &RuleDecl) -> Result<(), String> {
    traversal(&rule.body, 0)?;
    let annotated = |test: fn(&AnnotationKind) -> bool| has(rule, test);
    if rule
        .annotations
        .iter()
        .filter(|a| matches!(&a.kind, AnnotationKind::Simple { name } if name == "nestedCaptures"))
        .count()
        != 1
    {
        return Err(invalid(rule, "duplicate annotation"));
    }
    if annotated(|a| matches!(a, AnnotationKind::Skip | AnnotationKind::Enum)) {
        return Err(invalid(
            rule,
            "@skip/@enum rules cannot own nested captures",
        ));
    }
    let Some((_, params)) = crate::common_fields::mapping(rule) else {
        return Err(invalid(rule, "@mapping required"));
    };
    let right_associative = annotated(|a| matches!(a, AnnotationKind::RightAssoc));
    if associative(rule) && (spine(rule).is_none() || params != ["left", "op", "right"]) {
        return Err(invalid(
            rule,
            if right_associative {
                "nested @rightAssoc requires left { op Self } with params=[left, op, right]"
            } else {
                "nested @leftAssoc requires left { op right } with params=[left, op, right]"
            },
        ));
    }
    // These kinds read fixed flat fields; a container has no such meaning.
    for annotation in &rule.annotations {
        if let AnnotationKind::Eval { kind, strategy, .. } = &annotation.kind {
            if let Some(kind @ ("conditional" | "binary_arithmetic" | "variable_ref")) =
                kind.as_str()
            {
                if strategy != "manual" {
                    return Err(invalid(
                        rule,
                        format!("@eval(kind='{kind}') on a nested capture owner is not supported"),
                    ));
                }
            }
        }
    }
    if !params.is_empty() && annotated(|a| matches!(a, AnnotationKind::CommonField { .. })) {
        return Err(invalid(
            rule,
            "@commonField on a nested owner requires one captured group of mapped rules and no fields",
        ));
    }
    let elements = rules::elements(&rule.body, true);
    let sites: Vec<(&str, &AtomicElement)> = elements
        .iter()
        .filter_map(|e| Some((e.capture.as_deref()?, &e.element)))
        .collect();
    for element in &elements {
        let Some(reference) = element.typeof_constraint.as_deref() else {
            continue;
        };
        if element.capture.as_deref().is_none_or(str::is_empty) {
            return Err(
                "E-TYPEOF-MISSING-CAPTURE: @typeof must be paired with its own capture".into(),
            );
        }
        if !sites.iter().any(|(name, _)| *name == reference) {
            return Err(format!(
                "E-TYPEOF-UNKNOWN-CAPTURE: @typeof refers to unknown capture '{reference}'"
            ));
        }
    }
    if associative(rule) && elements.iter().any(|e| e.typeof_constraint.is_some()) {
        return Err(invalid(
            rule,
            "@typeof in a nested associative rule is not supported",
        ));
    }
    // Mapping parameters first, then the captures used by @typeof. A grouped sum owner
    // publishes its captured node itself, not a field (#697).
    let group = grouped_sum(grammar, rule);
    let names = rules::unique(
        params.iter().map(String::as_str).chain(
            elements
                .iter()
                .filter(|e| e.typeof_constraint.is_some())
                .flat_map(|e| [e.capture.as_deref(), e.typeof_constraint.as_deref()])
                .flatten()
                .chain(group),
        ),
    );
    if sites.len() != names.len() {
        return Err(invalid(rule, "mapping must name each unique outer capture"));
    }
    let local_trivia = annotated(|a| {
        matches!(
            a,
            AnnotationKind::Whitespace { .. } | AnnotationKind::Interleave { .. }
        )
    });
    let mut mixed = false;
    for field in names {
        let mut found = sites.iter().filter(|(name, _)| *name == field);
        let (Some((_, site)), None) = (found.next(), found.next()) else {
            return Err(invalid(
                rule,
                format!("one capture site required for {field}"),
            ));
        };
        mixed |= match shaped(grammar, site)? {
            Kind::Value => true,
            Kind::Nested { leaf, .. } => *leaf == Kind::Value,
            _ => false,
        };
        if local_trivia && expand_aliases(grammar, site) != **site {
            return Err(invalid(
                rule,
                "nested capture through a helper under rule-local trivia is not supported",
            ));
        }
    }
    let reserved = |candidate: &RuleDecl| {
        crate::common_fields::mapping(candidate)
            .is_some_and(|(class, _)| class == "NestedValue" || class.starts_with("NestedValue."))
            || candidate.name == "NestedValue"
                && has(candidate, |a| matches!(a, AnnotationKind::Enum))
    };
    if mixed && group.is_none() && grammar.rules.iter().any(reserved) {
        return Err(invalid(
            rule,
            "NestedValue is reserved for the nested mixed sum type",
        ));
    }
    // Both sides of a left fold have one element type; a right fold's right side is the rule itself.
    if associative(rule)
        && !right_associative
        && site(grammar, rule, "left")? != site(grammar, rule, "right")?
    {
        return Err(invalid(
            rule,
            "nested @leftAssoc requires the same shape for left and right",
        ));
    }
    outer(rule, &rule.body, false)
}

/// Java `GrammarIR.NestedShape`: the leaf, its containers and the mapped class of a node leaf.
pub(super) type NestedShape = (Kind, Vec<Cardinality>, Option<String>);

/// The shape of the element that the first site of a capture holds.
fn site(grammar: &GrammarDecl, rule: &RuleDecl, name: &str) -> Result<NestedShape, String> {
    let site = rules::elements(&rule.body, true)
        .into_iter()
        .find(|e| e.capture.as_deref() == Some(name))
        .ok_or_else(|| format!("{CODE}: missing capture {name}"))?;
    let (leaf, containers) = match shaped(grammar, &site.element)? {
        Kind::Nested { leaf, containers } => (*leaf, containers),
        leaf => (leaf, vec![]),
    };
    Ok((leaf, containers, nominal_leaf(grammar, &site.element)))
}

/// Java `NestedCaptures.field`: each occurrence that a fold repeats is one item of its list (#695).
pub(super) fn field(
    grammar: &GrammarDecl,
    rule: &RuleDecl,
    name: &str,
) -> Result<NestedShape, String> {
    traversal(&rule.body, 0)?;
    let mut shape = site(grammar, rule, name)?;
    if matches!(name, "op" | "right") && spine(rule).is_some() {
        shape.1.insert(0, Cardinality::Many);
    }
    Ok(shape)
}

/// Recursive containers share their explicit leaf type and complete container shape.
fn shared(
    grammar: &GrammarDecl,
    owner: &RuleDecl,
    class: &str,
    params: &[String],
) -> Result<(), String> {
    for candidate in &grammar.rules {
        let Some((other, names)) = crate::common_fields::mapping(candidate) else {
            continue;
        };
        if other != class || std::ptr::eq(candidate, owner) {
            continue;
        }
        if !enabled(candidate) || names != params {
            return Err(invalid(
                owner,
                format!(
                    "shared nested mapping requires identical opt-in and parameters: {}",
                    candidate.name
                ),
            ));
        }
        for name in params {
            // Both owners passed, so each field has one site.
            if field(grammar, owner, name)? != field(grammar, candidate, name)? {
                return Err(invalid(
                    owner,
                    format!(
                        "shared nested mapping requires identical shape for {name} on {}",
                        candidate.name
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// A capture hidden by an enclosing quantifier, other than a fold, would need an implicit container.
fn outer(rule: &RuleDecl, body: &RuleBody, inside: bool) -> Result<(), String> {
    for element in body.alternatives.iter().flat_map(|s| &s.elements) {
        if inside && element.capture.is_some() {
            return Err(invalid(rule, "capture must own its complete container"));
        }
        outer_atom(rule, &element.element, inside || element.capture.is_some())?;
    }
    Ok(())
}
fn outer_atom(rule: &RuleDecl, atom: &AtomicElement, inside: bool) -> Result<(), String> {
    match &atom.kind {
        ElementKind::Group(body)
        | ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. } => outer(rule, body, inside),
        ElementKind::Optional(body) => outer(rule, body, true),
        ElementKind::Repeat(body) => {
            let fold = spine(rule).is_some_and(|fold| std::ptr::eq(fold, body));
            outer(rule, body, inside || !fold)
        }
        ElementKind::OneOrMore(element) | ElementKind::BoundedRepeat { element, .. } => {
            outer_atom(rule, element, true)
        }
        ElementKind::Separated { element, separator } => {
            outer_atom(rule, element, true)?;
            outer_atom(rule, separator, true)
        }
        _ => Ok(()),
    }
}

/// Bound the recursive capture and typeof visitors before they run.
fn traversal(body: &RuleBody, depth: usize) -> Result<(), String> {
    limit(depth)?;
    for element in body.alternatives.iter().flat_map(|s| &s.elements) {
        traversal_atom(&element.element, depth + 1)?;
    }
    Ok(())
}
fn limit(depth: usize) -> Result<(), String> {
    if depth > 64 {
        return Err(format!("{CODE}: capture traversal depth exceeds 64"));
    }
    Ok(())
}
fn traversal_atom(atom: &AtomicElement, depth: usize) -> Result<(), String> {
    limit(depth)?;
    match &atom.kind {
        ElementKind::Group(body)
        | ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. }
        | ElementKind::Optional(body)
        | ElementKind::Repeat(body) => traversal(body, depth + 1),
        ElementKind::OneOrMore(element) | ElementKind::BoundedRepeat { element, .. } => {
            traversal_atom(element, depth + 1)
        }
        ElementKind::Separated { element, separator } => {
            traversal_atom(element, depth + 1)?;
            traversal_atom(separator, depth + 1)
        }
        _ => Ok(()),
    }
}
