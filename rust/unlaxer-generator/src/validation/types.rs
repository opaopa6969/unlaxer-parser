//! Java's source-level field types (`ASTGenerator.inferType`, `MapperTypeResolver`,
//! `SharedPlainSchema`, `SharedAssocSchema`, `EnumSchema.valueType`). Common fields compare
//! these spellings, so the authoring diagnostics need them without a lowered grammar.
//! Semantic cardinality and recursive shapes are the generator's own analyses.
use super::has;
use crate::common_fields::mapping;
use crate::preferred_plan::{capture_contract, contains_mapped_ref, RecursiveShapes, ValueFamily};
use std::collections::{HashMap, HashSet};
use unlaxer_codegen::{Cardinality, Kind};
use unlaxer_ubnf::*;

type Result<T> = std::result::Result<T, String>;

pub(super) struct Types<'a> {
    pub grammar: &'a GrammarDecl,
    pub recursive: RecursiveShapes<'a>,
    /// The last declaration of each name, as Java's name maps keep it.
    pub rules: HashMap<&'a str, &'a RuleDecl>,
    indices: HashMap<&'a str, usize>,
    ast: String,
    has_enum: bool,
}

/// A capture site with its enclosing optional and repeated contexts.
struct Site<'a> {
    element: &'a AtomicElement,
    optional: bool,
    repeated: bool,
}

