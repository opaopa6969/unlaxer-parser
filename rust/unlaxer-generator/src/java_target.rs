//! `check --target java` (#1068): whether the Java generators accept a grammar, decided from the
//! source AST alone. No Java process runs and no class is loaded. The order is the Java CLI's:
//! every grammar's validator errors, then the rejections of the four in-memory emitters.
use crate::common_fields::{mapping, source_contract};
use crate::preferred_plan::{contains_mapped_ref, RecursiveShapes};
use std::collections::{HashMap, HashSet};
use unlaxer_codegen::Cardinality;
use unlaxer_ubnf::*;

/// Final parser classes shipped with Unlaxer; a test pins this list to the Java artifacts.
const FINAL_PARSERS: &str = include_str!("validation/java-final-classes.json");

/// Validator errors as (code, rule). A rule of `None` means the whole grammar. An `Err` is an
/// analysis the Java validator itself aborts on.
pub(crate) fn validator(grammar: &GrammarDecl) -> Result<Vec<(String, Option<String>)>, String> {
    let mut errors: Vec<_> = crate::validation::collect(grammar)
        .into_iter()
        .filter(|issue| !issue.code.starts_with("W-"))
        .map(|issue| (issue.code, issue.rule))
        .collect();
    for rule in crate::nested_captures::problem_rules(grammar) {
        errors.push(("E-NESTED-SHAPE".into(), Some(rule)));
    }
    if let Err(message) = crate::common_fields::families_for(grammar, true) {
        match rule_of(&message, "E-COMMONFIELD-MISMATCH: ") {
            Some(rule) => errors.push(("E-COMMONFIELD-MISMATCH".into(), Some(rule))),
            None => return Err(message),
        }
    }
    if enums(grammar)?.is_err() {
        errors.push(("E-ENUM".into(), None));
    }
    if let Err(message) = crate::lowering::validate_name_predicates(grammar) {
        let code = message.split(':').next().unwrap();
        errors.push((
            if code.starts_with("E-NAME-PREDICATE-") {
                code.to_owned()
            } else {
                "E-NAME-PREDICATE-CAPTURE".into()
            },
            None,
        ));
    } else if grammar
        .rules
        .iter()
        .any(|rule| annotated(rule, |a| matches!(a, AnnotationKind::NamePredicate { .. })))
        && crate::validation::require_no_left_recursion(grammar).is_err()
    {
        errors.push(("E-NAME-PREDICATE-LEFT-RECURSION".into(), None));
    }
    final_classes(grammar, &mut errors);
    Ok(errors)
}

/// Java's `EnumSchema.validate`. The outer error is an analysis that aborts instead of reporting.
fn enums(grammar: &GrammarDecl) -> Result<Result<(), String>, String> {
    let is_enum = |rule: &RuleDecl| annotated(rule, |a| matches!(a, AnnotationKind::Enum));
    if !grammar.rules.iter().any(is_enum) {
        return Ok(Ok(()));
    }
    if let Err(message) = crate::lowering::validate_enum_rules(grammar) {
        return Ok(Err(message));
    }
    let mut types = HashSet::from([format!("{}AST", grammar.name)]);
    let mut parameters = HashMap::new();
    let mut methods = HashMap::new();
    for rule in grammar.rules.iter().filter(|rule| !is_enum(rule)) {
        let Some((class, params)) = mapping(rule) else {
            continue;
        };
        types.insert(class.to_owned());
        if let Some((family, _)) = class.split_once('.') {
            types.insert(family.to_owned());
        }
        if *parameters.entry(class).or_insert(params) != params {
            return Ok(Err("incompatible shared mapping field schema".into()));
        }
        methods.insert(portable_method(class), class.to_owned());
    }
    for rule in grammar.rules.iter().filter(|rule| is_enum(rule)) {
        if !types.insert(rule.name.clone()) {
            return Ok(Err("enum type name collision".into()));
        }
    }
    if types.contains("EnumValue") {
        return Ok(Err(
            "mapping collides with EnumValue occurrence wrapper".into()
        ));
    }
    // Enum nodes projected before the first explicit mapped AST boundary.
    let root = grammar
        .rules
        .iter()
        .find(|rule| annotated(rule, |a| matches!(a, AnnotationKind::Root)));
    let mut pending: Vec<&RuleDecl> = root.into_iter().collect();
    let mut visited = HashSet::new();
    let mut roots = Vec::new();
    while let Some(rule) = pending.pop() {
        if !visited.insert(&rule.name) || annotated(rule, |a| matches!(a, AnnotationKind::Skip)) {
            continue;
        }
        if is_enum(rule) {
            roots.push(format!("{}Node", rule.name));
        } else if mapping(rule).is_none() {
            let mut names = Vec::new();
            references(&rule.body, &mut names);
            pending.extend(
                names
                    .iter()
                    .filter_map(|name| grammar.rules.iter().rev().find(|r| r.name == **name)),
            );
        }
    }
    if let (Some(root), false) = (root, roots.is_empty()) {
        let reference = AtomicElement {
            kind: ElementKind::RuleRef {
                name: root.name.clone(),
                namespace: None,
            },
            span: root.span,
        };
        if !crate::preferred_plan::one_node(grammar, &reference, &RecursiveShapes::new(grammar))? {
            return Ok(Err("root must project exactly one enum value".into()));
        }
    }
    for wrapper in roots {
        let previous = methods
            .entry(portable_method(&wrapper))
            .or_insert_with(|| wrapper.clone());
        if *previous != wrapper || !types.insert(wrapper) {
            return Ok(Err("enum root wrapper collision".into()));
        }
    }
    Ok(Ok(()))
}

