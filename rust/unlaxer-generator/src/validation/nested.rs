//! Java `NestedCaptures.problems`: every rejected owner, in declaration order. The shapes
//! themselves come from the shared analysis; only the order, the owning rule and the text
//! (without the generator's code point suffix) are the validator's own.
use super::*;
use crate::nested_captures::{enabled, expand_aliases, nominal_leaf, shape};
use unlaxer_codegen::Kind;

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
    if annotated(|a| matches!(a, AnnotationKind::LeftAssoc | AnnotationKind::RightAssoc)) {
        return Err(invalid(
            rule,
            "@leftAssoc/@rightAssoc projection of nested captures is not supported yet (#695)",
        ));
    }
    if annotated(|a| matches!(a, AnnotationKind::Eval { .. })) {
        return Err(invalid(
            rule,
            "@eval on a nested capture owner is not supported yet (#694)",
        ));
    }
    if !params.is_empty() && annotated(|a| matches!(a, AnnotationKind::CommonField { .. })) {
        return Err(invalid(
            rule,
            "@commonField on a nested owner with fields is not supported yet (#697)",
        ));
    }
    if grammar.settings.iter().any(|s| s.key == "tokenStream") {
        return Err(invalid(
            rule,
            "token stream with nested captures is not supported yet (#696)",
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
    // Mapping parameters first, then the captures used by @typeof.
    let names = rules::unique(
        params.iter().map(String::as_str).chain(
            elements
                .iter()
                .filter(|e| e.typeof_constraint.is_some())
                .flat_map(|e| [e.capture.as_deref(), e.typeof_constraint.as_deref()])
                .flatten(),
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
    if mixed && grammar.rules.iter().any(reserved) {
        return Err(invalid(
            rule,
            "NestedValue is reserved for the nested mixed sum type",
        ));
    }
    outer(rule, &rule.body, false)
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
            let site = |rule| {
                rules::elements(rule, true)
                    .into_iter()
                    .filter(|e| e.capture.as_ref() == Some(name))
                    .map(|e| &e.element)
                    .collect::<Vec<_>>()
            };
            let (own, theirs) = (site(&owner.body), site(&candidate.body));
            let same = match theirs.as_slice() {
                [theirs] => {
                    shaped(grammar, own[0])? == shaped(grammar, theirs)?
                        && nominal_leaf(grammar, own[0]) == nominal_leaf(grammar, theirs)
                }
                _ => false,
            };
            if !same {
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

/// A capture hidden by an enclosing quantifier would need an implicit container.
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
        ElementKind::Optional(body) | ElementKind::Repeat(body) => outer(rule, body, true),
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
pub(super) fn traversal(body: &RuleBody, depth: usize) -> Result<(), String> {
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