enum ValueShape<'a> {
    Atom(&'a AtomicElement),
    Body(&'a RuleBody),
}

pub(super) fn is_enum(rule: &RuleDecl) -> bool {
    has(rule, |a| matches!(a, AnnotationKind::Enum))
}
pub(super) fn is_skipped(rule: &RuleDecl) -> bool {
    has(rule, |a| matches!(a, AnnotationKind::Skip))
}
fn associative(rule: &RuleDecl) -> bool {
    has(rule, |a| {
        matches!(a, AnnotationKind::LeftAssoc | AnnotationKind::RightAssoc)
    })
}
/// An associativity annotation folds only a mapping with all three operator parameters.
fn folds(rule: &RuleDecl) -> bool {
    associative(rule)
        && mapping(rule)
            .is_some_and(|(_, params)| ["left", "op", "right"].iter().all(|p| named(params, p)))
}
fn named(params: &[String], name: &str) -> bool {
    params.iter().any(|p| p == name)
}
/// The body of a CST-transparent element (Java `TransparentElement`).
pub(super) fn transparent(atom: &AtomicElement) -> Option<&RuleBody> {
    match &atom.kind {
        ElementKind::Group(body)
        | ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. } => Some(body),
        _ => None,
    }
}
fn single(body: &RuleBody) -> Option<&AtomicElement> {
    let [sequence] = body.alternatives.as_slice() else {
        return None;
    };
    let [item] = sequence.elements.as_slice() else {
        return None;
    };
    Some(&item.element)
}
/// Elements below a capture's own cardinality wrappers, without separators.
pub(super) fn children(atom: &AtomicElement) -> Vec<&AtomicElement> {
    match &atom.kind {
        ElementKind::Optional(body) | ElementKind::Repeat(body) => atoms(body),
        ElementKind::OneOrMore(element)
        | ElementKind::BoundedRepeat { element, .. }
        | ElementKind::Separated { element, .. } => vec![element],
        _ => transparent(atom).map(atoms).unwrap_or_default(),
    }
}
pub(super) fn atoms(body: &RuleBody) -> Vec<&AtomicElement> {
    body.alternatives
        .iter()
        .flat_map(|s| &s.elements)
        .map(|e| &e.element)
        .collect()
}
fn sites<'a>(
    body: &'a RuleBody,
    name: &str,
    optional: bool,
    repeated: bool,
    out: &mut Vec<Site<'a>>,
) {
    for item in body.alternatives.iter().flat_map(|s| &s.elements) {
        if item.capture.as_deref() == Some(name) {
            out.push(Site {
                element: &item.element,
                optional,
                repeated,
            });
        }
        atom_sites(&item.element, name, optional, repeated, out);
    }
}
fn atom_sites<'a>(
    atom: &'a AtomicElement,
    name: &str,
    optional: bool,
    repeated: bool,
    out: &mut Vec<Site<'a>>,
) {
    match &atom.kind {
        ElementKind::Optional(body) => sites(body, name, true, repeated, out),
        ElementKind::Repeat(body) => sites(body, name, optional, true, out),
        ElementKind::OneOrMore(element)
        | ElementKind::BoundedRepeat { element, .. }
        | ElementKind::Separated { element, .. } => atom_sites(element, name, optional, true, out),
        _ => {
            if let Some(body) = transparent(atom) {
                sites(body, name, optional, repeated, out);
            }
        }
    }
}
/// The first captured element in source order (Java `findCapturedElement`).
pub(super) fn captured<'a>(body: &'a RuleBody, name: &str) -> Option<&'a AtomicElement> {
    let mut found = vec![];
    sites(body, name, false, false, &mut found);
    found.first().map(|site| site.element)
}
fn boxed(java: &str) -> &str {
    if java == "int" {
        "Integer"
    } else {
        java
    }
}
fn container(wrapper: &str, inner: &str) -> String {
    format!("{wrapper}<{}>", boxed(inner))
}
fn unwrap<'a>(java: &'a str, wrapper: &str) -> Option<&'a str> {
    java.strip_prefix(wrapper)?
        .strip_prefix('<')?
        .strip_suffix('>')
}
fn only(types: Vec<String>) -> String {
    let mut types = super::rules::unique(types);
    if types.len() == 1 {
        types.remove(0)
    } else {
        "Object".into()
    }
}
/// Every rule reference, separators included (Java `collectRuleRefs`).
fn references<'a>(body: &'a RuleBody, out: &mut Vec<&'a str>) {
    for atom in atoms(body) {
        atom_references(atom, out);
    }
}
fn atom_references<'a>(atom: &'a AtomicElement, out: &mut Vec<&'a str>) {
    if let ElementKind::RuleRef { name, .. } = &atom.kind {
        out.push(name);
    }
    for child in children(atom) {
        atom_references(child, out);
    }
    if let ElementKind::Separated { separator, .. } = &atom.kind {
        atom_references(separator, out);
    }
}
fn value_shape(atom: &AtomicElement) -> ValueShape<'_> {
    match &atom.kind {
        ElementKind::Optional(body) | ElementKind::Repeat(body) => match single(body) {
            Some(element) => value_shape(element),
            None => ValueShape::Body(body),
        },
        ElementKind::OneOrMore(element)
        | ElementKind::BoundedRepeat { element, .. }
        | ElementKind::Separated { element, .. } => value_shape(element),
        _ => ValueShape::Atom(atom),
    }
}
/// The first leaf of a captured element (Java `normalizeCapturedElement`).
fn first_leaf(atom: &AtomicElement) -> Option<&AtomicElement> {
    match &atom.kind {
        ElementKind::OneOrMore(element)
        | ElementKind::BoundedRepeat { element, .. }
        | ElementKind::Separated { element, .. } => first_leaf(element),
        ElementKind::Optional(body) | ElementKind::Repeat(body) => first_body_leaf(body),
        _ => match transparent(atom) {
            Some(body) => first_body_leaf(body),
            None => Some(atom),
        },
    }
}
fn first_body_leaf(body: &RuleBody) -> Option<&AtomicElement> {
    first_leaf(&body.alternatives.first()?.elements.first()?.element)
}

impl<'a> Types<'a> {
    pub fn new(grammar: &'a GrammarDecl) -> Self {
        Self {
            grammar,
            recursive: RecursiveShapes::new(grammar),
            rules: grammar.rules.iter().map(|r| (r.name.as_str(), r)).collect(),
            indices: grammar
                .rules
                .iter()
                .enumerate()
                .map(|(index, rule)| (rule.name.as_str(), index))
                .collect(),
            ast: format!("{}AST", grammar.name),
            has_enum: grammar.rules.iter().any(is_enum),
        }
    }