fn portable_method(name: &str) -> String {
    let mut result = String::new();
    let mut previous = '_';
    for c in name.chars() {
        if c.is_ascii_uppercase() && (previous.is_ascii_lowercase() || previous.is_ascii_digit()) {
            result.push('_');
        }
        result.push(c.to_ascii_lowercase());
        previous = c;
    }
    result
}

fn rule_of(message: &str, prefix: &str) -> Option<String> {
    Some(message.strip_prefix(prefix)?.split(": ").next()?.to_owned())
}

/// A generated alias cannot extend a final class. External classes are not inspected by either host.
fn final_classes(grammar: &GrammarDecl, errors: &mut Vec<(String, Option<String>)>) {
    let classes: Vec<String> =
        serde_json::from_str(FINAL_PARSERS).expect("bundled final class index");
    let (registry, _) = crate::adapters::AdapterRegistry::from_grammar(grammar);
    for token in &grammar.tokens {
        let class = match &token.kind {
            TokenKind::Simple { parser_class } => parser_class.clone(),
            TokenKind::Adapter { id, version } => match registry.resolve(id, version) {
                Ok(crate::adapters::AdapterBinding::Custom(custom)) => custom.java_class.clone(),
                _ => continue,
            },
            _ => continue,
        };
        if class.contains('.') && classes.contains(&class) {
            errors.push(("E-JAVA-TOKEN-FINAL".into(), None));
        }
    }
}

/// Rejections that only surface while the Java sources are emitted.
pub(crate) fn emission(grammar: &GrammarDecl) -> Result<(), String> {
    let source = Source::new(grammar);
    for rule in &grammar.rules {
        for annotation in &rule.annotations {
            if let AnnotationKind::Recovery { sync_tokens, .. } = &annotation.kind {
                let mut seen = HashSet::new();
                for token in sync_tokens {
                    if token.is_empty() || !seen.insert(token) {
                        return Err(format!("duplicate or empty recovery sync token: {token}"));
                    }
                }
            }
        }
    }
    let mut classes = HashMap::<&str, Vec<&RuleDecl>>::new();
    for rule in &grammar.rules {
        if let Some((class, _)) = mapping(rule) {
            classes.entry(class).or_default().push(rule);
        }
    }
    for rule in &grammar.rules {
        let Some((class, params)) = mapping(rule) else {
            continue;
        };
        if params.is_empty() || crate::nested_captures::enabled(rule) {
            continue;
        }
        source.shared_associative(rule, class, &classes[class])?;
        // One record is emitted per class, from its first contributor.
        if std::ptr::eq(rule, classes[class][0]) {
            for field in params {
                source.field(rule, field, &classes[class])?;
            }
        }
    }
    crate::evaluation::validate(grammar)?;
    source.evaluations(&classes)
}

/// Java's container around a field type, and the spelling inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct JavaType(Cardinality, String);

struct Source<'a> {
    grammar: &'a GrammarDecl,
    recursive: RecursiveShapes<'a>,
    indices: HashMap<&'a str, usize>,
    has_enum: bool,
}

