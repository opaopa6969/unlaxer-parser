//! Java `CommonFieldSchema.build` and `EnumSchema.validate`, in their own check order.
use super::types::{atoms, captured, children, is_enum, is_skipped, Types};
use super::*;
use crate::common_fields::{mapping, rust_name, variants};
use std::collections::{HashMap, HashSet};

const COMMON: &str = "E-COMMONFIELD-MISMATCH";
const COMMON_HINT: &str = "Align family fields and cardinalities.";

pub(super) fn collect(grammar: &GrammarDecl, out: &mut Vec<Issue>) {
    let types = Types::new(grammar);
    match common_fields(&types, false) {
        Err(Failure::Family(rule, detail)) => out.push(Issue::new(
            COMMON,
            format!("{COMMON}: {rule}: {detail}"),
            COMMON_HINT,
            Some(&rule),
        )),
        // The type analysis itself refused the grammar, so no family rule owns it.
        Err(Failure::Analysis(message)) => add(out, COMMON, message, COMMON_HINT),
        Ok(()) => {}
    }
    if let Err(message) = enums(&types) {
        add(
            out,
            "E-ENUM",
            message,
            "Use distinct nonempty literal alternatives and valid enum names.",
        );
    }
}

enum Failure {
    Family(String, String),
    Analysis(String),
}

fn invalid<T>(rule: &RuleDecl, detail: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Family(rule.name.clone(), detail.into()))
}

/// Java `CommonFieldEmitter.families`: the schema check that Rust lowering runs before the IR.
/// A nested leaf also compares its recursive representation, even when its Java type matches.
pub(crate) fn lowering_families(grammar: &GrammarDecl) -> Result<(), String> {
    match common_fields(&Types::new(grammar), true) {
        Err(Failure::Family(rule, detail)) => Err(format!("{COMMON}: {rule}: {detail}")),
        Err(Failure::Analysis(message)) => Err(message),
        Ok(()) => Ok(()),
    }
}

fn common_fields(types: &Types<'_>, nested: bool) -> Result<(), Failure> {
    let grammar = types.grammar;
    let mut normalized = HashMap::new();
    for rule in &grammar.rules {
        let Some((class, _)) = mapping(rule) else {
            continue;
        };
        if class.split('.').count() > 2 {
            return invalid(rule, "nested dotted mapping requires #547");
        }
        if *normalized.entry(rust_name(class)).or_insert(class) != class {
            return invalid(rule, "normalized mapping name collision");
        }
    }
    // Plain sums have the same finite family contract as common-field sums.
    for rule in &grammar.rules {
        if !variants(grammar, rule).is_empty() {
            leaves(grammar, rule, &mut HashSet::new(), &mut vec![])?;
        }
    }
    let mut families = HashSet::new();
    for rule in &grammar.rules {
        let fields: Vec<&String> = rule
            .annotations
            .iter()
            .filter_map(|a| match &a.kind {
                AnnotationKind::CommonField { fields } => Some(fields),
                _ => None,
            })
            .flatten()
            .collect();
        if fields.is_empty() {
            continue;
        }
        let class = match mapping(rule) {
            Some((class, _)) if !variants(grammar, rule).is_empty() => class,
            _ => return invalid(rule, "requires a mapped sum family"),
        };
        if !families.insert(class) {
            return invalid(rule, "duplicate family declaration");
        }
        let view = format!("{}Fields", rust_name(class));
        if normalized.contains_key(&view)
            || grammar.rules.iter().any(|r| is_enum(r) && r.name == view)
        {
            return invalid(rule, "view name collision");
        }
        let mut members = vec![];
        leaves(grammar, rule, &mut HashSet::new(), &mut members)?;
        // Dotted siblings implement their owner even when the choice omits them.
        for sibling in grammar.rules.iter().filter(|r| !is_enum(r)) {
            if let Some((child, _)) = mapping(sibling) {
                if child.starts_with(&format!("{class}.")) {
                    put(&mut members, child, sibling);
                }
            }
        }
        for (index, field) in fields.iter().enumerate() {
            if fields[..index].contains(field) || RESERVED.contains(&field.as_str()) {
                return invalid(rule, format!("duplicate or reserved field {field}"));
            }
            let mut expected = None;
            let mut representation = None;
            for (class, leaf) in &members {
                if !mapping(leaf).unwrap().1.contains(field) {
                    return invalid(rule, format!("missing field {field} on {class}"));
                }
                for contributor in &grammar.rules {
                    if mapping(contributor).is_some_and(|(other, params)| {
                        other == *class
                            && (!params.contains(field)
                                || captured(&contributor.body, field).is_none())
                    }) {
                        return invalid(
                            rule,
                            format!("missing capture {field} on {}", contributor.name),
                        );
                    }
                }
                let java = types.field(leaf, field).map_err(Failure::Analysis)?;
                let actual = match nested && crate::nested_captures::enabled(leaf) {
                    true => Some(
                        super::nested::field(grammar, leaf, field).map_err(Failure::Analysis)?,
                    ),
                    false => None,
                };
                if expected.is_some_and(|previous| previous != java || representation != actual) {
                    return invalid(rule, format!("incompatible field {field} on {class}"));
                }
                expected = Some(java);
                representation = actual;
            }
        }
    }
    Ok(())
}