    /// Java `ASTGenerator.inferType`: the published type of one mapped field.
    pub fn field(&self, rule: &RuleDecl, name: &str) -> Result<String> {
        if crate::nested_captures::enabled(rule) {
            return self.nested(rule, name);
        }
        if let Some(shared) = self.shared_plain(rule, name)? {
            return Ok(shared);
        }
        let legacy = match self.shared_associative(rule)? {
            Some((left, right)) => match name {
                "left" => left,
                "op" => "List<String>".into(),
                "right" => container("List", &right),
                _ => return Err(format!("Unknown associative field: {name}")),
            },
            None => {
                let (mut inner, wrapper) = self.legacy_parts(rule, name)?;
                if matches!(name, "left" | "right") && self.widens(rule, &inner)? {
                    inner.clone_from(&self.ast);
                }
                wrapper.map_or(inner.clone(), |wrapper| container(wrapper, &inner))
            }
        };
        self.cardinal(rule, name, legacy)
    }

    /// Java `MapperTypeResolver.inferType`: the type without the shared schemas.
    fn mapper(&self, rule: &RuleDecl, name: &str) -> Result<String> {
        if crate::nested_captures::enabled(rule) {
            return self.nested(rule, name);
        }
        let (inner, wrapper) = self.legacy_parts(rule, name)?;
        let legacy = wrapper.map_or(inner.clone(), |wrapper| container(wrapper, &inner));
        self.cardinal(rule, name, legacy)
    }

    fn legacy_parts(&self, rule: &RuleDecl, name: &str) -> Result<(String, Option<&'static str>)> {
        let mut found = vec![];
        sites(&rule.body, name, false, false, &mut found);
        let inner = only(
            found
                .iter()
                .map(|site| self.element(site.element))
                .collect::<Result<_>>()?,
        );
        let wrapper = if found.iter().any(|site| site.repeated) {
            Some("List")
        } else if found.iter().any(|site| site.optional) {
            Some("Optional")
        } else {
            None
        };
        Ok((inner, wrapper))
    }

    /// Java `SemanticCardinality.fieldType`.
    fn cardinal(&self, rule: &RuleDecl, name: &str, legacy: String) -> Result<String> {
        if associative(rule) {
            return Ok(legacy);
        }
        let Some((semantic, count)) = capture_contract(self.grammar, rule, name, &self.recursive)?
        else {
            return Ok(legacy);
        };
        let mut inner = legacy.as_str();
        while let Some(unwrapped) = unwrap(inner, "List").or_else(|| unwrap(inner, "Optional")) {
            inner = unwrapped;
        }
        let mut inner = inner.to_owned();
        let found: Vec<_> = super::rules::elements(&rule.body, true)
            .into_iter()
            .filter(|e| e.capture.as_deref() == Some(name))
            .map(|e| &e.element)
            .collect();
        if !semantic && found.len() > 1 {
            inner = only(
                found
                    .into_iter()
                    .map(|site| {
                        if self.bound_text(site) {
                            Ok("String".into())
                        } else {
                            self.element(first_leaf(site).unwrap_or(site))
                        }
                    })
                    .collect::<Result<_>>()?,
            );
        }
        if semantic && inner == "String" {
            inner = "Object".into();
        }
        Ok(match count {
            Cardinality::One => inner,
            Cardinality::Optional => container("Optional", &inner),
            _ => container("List", &inner),
        })
    }

