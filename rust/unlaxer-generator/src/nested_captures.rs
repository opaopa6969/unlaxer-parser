use std::collections::{BTreeMap, HashMap, HashSet};
use unlaxer_codegen::{BoundaryKind, Cardinality, Expression, Kind};
use unlaxer_ubnf::{
    AnnotationKind, AtomicElement, ElementKind, GrammarDecl, RuleBody, RuleDecl, SettingValue,
    TokenKind,
};

pub fn enabled(rule: &RuleDecl) -> bool {
    rule.annotations
        .iter()
        .any(|a| matches!(&a.kind, AnnotationKind::Simple { name } if name == "nestedCaptures"))
}
fn error(rule: &RuleDecl, detail: &str) -> String {
    format!(
        "E-NESTED-SHAPE: {}: {detail} at CP {}..{}",
        rule.name, rule.span.codepoint_start, rule.span.codepoint_end
    )
}
pub fn sites(rule: &RuleDecl) -> Result<BTreeMap<String, &AtomicElement>, String> {
    fn body<'a>(
        rule: &RuleDecl,
        value: &'a RuleBody,
        inside: bool,
        depth: usize,
        result: &mut BTreeMap<String, &'a AtomicElement>,
    ) -> Result<(), String> {
        if depth > 64 {
            return Err(error(rule, "capture traversal depth exceeds 64"));
        }
        for sequence in &value.alternatives {
            for element in &sequence.elements {
                if let Some(name) = &element.capture {
                    if inside || result.insert(name.clone(), &element.element).is_some() {
                        return Err(error(rule, "one outer capture site required"));
                    }
                }
                atom(
                    rule,
                    &element.element,
                    inside || element.capture.is_some(),
                    depth + 1,
                    result,
                )?;
            }
        }
        Ok(())
    }
    fn atom<'a>(
        rule: &RuleDecl,
        value: &'a AtomicElement,
        inside: bool,
        depth: usize,
        result: &mut BTreeMap<String, &'a AtomicElement>,
    ) -> Result<(), String> {
        if depth > 64 {
            return Err(error(rule, "capture traversal depth exceeds 64"));
        }
        match &value.kind {
            ElementKind::Repeat(v) if spine(rule).is_some_and(|fold| std::ptr::eq(fold, v)) => {
                body(rule, v, inside, depth + 1, result)?
            }
            ElementKind::OwnedCapture { body: v, .. }
            | ElementKind::CaptureScope(v)
            | ElementKind::Commit { body: v, .. }
            | ElementKind::Label { body: v, .. }
            | ElementKind::Catch { choice: v, .. }
            | ElementKind::Group(v) => body(rule, v, inside, depth + 1, result)?,
            ElementKind::Optional(v) | ElementKind::Repeat(v) => {
                body(rule, v, true, depth + 1, result)?
            }
            ElementKind::OneOrMore(v) | ElementKind::BoundedRepeat { element: v, .. } => {
                atom(rule, v, true, depth + 1, result)?
            }
            ElementKind::Separated { element, separator } => {
                atom(rule, element, true, depth + 1, result)?;
                atom(rule, separator, true, depth + 1, result)?;
            }
            _ => (),
        }
        Ok(())
    }
    let mut result = BTreeMap::new();
    body(rule, &rule.body, false, 0, &mut result)?;
    Ok(result)
}
pub fn validate(grammar: &GrammarDecl) -> Result<(), String> {
    match problems(grammar).into_iter().next() {
        Some((_, message)) => Err(message),
        None => Ok(()),
    }
}
/// Rules that own a rejected nested shape, in declaration order.
pub(crate) fn problem_rules(grammar: &GrammarDecl) -> Vec<String> {
    problems(grammar)
        .into_iter()
        .map(|(rule, _)| rule)
        .collect()
}
fn problems(grammar: &GrammarDecl) -> Vec<(String, String)> {
    let mut result = Vec::new();
    for rule in grammar.rules.iter().filter(|rule| enabled(rule)) {
        if let Err(message) = validate_rule(grammar, rule) {
            result.push((rule.name.clone(), message));
        }
    }
    // Cross-rule comparison only follows bounded validation of every contributor.
    if result.is_empty() {
        let mut checked = HashSet::new();
        for rule in grammar.rules.iter().filter(|rule| enabled(rule)) {
            if let Err(message) = validate_shared(grammar, rule, &mut checked) {
                result.push((rule.name.clone(), message));
            }
        }
    }
    result
}
fn validate_rule(grammar: &GrammarDecl, rule: &RuleDecl) -> Result<(), String> {
    if rule
        .annotations
        .iter()
        .filter(|a| matches!(&a.kind,AnnotationKind::Simple{name} if name=="nestedCaptures"))
        .count()
        != 1
    {
        return Err(error(rule, "duplicate annotation"));
    }
    // Each unsupported combination names its tracking issue; Java uses the same order and text.
    let has = |pred: fn(&AnnotationKind) -> bool| rule.annotations.iter().any(|a| pred(&a.kind));
    // Checked before @mapping: a skipped rule publishes no mapping on either host.
    if has(|k| matches!(k, AnnotationKind::Skip | AnnotationKind::Enum)) {
        return Err(error(rule, "@skip/@enum rules cannot own nested captures"));
    }
    let mapping = rule
        .annotations
        .iter()
        .find_map(|a| {
            if let AnnotationKind::Mapping { class_name, params } = &a.kind {
                Some((class_name, params))
            } else {
                None
            }
        })
        .ok_or_else(|| error(rule, "@mapping required"))?;
    let right_associative = has(|k| matches!(k, AnnotationKind::RightAssoc));
    if associative(rule) && (spine(rule).is_none() || *mapping.1 != ["left", "op", "right"]) {
        return Err(error(
            rule,
            if right_associative {
                "nested @rightAssoc requires left { op Self } with params=[left, op, right]"
            } else {
                "nested @leftAssoc requires left { op right } with params=[left, op, right]"
            },
        ));
    }
    // These kinds read fixed flat fields (condition, name, left/op/right); a container has no such meaning.
    for annotation in &rule.annotations {
        if let AnnotationKind::Eval { kind, strategy, .. } = &annotation.kind {
            if let Some(kind @ ("conditional" | "binary_arithmetic" | "variable_ref")) =
                kind.as_str()
            {
                if strategy != "manual" {
                    return Err(error(
                        rule,
                        &format!("@eval(kind='{kind}') on a nested capture owner is not supported"),
                    ));
                }
            }
        }
    }
    if !mapping.1.is_empty() && has(|k| matches!(k, AnnotationKind::CommonField { .. })) {
        return Err(error(
            rule,
            "@commonField on a nested owner requires one captured group of mapped rules and no fields",
        ));
    }
    let values = sites(rule)?;
    let mut usages = Vec::new();
    crate::lowering::collect_typeof(&rule.body, &mut usages)?;
    for (_, reference) in &usages {
        if !values.contains_key(reference) {
            return Err(format!("E-TYPEOF-UNKNOWN-CAPTURE: {reference}"));
        }
    }
    if associative(rule) && !usages.is_empty() {
        return Err(error(
            rule,
            "@typeof in a nested associative rule is not supported",
        ));
    }
    let typeof_names: Vec<String> = usages
        .into_iter()
        .flat_map(|(a, b)| [a, b])
        // A grouped sum owner publishes its captured node itself, not a field (#697).
        .chain(crate::common_fields::grouped_sum(grammar, rule).map(String::from))
        .collect();
    let names: HashSet<_> = mapping
        .1
        .iter()
        .cloned()
        .chain(typeof_names.iter().cloned())
        .collect();
    if values.len() != names.len() || !names.iter().all(|p| values.contains_key(p)) {
        return Err(error(rule, "mapping must name each unique outer capture"));
    }
    let local_trivia = has_annotation(rule, |k| {
        matches!(
            k,
            AnnotationKind::Whitespace { .. } | AnnotationKind::Interleave { .. }
        )
    });
    // Same field order as Java's captureNames: mapping params, then typeof captures.
    let mut ordered: Vec<&String> = Vec::new();
    for name in mapping.1.iter().chain(typeof_names.iter()) {
        if !ordered.contains(&name) {
            ordered.push(name);
        }
    }
    for value in ordered.iter().map(|name| values[*name]) {
        shape(grammar, value, 0).map_err(|e| error(rule, &e))?;
        // Inlined alias helpers keep the grammar trivia; a rule-local override would differ per host.
        if local_trivia && expand_aliases(grammar, value) != *value {
            return Err(error(
                rule,
                "nested capture through a helper under rule-local trivia is not supported",
            ));
        }
    }
    if crate::common_fields::grouped_sum(grammar, rule).is_none()
        && values
            .values()
            .any(|value| matches!(shape(grammar, value, 0).map(parts), Ok((Kind::Value, _))))
    {
        for candidate in &grammar.rules {
            if candidate.annotations.iter().any(|a| matches!(&a.kind,AnnotationKind::Mapping{class_name,..} if class_name=="NestedValue" || class_name.starts_with("NestedValue.")))
                || candidate.name=="NestedValue" && candidate.annotations.iter().any(|a| matches!(a.kind,AnnotationKind::Enum)) {
                return Err(error(rule,"NestedValue is reserved for the nested mixed sum type"));
            }
        }
    }
    // Both sides of a left fold have one element type; a right fold's right side is the rule itself.
    if associative(rule) && !right_associative {
        let (left, right) = (values["left"], values["right"]);
        if shape(grammar, left, 0)? != shape(grammar, right, 0)?
            || nominal_leaf(grammar, left) != nominal_leaf(grammar, right)
        {
            return Err(error(
                rule,
                "nested @leftAssoc requires the same shape for left and right",
            ));
        }
    }
    Ok(())
}
pub(crate) fn associative(rule: &RuleDecl) -> bool {
    has_annotation(rule, |k| {
        matches!(k, AnnotationKind::LeftAssoc | AnnotationKind::RightAssoc)
    })
}
/// The repetition `op right` that an associative rule folds over; its occurrences are the outer
/// list of both fields (#695). None when the rule is not associative or has another shape.
pub(crate) fn spine(rule: &RuleDecl) -> Option<&RuleBody> {
    fn single(body: &RuleBody) -> Option<&[unlaxer_ubnf::AnnotatedElement]> {
        match body.alternatives.as_slice() {
            [sequence] => Some(&sequence.elements),
            _ => None,
        }
    }
    fn captured(elements: &[unlaxer_ubnf::AnnotatedElement]) -> Vec<&str> {
        elements
            .iter()
            .filter_map(|e| e.capture.as_deref())
            .collect()
    }
    if !associative(rule) {
        return None;
    }
    let right = has_annotation(rule, |k| matches!(k, AnnotationKind::RightAssoc));
    let top = single(&rule.body)?;
    if right && top.len() != 2 || captured(top) != ["left"] {
        return None;
    }
    top.iter()
        .skip_while(|e| e.capture.is_none())
        .skip(1)
        .find_map(|e| {
            let ElementKind::Repeat(body) = &e.element.kind else {
                return None;
            };
            let tail = single(body)?;
            let fold = captured(tail) == ["op", "right"]
                && (!right
                    || tail.len() == 2
                        && matches!(&tail[1].element.kind, ElementKind::RuleRef { name, .. } if *name == rule.name));
            fold.then_some(body)
        })
}
fn validate_shared(
    grammar: &GrammarDecl,
    rule: &RuleDecl,
    checked: &mut HashSet<String>,
) -> Result<(), String> {
    let Some(mapping) = rule.annotations.iter().find_map(|a| match &a.kind {
        AnnotationKind::Mapping { class_name, params } => Some((class_name, params)),
        _ => None,
    }) else {
        return Ok(());
    };
    if !checked.insert(mapping.0.clone()) {
        return Ok(());
    }
    let values = sites(rule)?;
    for candidate in &grammar.rules {
        // Skipped rules publish no mapping, and only the first one counts, matching Java's schema.
        let Some(params) = crate::common_fields::mapping(candidate)
            .filter(|(class, _)| *class == mapping.0.as_str())
            .map(|(_, params)| params)
        else {
            continue;
        };
        if std::ptr::eq(candidate, rule) {
            continue;
        }
        if !enabled(candidate) || params != mapping.1 {
            return Err(error(
                rule,
                &format!(
                    "shared nested mapping requires identical opt-in and parameters: {}",
                    candidate.name
                ),
            ));
        }
        let other_sites = sites(candidate)?;
        for name in mapping.1 {
            let own = values[name];
            let Some(other) = other_sites.get(name) else {
                return Err(error(rule, "shared nested mapping is missing a capture"));
            };
            if field(grammar, rule, name).map_err(|e| error(rule, &e))?
                != field(grammar, candidate, name).map_err(|e| error(rule, &e))?
                || nominal_leaf(grammar, own) != nominal_leaf(grammar, other)
            {
                return Err(error(
                    rule,
                    &format!(
                        "shared nested mapping requires identical shape for {name} on {}",
                        candidate.name
                    ),
                ));
            }
        }
    }
    Ok(())
}
pub(crate) fn nominal_leaf(grammar: &GrammarDecl, atom: &AtomicElement) -> Option<String> {
    if let Some(element) = inlined_alias(grammar, atom) {
        return nominal_leaf(grammar, element);
    }
    match &atom.kind {
        ElementKind::RuleRef { name, .. } => grammar
            .rules
            .iter()
            .find(|r| r.name == *name)
            .and_then(|r| {
                r.annotations.iter().find_map(|a| match &a.kind {
                    AnnotationKind::Mapping { class_name, .. } => Some(class_name.clone()),
                    _ => None,
                })
            }),
        ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. }
        | ElementKind::Group(body)
        | ElementKind::Optional(body)
        | ElementKind::Repeat(body) => {
            let [sequence] = body.alternatives.as_slice() else {
                return None;
            };
            let [element] = sequence.elements.as_slice() else {
                return None;
            };
            nominal_leaf(grammar, &element.element)
        }
        ElementKind::OneOrMore(child)
        | ElementKind::BoundedRepeat { element: child, .. }
        | ElementKind::Separated { element: child, .. } => nominal_leaf(grammar, child),
        _ => None,
    }
}
fn parts(shape: Kind) -> (Kind, Vec<Cardinality>) {
    if let Kind::Nested { leaf, containers } = shape {
        (*leaf, containers)
    } else {
        (shape, Vec::new())
    }
}
fn wrap(container: Cardinality, inner: Kind) -> Kind {
    let (leaf, mut containers) = parts(inner);
    containers.insert(0, container);
    Kind::Nested {
        leaf: Box::new(leaf),
        containers,
    }
}
pub fn shape(grammar: &GrammarDecl, atom: &AtomicElement, depth: usize) -> Result<Kind, String> {
    shape_in(grammar, atom, depth, &mut Expansion::default())
}
/// Alias expansion state of one schema query: the active alias chain (cycle detection) and the
/// successful alias shapes by rule and depth. A shape is a pure function of (rule, depth) once its
/// expansion is acyclic, so the memo keeps validation linear in the number of helper rules instead
/// of exponential in shared multi-element helpers. Java (`NestedCaptures.Expansion`) does the same.
#[derive(Default)]
struct Expansion {
    /// Refuses container alternatives: outside a nested capture, and within CATCH.
    strict: bool,
    stack: Vec<String>,
    memo: HashMap<(String, usize), Kind>,
}
fn shape_in(
    grammar: &GrammarDecl,
    atom: &AtomicElement,
    depth: usize,
    helpers: &mut Expansion,
) -> Result<Kind, String> {
    if depth > 32 {
        return Err("schema depth exceeds 32".into());
    }
    Ok(match &atom.kind {
        ElementKind::Separated { element, .. } => wrap(
            Cardinality::Many,
            shape_in(grammar, element, depth + 1, helpers)?,
        ),
        ElementKind::Optional(v) => wrap(
            Cardinality::Optional,
            body_shape_in(grammar, v, depth + 1, helpers)?,
        ),
        ElementKind::Repeat(v) => wrap(
            Cardinality::Many,
            body_shape_in(grammar, v, depth + 1, helpers)?,
        ),
        ElementKind::OneOrMore(v) | ElementKind::BoundedRepeat { element: v, .. } => {
            wrap(Cardinality::Many, shape_in(grammar, v, depth + 1, helpers)?)
        }
        ElementKind::OwnedCapture { body: v, .. }
        | ElementKind::CaptureScope(v)
        | ElementKind::Commit { body: v, .. }
        | ElementKind::Label { body: v, .. }
        | ElementKind::Group(v) => body_shape_in(grammar, v, depth + 1, helpers)?,
        ElementKind::Catch { choice: v, .. } => {
            // Its operands stay ordinary parsers, so no boundary could classify a container.
            let strict = std::mem::replace(&mut helpers.strict, true);
            let result = body_shape_in(grammar, v, depth + 1, helpers);
            helpers.strict = strict;
            result?
        }
        ElementKind::Terminal(_) | ElementKind::Replay { .. } => Kind::Text,
        ElementKind::RuleRef { name, .. } => {
            let token = grammar.tokens.iter().find(|t| &t.name == name);
            if let Some(token) = token {
                if matches!(&token.kind,TokenKind::Simple{parser_class} if matches!(parser_class.rsplit('.').next(),Some("NumberParser"|"DigitParser")))
                {
                    Kind::Integer
                } else {
                    Kind::Text
                }
            } else {
                let target = grammar
                    .rules
                    .iter()
                    .find(|r| &r.name == name)
                    .ok_or_else(|| format!("unknown rule {name}"))?;
                if has_annotation(target, |k| matches!(k, AnnotationKind::Enum)) {
                    Kind::Enum(target.name.clone())
                } else if !has_annotation(target, |k| matches!(k, AnnotationKind::Skip))
                    && has_annotation(target, |k| matches!(k, AnnotationKind::Mapping { .. }))
                {
                    Kind::Node
                } else {
                    alias_shape(grammar, target, depth, helpers)?
                }
            }
        }
        _ => return Err("unsupported element ErrorElement".into()),
    })
}
fn has_annotation(rule: &RuleDecl, pred: fn(&AnnotationKind) -> bool) -> bool {
    rule.annotations.iter().any(|a| pred(&a.kind))
}
/// An unmapped, unannotated, non-recursive helper is a transparent alias: its body's shape is the
/// shape of the reference. Java (`NestedCaptures.aliasShape`) checks the same conditions in the
/// same order and reports the same text.
fn alias_shape(
    grammar: &GrammarDecl,
    target: &RuleDecl,
    depth: usize,
    helpers: &mut Expansion,
) -> Result<Kind, String> {
    let name = &target.name;
    if helpers.stack.contains(name) {
        return Err(format!(
            "nested capture through recursive helper {name} is not supported"
        ));
    }
    if let Some(cached) = helpers.memo.get(&(name.clone(), depth)) {
        return Ok(cached.clone());
    }
    if has_annotation(target, |k| matches!(k, AnnotationKind::Skip)) {
        return Err(format!(
            "nested capture through @skip rule {name} is not supported"
        ));
    }
    if has_annotation(target, |k| !matches!(k, AnnotationKind::Doc { .. })) {
        return Err(format!(
            "nested capture through annotated helper {name} is not supported"
        ));
    }
    if has_bindings(&target.body) {
        return Err(format!(
            "nested capture through helper {name} with captures is not supported"
        ));
    }
    helpers.stack.push(name.clone());
    let result = body_shape_in(grammar, &target.body, depth + 1, helpers);
    helpers.stack.pop();
    let result = result?;
    if matches!(parts(result.clone()), (Kind::Value, _)) {
        return Err(format!(
            "nested capture through mixed-choice helper {name} is not supported"
        ));
    }
    helpers.memo.insert((name.clone(), depth), result.clone());
    Ok(result)
}
// AST captures, typeof constraints and general bindings stay owned by the rule that declares them.
fn has_bindings(body: &RuleBody) -> bool {
    body.alternatives.iter().any(|sequence| {
        sequence.elements.iter().any(|element| {
            element.capture.is_some()
                || element.typeof_constraint.is_some()
                || atom_has_bindings(&element.element)
        })
    })
}
fn atom_has_bindings(atom: &AtomicElement) -> bool {
    match &atom.kind {
        ElementKind::OwnedCapture { .. }
        | ElementKind::CaptureScope(_)
        | ElementKind::Replay { .. } => true,
        ElementKind::Group(v)
        | ElementKind::Commit { body: v, .. }
        | ElementKind::Label { body: v, .. }
        | ElementKind::Catch { choice: v, .. }
        | ElementKind::Optional(v)
        | ElementKind::Repeat(v) => has_bindings(v),
        ElementKind::OneOrMore(v) | ElementKind::BoundedRepeat { element: v, .. } => {
            atom_has_bindings(v)
        }
        ElementKind::Separated { element, separator } => {
            atom_has_bindings(element) || atom_has_bindings(separator)
        }
        _ => false,
    }
}
/// The transparent alias whose single body element stands for `atom` inside a nested capture, or
/// `None` when the reference stays an ordinary leaf (token, mapped node, enum, or a helper whose
/// body is a choice / multi-element sequence and therefore one text or i32 value). Only used after
/// `validate` accepted the grammar, so no cycle remains.
pub(crate) fn inlined_alias<'a>(
    grammar: &'a GrammarDecl,
    atom: &AtomicElement,
) -> Option<&'a AtomicElement> {
    let ElementKind::RuleRef { name, .. } = &atom.kind else {
        return None;
    };
    if grammar.tokens.iter().any(|t| &t.name == name) {
        return None;
    }
    let rule = grammar.rules.iter().find(|r| &r.name == name)?;
    if has_annotation(rule, |k| {
        matches!(
            k,
            AnnotationKind::Enum | AnnotationKind::Skip | AnnotationKind::Mapping { .. }
        )
    }) {
        return None;
    }
    let [sequence] = rule.body.alternatives.as_slice() else {
        return None;
    };
    let [element] = sequence.elements.as_slice() else {
        return None;
    };
    Some(&element.element)
}
/// Replaces inlined alias references by their single body element along the nested path, exactly
/// where Java's `ParserRuleEmitter.resolveNested` descends: single-element bodies, repeated items
/// and separated items. Multi-element and choice bodies (and separators) stay ordinary parsers.
pub fn expand_aliases(grammar: &GrammarDecl, atom: &AtomicElement) -> AtomicElement {
    if let Some(element) = inlined_alias(grammar, atom) {
        return expand_aliases(grammar, element);
    }
    let single = |v: &RuleBody| expand_single(grammar, v);
    let boxed = |v: &AtomicElement| Box::new(expand_aliases(grammar, v));
    let kind = match &atom.kind {
        ElementKind::Group(v) => ElementKind::Group(single(v)),
        ElementKind::OwnedCapture { name, body: v } => ElementKind::OwnedCapture {
            name: name.clone(),
            body: single(v),
        },
        ElementKind::CaptureScope(v) => ElementKind::CaptureScope(single(v)),
        ElementKind::Optional(v) => ElementKind::Optional(single(v)),
        ElementKind::Repeat(v) => ElementKind::Repeat(single(v)),
        ElementKind::OneOrMore(v) => ElementKind::OneOrMore(boxed(v)),
        ElementKind::BoundedRepeat { element, min, max } => ElementKind::BoundedRepeat {
            element: boxed(element),
            min: *min,
            max: *max,
        },
        ElementKind::Separated { element, separator } => ElementKind::Separated {
            element: boxed(element),
            separator: separator.clone(),
        },
        other => other.clone(),
    };
    AtomicElement {
        kind,
        span: atom.span,
    }
}
fn expand_single(grammar: &GrammarDecl, body: &RuleBody) -> RuleBody {
    let mut result = body.clone();
    if let [sequence] = result.alternatives.as_mut_slice() {
        if let [element] = sequence.elements.as_mut_slice() {
            element.element = expand_aliases(grammar, &element.element);
        }
    }
    result
}
// First helper reference (source order) anywhere in an element, without entering referenced rules.
fn helper_in<'a>(grammar: &GrammarDecl, atom: &'a AtomicElement) -> Option<&'a str> {
    let body = |v: &'a RuleBody| {
        v.alternatives
            .iter()
            .flat_map(|sequence| &sequence.elements)
            .find_map(|element| helper_in(grammar, &element.element))
    };
    match &atom.kind {
        ElementKind::RuleRef { name, .. } => is_helper(grammar, name).then_some(name.as_str()),
        ElementKind::Group(v)
        | ElementKind::OwnedCapture { body: v, .. }
        | ElementKind::CaptureScope(v)
        | ElementKind::Commit { body: v, .. }
        | ElementKind::Label { body: v, .. }
        | ElementKind::Catch { choice: v, .. }
        | ElementKind::Optional(v)
        | ElementKind::Repeat(v) => body(v),
        ElementKind::OneOrMore(v) | ElementKind::BoundedRepeat { element: v, .. } => {
            helper_in(grammar, v)
        }
        ElementKind::Separated { element, separator } => {
            helper_in(grammar, element).or_else(|| helper_in(grammar, separator))
        }
        _ => None,
    }
}
fn is_helper(grammar: &GrammarDecl, name: &str) -> bool {
    !grammar.tokens.iter().any(|t| t.name == name)
        && grammar.rules.iter().any(|r| {
            r.name == name
                && !has_annotation(r, |k| matches!(k, AnnotationKind::Enum))
                && (has_annotation(r, |k| matches!(k, AnnotationKind::Skip))
                    || !has_annotation(r, |k| matches!(k, AnnotationKind::Mapping { .. })))
        })
}
/// Whether a choice in a nested rule is a mixed sum. Container alternatives only count within a
/// capture (`captured`); elsewhere the choice keeps its ordinary parser.
pub(crate) fn mixed(grammar: &GrammarDecl, choice: &RuleBody, captured: bool) -> bool {
    let mut helpers = Expansion {
        strict: !captured,
        ..Expansion::default()
    };
    matches!(
        body_shape_in(grammar, choice, 0, &mut helpers),
        Ok(Kind::Value)
    )
}
fn body_shape_in(
    grammar: &GrammarDecl,
    body: &RuleBody,
    depth: usize,
    helpers: &mut Expansion,
) -> Result<Kind, String> {
    let mut result = None;
    for sequence in &body.alternatives {
        let current = if let [element] = sequence.elements.as_slice() {
            shape_in(grammar, &element.element, depth + 1, helpers)?
        } else {
            for element in &sequence.elements {
                if matches!(
                    shape_in(grammar, &element.element, depth + 1, helpers)?,
                    Kind::Nested { .. } | Kind::Node | Kind::Enum(_) | Kind::Value
                ) {
                    return Err(
                        "multi-element container/mapped group needs an explicit mapped node".into(),
                    );
                }
            }
            Kind::Text
        };
        let current = if let Some(old) = &result {
            let container =
                matches!(old, Kind::Nested { .. }) || matches!(current, Kind::Nested { .. });
            if container && helpers.strict {
                return Err("CATCH with container alternatives is not supported".into());
            }
            if container
                || old != &current
                || matches!(current, Kind::Node | Kind::Enum(_) | Kind::Value)
            {
                Kind::Value
            } else {
                current
            }
        } else {
            current
        };
        result = Some(current);
    }
    let result = result.ok_or("empty body")?;
    // Mixed sums classify each alternative by its own CST node; a helper anywhere inside an
    // alternative would change that classification and its preferred depth. This also keeps mixed
    // detection of choices outside a capture (lowering `mixed_nested`) unchanged: such choices were
    // never mixed before helpers had a nested shape.
    // The leaf counts, as in Java: `((A | B) % H)` around a mixed choice is checked as a whole.
    if matches!(parts(result.clone()), (Kind::Value, _)) {
        for sequence in &body.alternatives {
            if let Some(name) = sequence
                .elements
                .iter()
                .find_map(|element| helper_in(grammar, &element.element))
            {
                return Err(format!(
                    "mixed choice alternative through helper {name} is not supported"
                ));
            }
        }
    }
    Ok(result)
}
/// A nested capture may read trivia around its values: the values then exclude it.
pub fn reads_trivia(grammar: &GrammarDecl) -> bool {
    grammar.rules.iter().any(enabled)
        && (grammar.settings.iter().any(|s| {
            s.key == "comment"
                || s.key == "whitespace"
                    && !matches!(&s.value, SettingValue::String(v) if v.trim().eq_ignore_ascii_case("none"))
        }) || grammar
            .rules
            .iter()
            .flat_map(|rule| &rule.annotations)
            .any(|a| match &a.kind {
                AnnotationKind::Interleave { .. } => true,
                AnnotationKind::Whitespace { style } => !style
                    .as_ref()
                    .is_some_and(|style| style.eq_ignore_ascii_case("none")),
                _ => false,
            }))
}
pub fn field(grammar: &GrammarDecl, rule: &RuleDecl, name: &str) -> Result<Kind, String> {
    // The captured group of a sum owner is the family node itself, whichever variant it holds (#697).
    if crate::common_fields::grouped_sum(grammar, rule).is_some() {
        return Ok(Kind::Nested {
            leaf: Box::new(Kind::Node),
            containers: vec![],
        });
    }
    let values = sites(rule)?;
    let (leaf, mut containers) = parts(shape(grammar, values[name], 0)?);
    if matches!(name, "op" | "right") && spine(rule).is_some() {
        containers.insert(0, Cardinality::Many);
    }
    Ok(Kind::Nested {
        leaf: Box::new(leaf),
        containers,
    })
}
/// `leaf` marks each scalar leaf of a mixed container alternative.
/// With `trivia`, what a one-element sequence or repeated item skips belongs around its value.
pub fn boundary(expression: Expression, leaf: Option<&Kind>, trivia: bool) -> Expression {
    match expression {
        Expression::Sequence(mut v) if trivia && v.len() == 1 && one_value(&v[0]) => {
            Expression::Sequence(vec![boundary(v.remove(0), leaf, trivia)])
        }
        Expression::Delimited(v) if trivia && one_value(&v) => {
            Expression::Delimited(Box::new(boundary(*v, leaf, trivia)))
        }
        other => whole_boundary(other, leaf, trivia),
    }
}
fn one_value(expression: &Expression) -> bool {
    match expression {
        Expression::Sequence(v) if v.len() == 1 => one_value(&v[0]),
        Expression::OwnedCapture { child, .. }
        | Expression::CaptureScope(child)
        | Expression::Commit { child, .. }
        | Expression::Label { child, .. }
        | Expression::Delimited(child) => one_value(child),
        Expression::OptionalExpr(_) | Expression::Repeat { .. } | Expression::Separated { .. } => {
            false
        }
        _ => true,
    }
}
fn whole_boundary(expression: Expression, leaf: Option<&Kind>, trivia: bool) -> Expression {
    let (kind, child) = match expression {
        Expression::Sequence(mut v) if v.len() == 1 => {
            let Expression::CaptureBoundary { kind, child } =
                whole_boundary(v.remove(0), leaf, trivia)
            else {
                unreachable!()
            };
            (kind, Expression::Sequence(vec![*child]))
        }
        Expression::OwnedCapture { name, child } => {
            let Expression::CaptureBoundary { kind, child } = whole_boundary(*child, leaf, trivia)
            else {
                unreachable!()
            };
            (kind, Expression::OwnedCapture { name, child })
        }
        Expression::CaptureScope(v) => {
            let Expression::CaptureBoundary { kind, child } = whole_boundary(*v, leaf, trivia)
            else {
                unreachable!()
            };
            (kind, Expression::CaptureScope(child))
        }
        Expression::Commit { child, message } => {
            let Expression::CaptureBoundary { kind, child } = whole_boundary(*child, leaf, trivia)
            else {
                unreachable!()
            };
            (kind, Expression::Commit { child, message })
        }
        Expression::Label { label, child } => {
            let Expression::CaptureBoundary { kind, child } = whole_boundary(*child, leaf, trivia)
            else {
                unreachable!()
            };
            (kind, Expression::Label { label, child })
        }
        Expression::Delimited(v) => {
            let Expression::CaptureBoundary { kind, child } = whole_boundary(*v, leaf, trivia)
            else {
                unreachable!()
            };
            (kind, Expression::Delimited(child))
        }
        Expression::OptionalExpr(v) => (
            BoundaryKind::Optional,
            Expression::OptionalExpr(Box::new(boundary(*v, leaf, trivia))),
        ),
        Expression::Repeat { child, min, max } => (
            BoundaryKind::List,
            Expression::Repeat {
                child: Box::new(boundary(*child, leaf, trivia)),
                min,
                max,
            },
        ),
        Expression::Separated { child, separator } => (
            BoundaryKind::List,
            Expression::Separated {
                child: Box::new(boundary(*child, leaf, trivia)),
                separator: Box::new(Expression::CaptureBoundary {
                    kind: BoundaryKind::Separator,
                    child: separator,
                }),
            },
        ),
        other => (
            BoundaryKind::Value,
            match leaf {
                Some(Kind::Text) => Expression::TextValue(Box::new(other)),
                Some(Kind::Integer) => Expression::ValueBoundary(Box::new(other)),
                _ => other,
            },
        ),
    };
    Expression::CaptureBoundary {
        kind,
        child: Box::new(child),
    }
}
#[cfg(test)]
mod tests {
    /// 14 levels of helpers that each reference the next one four times: 4^14 alias expansions
    /// without the per-(rule, depth) memo. Java's NestedAliasCaptureConformanceTest checks the same.
    #[test]
    fn shared_multi_element_helpers_validate_in_linear_time() {
        let mut rules = String::new();
        for i in 0..14 {
            let n = i + 1;
            rules.push_str(&format!("H{i} ::= H{n} H{n} H{n} H{n}; "));
        }
        rules.push_str("H14 ::= 'a';");
        let source = format!("grammar G {{ @package: p @root @nestedCaptures @mapping(Root,params=[value]) Root ::= [ H0 ] @value; {rules} }}");
        let file = unlaxer_ubnf::parse(&source).unwrap();
        let started = std::time::Instant::now();
        super::validate(&file.grammars[0]).unwrap();
        let rule = &file.grammars[0].rules[0];
        assert_eq!(
            super::field(&file.grammars[0], rule, "value").unwrap(),
            unlaxer_codegen::Kind::Nested {
                leaf: Box::new(unlaxer_codegen::Kind::Text),
                containers: vec![unlaxer_codegen::Cardinality::Optional],
            }
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }
}