const RESERVED: [&str; 10] = [
    "span",
    "semantics",
    "getClass",
    "hashCode",
    "toString",
    "clone",
    "finalize",
    "notify",
    "notifyAll",
    "wait",
];

fn put<'a>(members: &mut Vec<(&'a str, &'a RuleDecl)>, class: &'a str, rule: &'a RuleDecl) {
    match members.iter_mut().find(|(name, _)| *name == class) {
        Some(member) => member.1 = rule,
        None => members.push((class, rule)),
    }
}

fn leaves<'a>(
    grammar: &'a GrammarDecl,
    rule: &'a RuleDecl,
    visiting: &mut HashSet<&'a str>,
    members: &mut Vec<(&'a str, &'a RuleDecl)>,
) -> Result<(), Failure> {
    if visiting.len() >= 256 || !visiting.insert(&rule.name) {
        return invalid(rule, "cyclic or over-deep sum family");
    }
    let children = variants(grammar, rule);
    if children.is_empty() {
        put(members, mapping(rule).unwrap().0, rule);
    }
    for child in children {
        leaves(grammar, child, visiting, members)?;
    }
    visiting.remove(rule.name.as_str());
    Ok(())
}

fn enums(types: &Types<'_>) -> Result<(), String> {
    let grammar = types.grammar;
    if !grammar.rules.iter().any(is_enum) {
        return Ok(());
    }
    let mapped = || {
        grammar
            .rules
            .iter()
            .filter(|r| !is_enum(r))
            .filter_map(mapping)
    };
    let mut names = HashSet::from([format!("{}AST", grammar.name)]);
    for (class, _) in mapped() {
        names.insert(class.to_owned());
        if let Some((owner, _)) = class.split_once('.') {
            names.insert(owner.to_owned());
        }
    }
    for rule in grammar.rules.iter().filter(|r| is_enum(r)) {
        let invalid = |reason: String| Err(format!("E-ENUM: {}: {reason}", rule.name));
        if let Err(reason) = enum_rule(rule) {
            return invalid(reason);
        }
        if !names.insert(rule.name.clone()) {
            return invalid(format!("enum type name collision: {}", rule.name));
        }
    }
    if names.contains("EnumValue") {
        return Err("E-ENUM: mapping collides with EnumValue occurrence wrapper".into());
    }
    let mut parameters = HashMap::new();
    for (class, params) in mapped() {
        if *parameters.entry(class).or_insert(params) != params {
            return Err("E-ENUM: incompatible shared mapping field schema".into());
        }
    }
    let root = grammar
        .rules
        .iter()
        .find(|rule| has(rule, |a| matches!(a, AnnotationKind::Root)));
    let projected = root_enums(types, root);
    if let (Some(root), false) = (root, projected.is_empty()) {
        let reference = AtomicElement {
            kind: ElementKind::RuleRef {
                namespace: None,
                name: root.name.clone(),
            },
            span: root.span,
        };
        if !crate::preferred_plan::one_node(grammar, &reference, &types.recursive)? {
            return Err("E-ENUM: root must project exactly one enum value".into());
        }
    }
    let mut methods: HashMap<String, String> = mapped()
        .map(|(class, _)| (method_name(class), class.to_owned()))
        .collect();
    for wrapper in projected {
        let owner = methods
            .entry(method_name(&wrapper))
            .or_insert_with(|| wrapper.clone());
        if *owner != wrapper {
            return Err(format!(
                "E-ENUM: enum root semantic method collision: {wrapper}"
            ));
        }
        if !names.insert(wrapper.clone()) {
            return Err(format!(
                "E-ENUM: enum root wrapper name collision: {wrapper}"
            ));
        }
    }
    Ok(())
}