    /// Java `NestedCaptures.javaType`.
    fn nested(&self, rule: &RuleDecl, name: &str) -> Result<String> {
        super::nested::traversal(&rule.body, 0)?;
        let site = super::rules::elements(&rule.body, true)
            .into_iter()
            .find(|e| e.capture.as_deref() == Some(name))
            .ok_or_else(|| format!("E-NESTED-SHAPE: missing capture {name}"))?;
        let shape = crate::nested_captures::shape(self.grammar, &site.element, 0)
            .map_err(|detail| format!("E-NESTED-SHAPE: {detail}"))?;
        let (leaf, containers) = match shape {
            Kind::Nested { leaf, containers } => (*leaf, containers),
            leaf => (leaf, vec![]),
        };
        let mut java = match leaf {
            Kind::Integer => "Integer".into(),
            Kind::Enum(name) => format!("{}.{name}", self.ast),
            Kind::Value => format!("{}.NestedValue", self.ast),
            Kind::Node => format!(
                "{}.{}",
                self.ast,
                crate::nested_captures::nominal_leaf(self.grammar, &site.element)
                    .unwrap_or_default()
            ),
            _ => "String".into(),
        };
        for wrapper in containers.iter().rev() {
            java = format!(
                "{}<{java}>",
                if *wrapper == Cardinality::Optional {
                    "Optional"
                } else {
                    "List"
                }
            );
        }
        Ok(java)
    }

    /// Java `inferTypeFromElement`.
    fn element(&self, atom: &AtomicElement) -> Result<String> {
        let reference = matches!(atom.kind, ElementKind::RuleRef { .. });
        if reference || transparent(atom).is_some() {
            if let Some(name) = self.enum_type(atom)? {
                return Ok(format!("{}.{name}", self.ast));
            }
        }
        let body = |body: &RuleBody| match single(body) {
            Some(element) => self.element(element),
            None => Ok("Object".into()),
        };
        Ok(match &atom.kind {
            ElementKind::Terminal(_) | ElementKind::Replay { .. } => "String".into(),
            ElementKind::RuleRef { name, .. } => {
                let declared = || self.grammar.rules.iter().filter(|r| r.name == *name);
                if declared().any(is_skipped) {
                    "String".into()
                } else if let Some((class, _)) = declared().find_map(mapping) {
                    format!("{}.{class}", self.ast)
                } else if declared().any(is_enum) {
                    format!("{}.{name}", self.ast)
                } else if self.grammar.tokens.iter().any(|token| {
                    token.name == *name
                        && matches!(&token.kind, TokenKind::Simple { parser_class }
                            if matches!(parser_class.rsplit('.').next(), Some("NumberParser" | "DigitParser")))
                }) {
                    "int".into()
                } else if self.contains_mapped(atom) {
                    "Object".into()
                } else {
                    "String".into()
                }
            }
            ElementKind::Repeat(inner) => container("List", &body(inner)?),
            ElementKind::Optional(inner) => container("Optional", &body(inner)?),
            ElementKind::OneOrMore(inner)
            | ElementKind::BoundedRepeat { element: inner, .. }
            | ElementKind::Separated { element: inner, .. } => {
                container("List", &self.element(inner)?)
            }
            _ => "Object".into(),
        })
    }

    fn contains_mapped(&self, atom: &AtomicElement) -> bool {
        contains_mapped_ref(atom, self.grammar, &self.indices, &mut HashSet::new())
    }

    /// A single enum family behind transparent wrappers (Java `EnumSchema.enumType`).
    fn enum_type(&self, atom: &AtomicElement) -> Result<Option<String>> {
        if !self.has_enum {
            return Ok(None);
        }
        let mut names = HashSet::new();
        let mut seen = HashSet::new();
        let mut pending = vec![atom];
        while let Some(atom) = pending.pop() {
            let ElementKind::RuleRef { name, .. } = &atom.kind else {
                pending.extend(children(atom));
                continue;
            };
            let Some(rule) = self.rules.get(name.as_str()) else {
                continue;
            };
            if is_skipped(rule) || !seen.insert(name) {
                continue;
            }
            if is_enum(rule) {
                names.insert(&rule.name);
            } else if mapping(rule).is_none() {
                pending.extend(atoms(&rule.body));
            }
        }
        if names.len() != 1 {
            return Ok(None);
        }
        let name = names.into_iter().next().unwrap();
        Ok((self.value_type(atom, &mut HashSet::new())? == *name).then(|| name.clone()))
    }