fn annotated(rule: &RuleDecl, test: impl Fn(&AnnotationKind) -> bool) -> bool {
    rule.annotations.iter().any(|a| test(&a.kind))
}
fn associative(rule: &RuleDecl) -> bool {
    annotated(rule, |a| {
        matches!(a, AnnotationKind::LeftAssoc | AnnotationKind::RightAssoc)
    })
}
/// Java's `isLeftAssocRule` / `isRightAssocRule`: the annotation counts only with all three params.
fn folds(rule: &RuleDecl) -> bool {
    associative(rule)
        && mapping(rule).is_some_and(|(_, params)| {
            ["left", "op", "right"]
                .iter()
                .all(|name| params.iter().any(|p| p == name))
        })
}

/// A capture site with its enclosing optional / repeat contexts.
struct Site<'a>(&'a AtomicElement, bool, bool);

fn sites<'a>(
    body: &'a RuleBody,
    name: &str,
    optional: bool,
    repeat: bool,
    out: &mut Vec<Site<'a>>,
) {
    for sequence in &body.alternatives {
        for item in &sequence.elements {
            if item.capture.as_deref() == Some(name) {
                out.push(Site(&item.element, optional, repeat));
            }
            atom_sites(&item.element, name, optional, repeat, out);
        }
    }
}
fn atom_sites<'a>(
    atom: &'a AtomicElement,
    name: &str,
    optional: bool,
    repeat: bool,
    out: &mut Vec<Site<'a>>,
) {
    match &atom.kind {
        ElementKind::Optional(body) => sites(body, name, true, repeat, out),
        ElementKind::Repeat(body) => sites(body, name, optional, true, out),
        ElementKind::OneOrMore(atom)
        | ElementKind::BoundedRepeat { element: atom, .. }
        | ElementKind::Separated { element: atom, .. } => {
            atom_sites(atom, name, optional, true, out)
        }
        ElementKind::Group(body)
        | ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. } => sites(body, name, optional, repeat, out),
        _ => {}
    }
}

impl<'a> Source<'a> {
    fn new(grammar: &'a GrammarDecl) -> Self {
        Self {
            grammar,
            recursive: RecursiveShapes::new(grammar),
            indices: grammar
                .rules
                .iter()
                .enumerate()
                .map(|(index, rule)| (rule.name.as_str(), index))
                .collect(),
            has_enum: grammar
                .rules
                .iter()
                .any(|rule| annotated(rule, |a| matches!(a, AnnotationKind::Enum))),
        }
    }

    /// The published field type. Contributors of one class share one constructor contract.
    fn field(
        &self,
        rule: &RuleDecl,
        field: &str,
        family: &[&RuleDecl],
    ) -> Result<JavaType, String> {
        if associative(rule) {
            return self.legacy(rule, field);
        }
        let class = mapping(rule).unwrap().0;
        let contributors = if family.iter().any(|r| associative(r)) {
            vec![rule]
        } else {
            family.to_vec()
        };
        let (nominal, cardinality) = source_contract(
            self.grammar,
            class,
            &contributors,
            field,
            &self.recursive,
            self.has_enum,
            true,
        )?;
        Ok(JavaType(cardinality, nominal))
    }

    /// Java's `inferLegacyType`, the contract of associative rules.
    fn legacy(&self, rule: &RuleDecl, field: &str) -> Result<JavaType, String> {
        let mut found = Vec::new();
        sites(&rule.body, field, false, false, &mut found);
        let types: HashSet<String> = found
            .iter()
            .map(|site| self.element(site.0))
            .collect::<Result<_, _>>()?;
        let nominal = match types.len() {
            1 => types.into_iter().next().unwrap(),
            _ => "Object".into(),
        };
        let cardinality = if found.iter().any(|site| site.2) {
            Cardinality::Many
        } else if found.iter().any(|site| site.1) {
            Cardinality::Optional
        } else {
            Cardinality::One
        };
        Ok(JavaType(cardinality, nominal))
    }

    /// Java's `inferTypeFromElement`, keeping its container spelling.
    fn element(&self, atom: &AtomicElement) -> Result<String, String> {
        let body = |body: &RuleBody| -> Result<String, String> {
            match body.alternatives.as_slice() {
                [sequence] => match sequence.elements.as_slice() {
                    [item] => self.element(&item.element),
                    _ => Ok("Object".into()),
                },
                _ => Ok("Object".into()),
            }
        };
        Ok(match &atom.kind {
            ElementKind::Repeat(inner) => format!("List<{}>", body(inner)?),
            ElementKind::Optional(inner) => format!("Optional<{}>", body(inner)?),
            ElementKind::OneOrMore(inner)
            | ElementKind::BoundedRepeat { element: inner, .. }
            | ElementKind::Separated { element: inner, .. } => {
                format!("List<{}>", self.element(inner)?)
            }
            ElementKind::RuleRef { name, .. } => {
                let nominal =
                    crate::common_fields::source_nominal(self.grammar, atom, self.has_enum)?;
                let transparent = nominal == "String"
                    && self.grammar.rules.iter().any(|rule| {
                        rule.name == *name
                            && !annotated(rule, |a| matches!(a, AnnotationKind::Skip))
                    })
                    && contains_mapped_ref(atom, self.grammar, &self.indices, &mut HashSet::new());
                if transparent {
                    "Object".into()
                } else {
                    nominal
                }
            }
            _ => crate::common_fields::source_nominal(self.grammar, atom, self.has_enum)?,
        })
    }