fn enum_rule(rule: &RuleDecl) -> Result<(), String> {
    if unlaxer_codegen::validate_enum_type(&rule.name).is_err() {
        return Err("invalid or reserved enum type name".into());
    }
    let mut literals = vec![];
    for sequence in &rule.body.alternatives {
        let [item] = sequence.elements.as_slice() else {
            return Err("requires one literal per alternative".into());
        };
        match &item.element.kind {
            ElementKind::Terminal(text)
                if item.capture.is_none() && item.typeof_constraint.is_none() =>
            {
                literals.push(text);
            }
            _ => return Err("requires uncaptured literal alternatives".into()),
        }
    }
    let (mut names, mut texts) = (vec![], vec![]);
    for literal in literals {
        let text = literal.java_utf8_stream();
        let name = match literal.as_str().map(unlaxer_codegen::enum_constant_name) {
            Some(Ok(name)) => name,
            _ => return Err(format!("invalid enum constant name for literal: {text}")),
        };
        if texts.contains(&literal) {
            return Err(format!("duplicate enum literal: {text}"));
        }
        if names.contains(&name) {
            return Err(format!("enum constant name collision: {name}"));
        }
        texts.push(literal);
        names.push(name);
    }
    if names.is_empty() {
        return Err("requires at least one literal".into());
    }
    let annotations = rule.annotations.iter().map(|a| &a.kind);
    if annotations
        .clone()
        .filter(|a| matches!(a, AnnotationKind::Enum))
        .count()
        != 1
        || annotations.clone().any(|a| match a {
            AnnotationKind::Mapping { params, .. } => !params.is_empty(),
            AnnotationKind::Skip
            | AnnotationKind::Eval { .. }
            | AnnotationKind::CommonField { .. } => true,
            _ => false,
        })
    {
        return Err("conflicting or duplicate @enum annotation".into());
    }
    Ok(())
}

/// Wrapper types of the enums projected before the first mapped AST boundary.
fn root_enums(types: &Types<'_>, root: Option<&RuleDecl>) -> Vec<String> {
    let mut pending: std::collections::VecDeque<&RuleDecl> = root.into_iter().collect();
    let (mut visited, mut result) = (HashSet::new(), vec![]);
    while let Some(rule) = pending.pop_front() {
        if !visited.insert(rule.name.as_str()) || is_skipped(rule) {
            continue;
        }
        if is_enum(rule) {
            result.push(format!("{}Node", rule.name));
        } else if mapping(rule).is_none() {
            let mut queue: std::collections::VecDeque<_> = atoms(&rule.body).into();
            while let Some(atom) = queue.pop_front() {
                match &atom.kind {
                    ElementKind::RuleRef { name, .. } => {
                        pending.extend(types.rules.get(name.as_str()).copied());
                    }
                    _ => queue.extend(children(atom)),
                }
            }
        }
    }
    result
}

fn method_name(class: &str) -> String {
    let mut result = String::new();
    let mut previous = ' ';
    for c in class.chars() {
        if c.is_ascii_uppercase() && (previous.is_ascii_lowercase() || previous.is_ascii_digit()) {
            result.push('_');
        }
        result.push(c.to_ascii_lowercase());
        previous = c;
    }
    result
}