    /// Java `EnumSchema.valueType`: `#text`, `#node`, `#join` or an enum name.
    fn value_type(&self, atom: &AtomicElement, seen: &mut HashSet<String>) -> Result<String> {
        match &atom.kind {
            ElementKind::RuleRef { name, .. } => {
                if seen.len() >= 128 {
                    return Err("E-ENUM: enum value analysis exceeds 128 rules".into());
                }
                let Some(rule) = self.rules.get(name.as_str()) else {
                    return Ok("#text".into());
                };
                if is_skipped(rule) {
                    return Ok("#text".into());
                }
                if !seen.insert(name.clone()) {
                    return Ok(match self.recursive.family(name)? {
                        ValueFamily::Text => "#text",
                        ValueFamily::Node => "#node",
                        ValueFamily::Join => "#join",
                        ValueFamily::Enum(name) => name,
                    }
                    .into());
                }
                if is_enum(rule) {
                    Ok(rule.name.clone())
                } else if mapping(rule).is_some() {
                    Ok("#node".into())
                } else {
                    self.body_value(&rule.body, seen)
                }
            }
            ElementKind::Optional(body) | ElementKind::Repeat(body) => self.body_value(body, seen),
            ElementKind::OneOrMore(element)
            | ElementKind::BoundedRepeat { element, .. }
            | ElementKind::Separated { element, .. } => self.value_type(element, seen),
            _ => match transparent(atom) {
                Some(body) => self.body_value(body, seen),
                None => Ok("#text".into()),
            },
        }
    }
    fn body_value(&self, body: &RuleBody, seen: &HashSet<String>) -> Result<String> {
        let joined = |values: HashSet<String>| match values.len() {
            0 => "#text".to_owned(),
            1 => values.into_iter().next().unwrap(),
            _ => "#join".to_owned(),
        };
        let mut choices = HashSet::new();
        for sequence in &body.alternatives {
            let mut nodes = HashSet::new();
            for item in &sequence.elements {
                let value = self.value_type(&item.element, &mut seen.clone())?;
                if value != "#text" {
                    nodes.insert(value);
                }
            }
            choices.insert(joined(nodes));
        }
        Ok(joined(choices))
    }

    /// Java `usesBoundTextCapture`.
    fn bound_text(&self, atom: &AtomicElement) -> bool {
        let body = match value_shape(atom) {
            ValueShape::Atom(value) => match &value.kind {
                ElementKind::RuleRef { name, .. } => {
                    return self.reaches_skipped(name, &mut HashSet::new())
                        && !self.contains_mapped(value);
                }
                _ => match transparent(value) {
                    Some(body) => body,
                    None => return false,
                },
            },
            ValueShape::Body(body) => body,
        };
        let mut visited = HashSet::new();
        let mut names = vec![];
        references(body, &mut names);
        !names
            .into_iter()
            .any(|name| self.reaches_value(name, &mut visited))
    }
    fn reaches_skipped(&self, name: &str, visited: &mut HashSet<String>) -> bool {
        if !visited.insert(name.into()) {
            return false;
        }
        let Some(rule) = self.rules.get(name) else {
            return false;
        };
        if is_skipped(rule) {
            return true;
        }
        if mapping(rule).is_some() {
            return false;
        }
        let mut names = vec![];
        references(&rule.body, &mut names);
        names
            .into_iter()
            .any(|name| self.reaches_skipped(name, visited))
    }
    fn is_token(&self, name: &str) -> bool {
        self.grammar.tokens.iter().any(|token| token.name == name)
    }
    fn reaches_value(&self, name: &str, visited: &mut HashSet<String>) -> bool {
        if self.is_token(name) || !visited.insert(name.into()) {
            return false;
        }
        let Some(rule) = self.rules.get(name).filter(|rule| !is_skipped(rule)) else {
            return false;
        };
        if mapping(rule).is_some() || is_enum(rule) {
            return true;
        }
        let mut names = vec![];
        references(&rule.body, &mut names);
        names
            .into_iter()
            .any(|name| self.reaches_value(name, visited))
    }