    /// Java's `SharedAssocSchema.resolve`.
    fn shared_associative(
        &self,
        rule: &RuleDecl,
        class: &str,
        family: &[&RuleDecl],
    ) -> Result<(), String> {
        let invalid =
            |detail: &str| format!("Incompatible shared associative mapping {class}: {detail}");
        if !folds(rule) {
            return if family.iter().any(|other| folds(other)) {
                Err(invalid(
                    "associative and non-associative rules cannot share one schema",
                ))
            } else {
                Ok(())
            };
        }
        if family.len() < 2 && !self.recursive_operands(rule, class) {
            return Ok(());
        }
        let mut mapped = HashSet::new();
        let (mut lefts, mut rights) = (HashSet::new(), HashSet::new());
        let mut direct = true;
        for other in family {
            if !folds(other) || mapping(other).unwrap().1 != ["left", "op", "right"] {
                return Err(invalid(
                    "all rules must be associative with params=[left, op, right]",
                ));
            }
            let Some(operands) = operands(other) else {
                return Err(invalid("missing operator shape"));
            };
            let scalar =
                |value: &str| !value.starts_with("List<") && !value.starts_with("Optional<");
            let (left, op, right) = (
                self.legacy(other, "left")?,
                self.legacy(other, "op")?,
                self.legacy(other, "right")?,
            );
            if right.0 != Cardinality::Many {
                return Err(invalid("right must be repeated"));
            }
            if op != JavaType(Cardinality::Many, "String".into())
                || left.0 != Cardinality::One
                || !scalar(&left.1)
                || !scalar(&right.1)
            {
                return Err(invalid(
                    "scalar operands and repeated text operators are required",
                ));
            }
            lefts.insert(left.1);
            rights.insert(right.1);
            for operand in operands {
                self.mapped_operands(operand, &mut mapped);
                direct &= matches!(&operand.kind, ElementKind::RuleRef { name, .. }
                    if self.indices.get(name.as_str())
                        .is_some_and(|id| mapping(&self.grammar.rules[*id]).is_some()));
            }
        }
        let compatible = lefts.len() == 1 && rights.len() == 1;
        if mapped.contains(class) || !mapped.is_empty() && (!direct || !compatible) || compatible {
            Ok(())
        } else {
            Err(invalid("incompatible scalar operand types"))
        }
    }

    fn recursive_operands(&self, rule: &RuleDecl, class: &str) -> bool {
        annotated(rule, |a| matches!(a, AnnotationKind::RightAssoc))
            && operands(rule).is_some_and(|operands| {
                operands.iter().any(|operand| {
                    let ElementKind::RuleRef { name, .. } = &operand.kind else {
                        return false;
                    };
                    let Some(target) = self.indices.get(name.as_str()) else {
                        return false;
                    };
                    if mapping(&self.grammar.rules[*target]).is_some() {
                        return false;
                    }
                    let mut reachable = HashSet::new();
                    self.reach(name, &mut reachable, &mut HashSet::new());
                    reachable.contains(class) && reachable.len() > 1
                })
            })
    }

    /// Only a direct reference, or the references of a transparent group, are operands.
    fn mapped_operands(&self, operand: &AtomicElement, out: &mut HashSet<String>) {
        match &operand.kind {
            ElementKind::RuleRef { name, .. } => self.reach(name, out, &mut HashSet::new()),
            ElementKind::Group(body)
            | ElementKind::OwnedCapture { body, .. }
            | ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Catch { choice: body, .. } => {
                let mut names = Vec::new();
                references(body, &mut names);
                for name in names {
                    self.reach(name, out, &mut HashSet::new());
                }
            }
            _ => {}
        }
    }

    fn reach(&self, name: &str, out: &mut HashSet<String>, visited: &mut HashSet<String>) {
        if !visited.insert(name.to_owned())
            || self.grammar.tokens.iter().any(|token| token.name == name)
        {
            return;
        }
        let Some(rule) = self.indices.get(name).map(|id| &self.grammar.rules[*id]) else {
            return;
        };
        if annotated(rule, |a| matches!(a, AnnotationKind::Skip)) {
            return;
        }
        if let Some((class, _)) = mapping(rule) {
            out.insert(class.to_owned());
            return;
        }
        let mut names = Vec::new();
        references(&rule.body, &mut names);
        for name in names {
            self.reach(name, out, visited);
        }
    }

    /// The field contracts of Java's `EvalSchema`; names and duplicates were checked before.
    fn evaluations(&self, classes: &HashMap<&str, Vec<&RuleDecl>>) -> Result<(), String> {
        for rule in &self.grammar.rules {
            let Some((class, _)) = mapping(rule) else {
                continue;
            };
            for annotation in &rule.annotations {
                let AnnotationKind::Eval { kind, strategy, .. } = &annotation.kind else {
                    continue;
                };
                if strategy == "manual" || crate::nested_captures::enabled(rule) {
                    continue;
                }
                let family = &classes[class];
                let invalid =
                    |field: &str| format!("E-EVAL: invalid field {field} on {}", rule.name);
                match kind.as_str().unwrap_or("") {
                    "variable_ref" => {
                        if self.field(rule, "name", family)?
                            != JavaType(Cardinality::One, "String".into())
                        {
                            return Err(invalid("name"));
                        }
                    }
                    "binary_arithmetic" => {
                        let left = self.field(rule, "left", family)?;
                        if left.0 != Cardinality::One
                            || left.1.starts_with("List<")
                            || left.1.starts_with("Optional<")
                        {
                            return Err(invalid("left"));
                        }
                        if self.field(rule, "op", family)?
                            != JavaType(Cardinality::Many, "String".into())
                        {
                            return Err(invalid("op"));
                        }
                        if self.field(rule, "right", family)?.0 != Cardinality::Many {
                            return Err(invalid("right"));
                        }
                    }
                    "conditional" => {
                        for field in ["condition", "thenExpr", "elseExpr"] {
                            if !self.scalar_nodes(field, family)? {
                                return Err(invalid(field));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn scalar_nodes(&self, field: &str, family: &[&RuleDecl]) -> Result<bool, String> {
        for rule in family {
            let contract = crate::preferred_plan::capture_contract(
                self.grammar,
                rule,
                field,
                &self.recursive,
            )?;
            let mut found = Vec::new();
            sites(&rule.body, field, false, false, &mut found);
            if contract.is_none_or(|(_, count)| count != Cardinality::One) || found.is_empty() {
                return Ok(false);
            }
            for site in found {
                let value = crate::common_fields::source_value_type(
                    self.grammar,
                    site.0,
                    &mut HashSet::new(),
                )?;
                if value != "#node" {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

fn references<'a>(body: &'a RuleBody, out: &mut Vec<&'a str>) {
    for sequence in &body.alternatives {
        for item in &sequence.elements {
            atom_references(&item.element, out);
        }
    }
}
fn atom_references<'a>(atom: &'a AtomicElement, out: &mut Vec<&'a str>) {
    match &atom.kind {
        ElementKind::RuleRef { name, .. } => out.push(name),
        ElementKind::Group(body)
        | ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. }
        | ElementKind::Optional(body)
        | ElementKind::Repeat(body) => references(body, out),
        ElementKind::OneOrMore(atom) | ElementKind::BoundedRepeat { element: atom, .. } => {
            atom_references(atom, out)
        }
        ElementKind::Separated { element, separator } => {
            atom_references(element, out);
            atom_references(separator, out);
        }
        _ => {}
    }
}

/// Java's `findAssocShape`: the left capture anywhere, and the first top-level repeat of the first
/// sequence that owns both the operator and the right operand.
fn operands(rule: &RuleDecl) -> Option<[&AtomicElement; 2]> {
    for item in &rule.body.alternatives.first()?.elements {
        if let ElementKind::Repeat(body) = &item.element.kind {
            let mut right = Vec::new();
            sites(body, "right", false, false, &mut right);
            let mut op = Vec::new();
            sites(body, "op", false, false, &mut op);
            if !op.is_empty() && !right.is_empty() {
                let mut left = Vec::new();
                sites(&rule.body, "left", false, false, &mut left);
                return Some([left.first()?.0, right[0].0]);
            }
        }
    }
    None
}