    fn family(&self, class: &str) -> Vec<&'a RuleDecl> {
        self.grammar
            .rules
            .iter()
            .filter(|rule| mapping(rule).is_some_and(|(other, _)| other == class))
            .collect()
    }

    /// Java `SharedPlainSchema.fieldType`.
    fn shared_plain(&self, rule: &RuleDecl, name: &str) -> Result<Option<String>> {
        let Some((class, params)) = mapping(rule) else {
            return Ok(None);
        };
        let family = self.family(class);
        if family.len() < 2 || family.iter().any(|rule| associative(rule)) {
            return Ok(None);
        }
        let invalid = |detail: String| {
            Err(format!(
                "Incompatible shared mapping schema {class}: {detail}"
            ))
        };
        let mut contract: Option<(&str, String)> = None;
        for candidate in family {
            if mapping(candidate).unwrap().1 != params {
                return invalid(format!(
                    "parameter names/order differ on {}",
                    candidate.name
                ));
            }
            let java = self.mapper(candidate, name)?;
            let (wrapper, inner) = match (unwrap(&java, "List"), unwrap(&java, "Optional")) {
                (Some(inner), _) => ("List", inner),
                (_, Some(inner)) => ("Optional", inner),
                _ => ("", java.as_str()),
            };
            match &mut contract {
                None => contract = Some((wrapper, inner.to_owned())),
                Some((previous, element)) => {
                    if *previous != wrapper {
                        return invalid(format!("capture cardinality differs for {name}"));
                    }
                    if element != inner {
                        *element = "Object".into();
                    }
                }
            }
        }
        Ok(contract.map(|(wrapper, element)| {
            if wrapper.is_empty() {
                element
            } else {
                container(wrapper, &element)
            }
        }))
    }

    /// Operand elements of a fold: `left`, then `right` of the first repeated pair.
    fn operands<'r>(&self, rule: &'r RuleDecl) -> Option<[&'r AtomicElement; 2]> {
        let left = captured(&rule.body, "left");
        for item in &rule.body.alternatives.first()?.elements {
            let ElementKind::Repeat(body) = &item.element.kind else {
                continue;
            };
            if let (Some(_), Some(right)) = (captured(body, "op"), captured(body, "right")) {
                return Some([left?, right]);
            }
        }
        None
    }
    fn reachable(&self, atom: &AtomicElement) -> Vec<&'a str> {
        let mut out = vec![];
        if let ElementKind::RuleRef { name, .. } = &atom.kind {
            self.reach(name, &mut out, &mut HashSet::new());
        }
        out
    }
    fn reach(&self, name: &str, out: &mut Vec<&'a str>, visited: &mut HashSet<String>) {
        if !visited.insert(name.into()) || self.is_token(name) {
            return;
        }
        let Some(rule) = self.rules.get(name).filter(|rule| !is_skipped(rule)) else {
            return;
        };
        if let Some((class, _)) = mapping(rule) {
            if !out.contains(&class) {
                out.push(class);
            }
            return;
        }
        let mut names = vec![];
        references(&rule.body, &mut names);
        for name in names {
            self.reach(name, out, visited);
        }
    }
    /// The rule an operand names, unless it is already mapped itself.
    fn unmapped_operand(&self, atom: &AtomicElement) -> bool {
        let ElementKind::RuleRef { name, .. } = &atom.kind else {
            return false;
        };
        self.rules
            .get(name.as_str())
            .is_some_and(|rule| mapping(rule).is_none())
    }

    /// Java `SharedAssocSchema.resolve`: the operand types of one constructor contract.
    fn shared_associative(&self, rule: &RuleDecl) -> Result<Option<(String, String)>> {
        let Some((class, _)) = mapping(rule) else {
            return Ok(None);
        };
        let invalid = |detail: String| {
            Err(format!(
                "Incompatible shared associative mapping {class}: {detail}"
            ))
        };
        let family = self.family(class);
        if !folds(rule) {
            if family.iter().any(|other| folds(other)) {
                return invalid(
                    "associative and non-associative rules cannot share one schema".into(),
                );
            }
            return Ok(None);
        }
        if family.len() < 2 {
            let right = has(rule, |a| matches!(a, AnnotationKind::RightAssoc));
            let recursive = self.operands(rule).is_some_and(|operands| {
                operands.iter().any(|operand| {
                    let reachable = self.reachable(operand);
                    self.unmapped_operand(operand)
                        && reachable.contains(&class)
                        && reachable.len() > 1
                })
            });
            if !right || !recursive {
                return Ok(None);
            }
        }
        let mut mapped: Vec<&str> = vec![];
        let (mut lefts, mut rights) = (vec![], vec![]);
        let mut direct = true;
        for candidate in family {
            if !folds(candidate) || mapping(candidate).unwrap().1 != ["left", "op", "right"] {
                return invalid(
                    "all rules must be associative with params=[left, op, right]".into(),
                );
            }
            let name = &candidate.name;
            let Some(operands) = self.operands(candidate) else {
                return invalid(format!("missing operator shape on {name}"));
            };
            let left = self.mapper(candidate, "left")?;
            let repeated = self.mapper(candidate, "right")?;
            let Some(right) = unwrap(&repeated, "List") else {
                return invalid(format!("right must be repeated on {name}"));
            };
            let wrapped = |java: &str| java.starts_with("List<") || java.starts_with("Optional<");
            if self.mapper(candidate, "op")? != "List<String>" || wrapped(&left) || wrapped(right) {
                return invalid(format!(
                    "scalar operands and repeated text operators are required on {name}"
                ));
            }
            if !rights.contains(&right.to_owned()) {
                rights.push(right.to_owned());
            }
            if !lefts.contains(&left) {
                lefts.push(left);
            }
            for operand in operands {
                let mut reachable = self.reachable(operand);
                if let Some(body) = transparent(operand) {
                    let mut names = vec![];
                    references(body, &mut names);
                    for name in names {
                        let mut inner = vec![];
                        self.reach(name, &mut inner, &mut HashSet::new());
                        reachable.extend(inner);
                    }
                }
                mapped.extend(reachable);
                direct &= matches!(&operand.kind, ElementKind::RuleRef { name, .. }
                    if self.rules.get(name.as_str()).is_some_and(|rule| mapping(rule).is_some()));
            }
        }
        let mapped = super::rules::unique(mapped);
        if mapped.contains(&class) {
            let java = if mapped.len() > 1 {
                self.ast.clone()
            } else {
                format!("{}.{class}", self.ast)
            };
            return Ok(Some((java.clone(), java)));
        }
        if !mapped.is_empty() && (!direct || lefts.len() != 1 || rights.len() != 1) {
            return Ok(Some((self.ast.clone(), self.ast.clone())));
        }
        if lefts.len() != 1 || rights.len() != 1 {
            return invalid(format!(
                "incompatible scalar operand types: left=[{}], right=[{}]",
                lefts.join(", "),
                rights.join(", ")
            ));
        }
        Ok(Some((lefts.remove(0), rights.remove(0))))
    }

    /// Java `isWidenedAssocOperand`.
    fn widens(&self, rule: &RuleDecl, inner: &str) -> Result<bool> {
        let Some((class, _)) = mapping(rule).filter(|_| folds(rule)) else {
            return Ok(false);
        };
        let nominal = format!("{}.{class}", self.ast);
        if inner != nominal
            || self.mapper(rule, "left")? != nominal
            || self.mapper(rule, "op")? != "List<String>"
            || unwrap(&self.mapper(rule, "right")?, "List") != Some(nominal.as_str())
        {
            return Ok(false);
        }
        Ok(self
            .family(class)
            .into_iter()
            .filter(|rule| folds(rule))
            .filter_map(|rule| self.operands(rule))
            .flatten()
            .any(|operand| {
                self.unmapped_operand(operand)
                    && self.reachable(operand).iter().any(|other| *other != class)
            }))
    }
}
