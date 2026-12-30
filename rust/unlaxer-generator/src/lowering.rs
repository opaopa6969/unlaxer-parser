//! Supported structural semantics, independent of JVM parser class loading.
use crate::adapters::{
    feature_diagnostics, token_contract_diagnostics, AdapterBinding, AdapterRegistry,
    BuiltinAdapter,
};
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use unlaxer_codegen::ir::*;
use unlaxer_ubnf::ast::{self, AnnotationKind, ElementKind, SettingValue, TokenKind};

type Result<T> = std::result::Result<T, String>;
const MAX_PREDICTOR_ATOMS: usize = 64;

fn named_whitespace_style(
    style: &str,
    definitions: &HashMap<String, unlaxer_codegen::lexical::LexicalExpression>,
) -> Result<bool> {
    if let Ok(value) = whitespace_style(style) {
        return Ok(value);
    }
    let expression = definitions
        .get(style.trim())
        .ok_or_else(|| format!("E-WHITESPACE: undefined declarative whitespace {style}"))?;
    if expression.nullable() {
        return Err(format!("E-WHITESPACE: nullable whitespace {style}"));
    }
    Ok(false)
}
/// The whitespace style of `rule`: its own annotation, then `@interleave`, then the grammar's.
fn rule_style<'a>(rule: &'a ast::RuleDecl, global: &'a str) -> &'a str {
    rule.annotations
        .iter()
        .find_map(|a| match &a.kind {
            AnnotationKind::Whitespace { style } => Some(style.as_deref().unwrap_or("javaStyle")),
            _ => None,
        })
        .unwrap_or_else(|| {
            if rule
                .annotations
                .iter()
                .any(|a| matches!(a.kind, AnnotationKind::Interleave { .. }))
            {
                "javaStyle"
            } else {
                global
            }
        })
}
fn whitespace_style(style: &str) -> Result<bool> {
    match style.trim() {
        value if value.eq_ignore_ascii_case("javaStyle") => Ok(true),
        value if value.eq_ignore_ascii_case("none") => Ok(false),
        _ => Err(format!("unsupported whitespace {style}")),
    }
}

/// Validate source-level name predicates before declaration/lowering errors (#858).
/// Share Java's SemanticCardinality-equivalent capture analysis with common fields;
/// it does not require a successfully lowered body (undefined refs are text here).
pub(crate) fn validate_name_predicates(
    grammar: &ast::GrammarDecl,
) -> Result<Vec<(String, String)>> {
    if !grammar.rules.iter().any(|rule| {
        rule.annotations
            .iter()
            .any(|annotation| matches!(annotation.kind, AnnotationKind::NamePredicate { .. }))
    }) {
        return Ok(Vec::new());
    }
    let recursive = crate::preferred_plan::RecursiveShapes::new(grammar);
    for rule in &grammar.rules {
        let predicates = rule
            .annotations
            .iter()
            .filter_map(|a| {
                if let AnnotationKind::NamePredicate {
                    snapshot,
                    version,
                    name,
                    kind,
                } = &a.kind
                {
                    Some((snapshot, version, name, kind))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        if predicates.len() > 1 {
            return Err(format!("E-NAME-PREDICATE-DUPLICATE: {}", rule.name));
        }
        let Some((snapshot, version, name, kind)) = predicates.first().copied() else {
            continue;
        };
        let bytes = snapshot.as_bytes();
        if bytes.is_empty()
            || bytes.len() > 128
            || !bytes[0].is_ascii_alphabetic()
            || bytes
                .iter()
                .any(|c| !(c.is_ascii_alphanumeric() || b"_./-".contains(c)))
            || version.is_empty()
            || version.len() > 128
            || version.bytes().any(|c| !(33..=126).contains(&c))
        {
            return Err(format!("E-NAME-PREDICATE-IDENTITY: {}", rule.name));
        }
        if !["type", "value", "resolved"].contains(&kind.as_str()) {
            return Err(format!("E-NAME-PREDICATE-KIND: {}", rule.name));
        }
        if rule.annotations.iter().any(|a| {
            matches!(
                a.kind,
                AnnotationKind::LeftAssoc
                    | AnnotationKind::RightAssoc
                    | AnnotationKind::Recovery { .. }
            )
        }) {
            return Err(format!("E-NAME-PREDICATE-CONFLICT: {}", rule.name));
        }
        if crate::preferred_plan::capture_contract(grammar, rule, name, &recursive)?
            != Some((false, Cardinality::One))
        {
            return Err(format!("E-NAME-PREDICATE-CAPTURE: {}:{name}", rule.name));
        }
    }
    // Java checks every rule first, then resolves grammar-wide snapshot versions.
    // A later invalid capture/kind must precede an earlier version conflict.
    let mut name_versions = Vec::<(String, String)>::new();
    for rule in &grammar.rules {
        for annotation in &rule.annotations {
            let AnnotationKind::NamePredicate {
                snapshot, version, ..
            } = &annotation.kind
            else {
                continue;
            };
            if let Some((_, previous)) = name_versions.iter().find(|(id, _)| id == snapshot) {
                if previous != version {
                    return Err(format!("E-NAME-PREDICATE-VERSION: {}", rule.name));
                }
            } else {
                name_versions.push((snapshot.clone(), version.clone()));
            }
        }
    }
    if name_versions.len() > 64 {
        return Err("E-NAME-PREDICATE-LIMIT: at most 64 snapshots".into());
    }
    Ok(name_versions)
}

fn validate_ubnf_format(grammar: &ast::GrammarDecl) -> Result<()> {
    // Count first: duplicates win even when the first version is invalid or a block.
    let mut versions = grammar.settings.iter().filter(|s| s.key == "ubnf");
    let first = versions.next();
    if versions.next().is_some() {
        return Err("duplicate global @ubnf setting".into());
    }
    if first.is_some_and(|s| !matches!(&s.value, SettingValue::String(v) if v == "v1" || v == "v2"))
    {
        return Err("@ubnf must be format version v1 or v2".into());
    }
    Ok(())
}

fn validate_global_declarations(
    grammar: &ast::GrammarDecl,
    lexical: &HashMap<String, unlaxer_codegen::lexical::LexicalExpression>,
) -> Result<()> {
    let version_result = validate_ubnf_format(grammar);
    // RustGenerateCommand omits exactly `@whitespace: none` from the common
    // validator. If ubnf fails there, only the remaining global styles precede it.
    // Valid versions retain the original lowering checks on all whitespace settings.
    let whitespace: Vec<_> = grammar
        .settings
        .iter()
        .filter(|s| s.key == "whitespace")
        .filter(|s| {
            version_result.is_ok() || !matches!(&s.value, SettingValue::String(v) if v == "none")
        })
        .collect();
    if whitespace.len() > 1 {
        return Err("E-WHITESPACE-GLOBAL-DUPLICATE: duplicate setting whitespace".into());
    }
    for setting in whitespace {
        let SettingValue::String(style) = &setting.value else {
            return Err("E-WHITESPACE-GLOBAL-STYLE: unsupported block setting whitespace".into());
        };
        named_whitespace_style(style, lexical).map_err(|_| {
            format!("E-WHITESPACE-GLOBAL-STYLE: unsupported setting whitespace: {style}")
        })?;
    }
    version_result?;
    match crate::validation::literal_boundary(grammar) {
        Some((_, message, _)) => Err(message.into()),
        None => Ok(()),
    }
}

/// The rule declaration diagnostics from Java GrammarValidator, in validator order.
/// Run after the existing schema checks (#825), before Rust's root requirement.
fn validate_declarations(
    grammar: &ast::GrammarDecl,
    lexical: &HashMap<String, unlaxer_codegen::lexical::LexicalExpression>,
) -> Result<()> {
    for rule in &grammar.rules {
        let mut whitespace_count = 0;
        let mut mapping = None;
        let mut left = false;
        let mut right = false;
        let mut precedence_count = 0;
        let mut interleave = None;
        let mut interleave_count = 0;
        let mut scope = None;
        let mut scope_count = 0;
        for annotation in &rule.annotations {
            match &annotation.kind {
                AnnotationKind::Whitespace { style } => {
                    whitespace_count += 1;
                    named_whitespace_style(style.as_deref().unwrap_or("javaStyle"), lexical)
                        .map_err(|message| {
                            format!(
                                "E-WHITESPACE-RULE-STYLE: {}",
                                message.strip_prefix("E-WHITESPACE: ").unwrap_or(&message)
                            )
                        })?;
                }
                AnnotationKind::Mapping { params, .. } => mapping = Some(params),
                AnnotationKind::LeftAssoc => left = true,
                AnnotationKind::RightAssoc => right = true,
                AnnotationKind::Precedence { .. } => precedence_count += 1,
                AnnotationKind::Interleave { profile } => {
                    interleave_count += 1;
                    interleave.get_or_insert(profile);
                }
                AnnotationKind::ScopeTree { mode } => {
                    scope_count += 1;
                    scope.get_or_insert(mode);
                }
                _ => (),
            }
        }
        if whitespace_count > 1 {
            return Err(format!(
                "E-WHITESPACE-RULE-DUPLICATE: duplicate @whitespace on {}",
                rule.name
            ));
        }
        if let Some(params) = mapping {
            let mut captures = HashSet::new();
            collect_capture_names(&rule.body, &mut captures);
            let names: HashSet<_> = params.iter().collect();
            let constraints = typeof_names(&rule.body);
            let code = if names.len() != params.len() {
                Some("E-MAPPING-DUPLICATE-PARAM")
            } else if params.iter().any(|p| !captures.contains(p)) {
                Some("E-MAPPING-MISSING-CAPTURE")
            } else if captures
                .iter()
                .any(|c| !names.contains(c) && !constraints.contains(c))
            {
                Some("E-MAPPING-UNLISTED-CAPTURE")
            } else {
                None
            };
            if let Some(code) = code {
                return Err(format!(
                    "{code}: @mapping params must match capture names on {}",
                    rule.name
                ));
            }
        }
        if left && right {
            return Err(format!(
                "E-ASSOC-BOTH: duplicate/conflicting associativity on {}",
                rule.name
            ));
        }
        // Keep #835's missing/duplicate-precedence priority; otherwise validateAssoc runs
        // before choice profiles, precedence and references in Java.
        if (left || right) && precedence_count == 1 {
            let mut captures = HashSet::new();
            collect_capture_names(&rule.body, &mut captures);
            let required = ["left", "op", "right"];
            // The first error of Java's validateAssoc, in its order. Returning a later
            // declaration code here would contradict the Java validator.
            let code = match mapping {
                None => Some("E-ASSOC-NO-MAPPING"),
                Some(params)
                    if required
                        .iter()
                        .any(|name| !params.iter().any(|param| param == name)) =>
                {
                    Some("E-ASSOC-MAPPING-PARAM")
                }
                _ if required.iter().any(|name| !captures.contains(*name)) => {
                    Some("E-ASSOC-MISSING-CAPTURE")
                }
                _ if !contains_declared_repeat(&rule.body) => Some("E-ASSOC-NO-REPEAT"),
                _ if right && !canonical_right_assoc(rule) => Some("E-RIGHTASSOC-NONCANONICAL"),
                _ => None,
            };
            if let Some(code) = code {
                let detail = if right {
                    "@rightAssoc requires left { op Self } with scalar base and params=[left, op, right]"
                } else {
                    "@leftAssoc requires left { op right } with scalar operands and params=[left, op, right]"
                };
                return Err(format!("{code}: {detail} on {}", rule.name));
            }
        }
        // Preserve existing choice-profile errors, which Java diagnoses before
        // precedence/consistency. Ordinary lowering will return their old messages.
        let count = |test: fn(&AnnotationKind) -> bool| {
            rule.annotations.iter().filter(|a| test(&a.kind)).count()
        };
        let longest = count(|a| matches!(a, AnnotationKind::LongestChoice));
        let predictive = count(|a| matches!(a, AnnotationKind::PredictiveChoice));
        let unique = count(|a| matches!(a, AnnotationKind::UniqueLongestChoice));
        let alternatives = rule.body.alternatives.len();
        // Unique-longest errors and duplicate longest annotations precede shape.
        let unique_error = unique > 0
            && (unique > 1
                || !(2..=64).contains(&alternatives)
                || left
                || right
                || longest > 0
                || predictive > 0);
        if !unique_error && longest == 1 && alternatives < 2 {
            return Err(format!(
                "E-LONGEST-CHOICE-SHAPE: @longestChoice requires multiple alternatives on {}",
                rule.name
            ));
        }
        if (longest > 0 && (longest > 1 || alternatives < 2 || left || right))
            || (predictive > 0
                && (predictive > 1 || alternatives < 2 || left || right || longest > 0))
            || (unique > 0
                && (unique > 1
                    || !(2..=64).contains(&alternatives)
                    || left
                    || right
                    || longest > 0
                    || predictive > 0))
        {
            return Ok(());
        }
        if precedence_count > 1 {
            return Err(format!(
                "E-PRECEDENCE-DUPLICATE: duplicate @precedence on {}",
                rule.name
            ));
        }
        if precedence_count > 0 && !left && !right {
            return Err(format!(
                "E-PRECEDENCE-NO-ASSOC: associativity and @precedence must occur together on {}",
                rule.name
            ));
        }
        if interleave_count > 1 {
            return Err(format!(
                "E-ANNOTATION-DUPLICATE-INTERLEAVE: duplicate @interleave on {}",
                rule.name
            ));
        }
        if let Some(profile) = interleave {
            if !matches!(profile.trim(), "javaStyle" | "commentsAndSpaces") {
                return Err(format!(
                    "E-ANNOTATION-INTERLEAVE-PROFILE: unsupported interleave profile {profile}"
                ));
            }
        }
        if scope_count > 1 {
            return Err(format!(
                "E-ANNOTATION-DUPLICATE-SCOPETREE: duplicate @scopeTree on {}",
                rule.name
            ));
        }
        if let Some(mode) = scope {
            if !matches!(mode.trim(), "lexical" | "dynamic") {
                return Err(format!(
                    "E-ANNOTATION-SCOPETREE-MODE: unsupported scopeTree mode {mode}"
                ));
            }
        }
        if crate::validation::empty_recovery_sync(rule) {
            return Err(format!(
                "E-ANNOTATION-RECOVERY-SYNC: @recovery(sync=...) has no sync token on {}",
                rule.name
            ));
        }
        validate_typeof(rule)?;
    }
    // Java checks missing precedence only after all rule-local diagnostics.
    for rule in &grammar.rules {
        let assoc = rule.annotations.iter().any(|a| {
            matches!(
                a.kind,
                AnnotationKind::LeftAssoc | AnnotationKind::RightAssoc
            )
        });
        let precedence = rule
            .annotations
            .iter()
            .any(|a| matches!(a.kind, AnnotationKind::Precedence { .. }));
        if assoc && !precedence {
            return Err(format!(
                "E-ASSOC-NO-PRECEDENCE: associativity and @precedence must occur together on {}",
                rule.name
            ));
        }
    }
    let defined: HashSet<_> = grammar
        .rules
        .iter()
        .map(|r| r.name.as_str())
        .chain(grammar.tokens.iter().map(|t| t.name.as_str()))
        .chain(crate::indentation::reserved(grammar))
        .collect();
    for rule in &grammar.rules {
        // Match GrammarValidator.collectReferencedRuleNames: transparent bodies,
        // optional and repeat, in source order. Other atomic forms retain lowering checks.
        let mut pending: Vec<_> = rule
            .body
            .alternatives
            .iter()
            .flat_map(|s| &s.elements)
            .map(|e| &e.element)
            .rev()
            .collect();
        while let Some(element) = pending.pop() {
            match &element.kind {
                ElementKind::RuleRef {
                    namespace: None,
                    name,
                } if !defined.contains(name.as_str()) => {
                    return Err(format!("E-RULE-UNDEFINED: unknown reference {name}"));
                }
                ElementKind::RuleRef {
                    namespace: Some(_), ..
                } => {
                    // Imports are resolved before lowering; retain the established
                    // qualified-reference explanation for an unresolved namespace.
                    return Err("E-RULE-UNDEFINED: unsupported qualified rule reference".into());
                }
                ElementKind::OwnedCapture { body, .. }
                | ElementKind::CaptureScope(body)
                | ElementKind::Commit { body, .. }
                | ElementKind::Label { body, .. }
                | ElementKind::Catch { choice: body, .. }
                | ElementKind::Group(body)
                | ElementKind::Optional(body)
                | ElementKind::Repeat(body) => {
                    pending.extend(
                        body.alternatives
                            .iter()
                            .flat_map(|s| &s.elements)
                            .map(|e| &e.element)
                            .rev(),
                    );
                }
                _ => (),
            }
        }
    }
    Ok(())
}

// Match GrammarValidator's syntax checks, without constructing runtime IR.
fn contains_declared_repeat(body: &ast::RuleBody) -> bool {
    let mut pending = vec![body];
    while let Some(body) = pending.pop() {
        for element in body.alternatives.iter().flat_map(|s| &s.elements) {
            match &element.element.kind {
                ElementKind::Repeat(_) => return true,
                ElementKind::OwnedCapture { body, .. }
                | ElementKind::CaptureScope(body)
                | ElementKind::Commit { body, .. }
                | ElementKind::Label { body, .. }
                | ElementKind::Catch { choice: body, .. }
                | ElementKind::Group(body)
                | ElementKind::Optional(body) => pending.push(body),
                _ => (),
            }
        }
    }
    false
}

fn canonical_right_assoc(rule: &ast::RuleDecl) -> bool {
    let [top] = rule.body.alternatives.as_slice() else {
        return false;
    };
    let [_, second] = top.elements.as_slice() else {
        return false;
    };
    let ElementKind::Repeat(body) = &second.element.kind else {
        return false;
    };
    let [tail] = body.alternatives.as_slice() else {
        return false;
    };
    let [_, right] = tail.elements.as_slice() else {
        return false;
    };
    // Java checks the terminal rule name here; namespace resolution runs later.
    matches!(&right.element.kind, ElementKind::RuleRef { name, .. } if name == &rule.name)
}

fn direct_ref(atom: &ast::AtomicElement, target: &str) -> bool {
    matches!(&atom.kind, ElementKind::RuleRef { name, .. } if name == target)
}

fn direct_ref_in_body(body: &ast::RuleBody, target: &str) -> bool {
    body.alternatives.iter().any(|alternative| {
        alternative
            .elements
            .iter()
            .any(|annotated| direct_ref(&annotated.element, target))
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shape {
    kind: Kind,
    cardinality: Cardinality,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FixedShape {
    Unknown,
    Empty,
    Value(Shape),
}
impl FixedShape {
    fn wrap(self, count: Cardinality, nullable: bool) -> Self {
        match self {
            Self::Unknown if nullable => Self::Empty,
            Self::Value(value) => Self::Value(wrap_node(value, count)),
            other => other,
        }
    }
    fn join(self, other: Self, sequence: bool) -> Result<Self> {
        Ok(match (self, other) {
            (Self::Unknown, b) | (b, Self::Unknown) if !sequence => b,
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::Empty, b) | (b, Self::Empty) => {
                if sequence {
                    b
                } else {
                    b.wrap(Cardinality::Optional, true)
                }
            }
            (Self::Value(a), Self::Value(b)) => Self::Value(merge(a, b, sequence)?),
        })
    }
}

pub fn lower(grammar: &ast::GrammarDecl) -> Result<GrammarIr> {
    lower_in_order(grammar, false)
}

/// The check inventory chooses the structural schema diagnostic before general
/// lowering diagnostics (#825). CLI generation follows GrammarValidator order.
pub(crate) fn lower_for_check(grammar: &ast::GrammarDecl) -> Result<GrammarIr> {
    validate_repeat_and_precedence_bounds(grammar)?;
    crate::nested_captures::validate(grammar)?;
    // Java compares the Java types here and the Rust fields only after the IR (#1136).
    crate::validation::lowering_families(grammar)?;
    lower_in_order(grammar, true)
}

/// Validator-phase analyses that the authoring inventory does not repeat (#931).
pub(crate) fn schema_rejects(grammar: &ast::GrammarDecl) -> bool {
    grammar.tokens.iter().any(regex_retired)
        || validate_name_predicates(grammar).is_err()
        || crate::nested_captures::validate(grammar).is_err()
        || validate_repeat_and_precedence_bounds(grammar).is_err()
        || crate::common_fields::families(grammar).is_err()
        || validate_enum_rules(grammar).is_err()
}

fn validate_repeat_and_precedence_bounds(grammar: &ast::GrammarDecl) -> Result<()> {
    crate::bounded::validate(grammar)?;
    for rule in &grammar.rules {
        for annotation in &rule.annotations {
            if matches!(
                annotation.kind,
                AnnotationKind::Precedence { level: i32::MIN }
            ) {
                return Err(format!(
                    "E-PRECEDENCE-OVERFLOW: precedence level exceeds 2147483647 at CP {}..{}",
                    annotation.span.codepoint_start, annotation.span.codepoint_end
                ));
            }
        }
    }
    Ok(())
}

fn regex_retired(token: &ast::TokenDecl) -> bool {
    matches!(&token.kind, TokenKind::Regex { .. })
        || matches!(&token.kind, TokenKind::Simple { parser_class }
            if parser_class == "RegexTokenParser" || parser_class == "org.unlaxer.dsl.runtime.RegexTokenParser")
}

fn lower_in_order(grammar: &ast::GrammarDecl, schema_checked: bool) -> Result<GrammarIr> {
    if grammar.tokens.iter().any(regex_retired) {
        return Err("E-REGEX-RETIRED: REGEX execution was removed; use token NAME ::= expression; (see docs/regex-retirement.md)".into());
    }
    if !schema_checked {
        // Java validates source cycles immediately after retired regex tokens,
        // before schema/declaration checks can obscure the first diagnostic.
        crate::validation::require_no_left_recursion(grammar)?;
        crate::nested_captures::validate(grammar)?;
    }
    let format_two = grammar.settings.iter().any(|setting| {
        setting.key == "ubnf"
            && matches!(&setting.value, ast::SettingValue::String(value) if value == "v2")
    });
    if format_two
        && grammar.tokens.iter().any(|token| {
            matches!(token.kind,
        ast::TokenKind::CharRange { min, max } if (min as u32) <= 0xdfff && (max as u32) >= 0xd800)
        })
    {
        return Err("E-TOKEN-RANGE-SURROGATE: range must not contain surrogates".into());
    }
    let mut ir = Lowering {
        grammar,
        nested_rule: false,
        rule_trivia: false,
        nested_captured: std::cell::Cell::new(false),
        ids: HashMap::new(),
        tokens: HashMap::new(),
        bodies: Vec::new(),
        mappings: Vec::new(),
        enums: Vec::new(),
        comparisons: Vec::new(),
        skips: Vec::new(),
        operators: Vec::new(),
        catalogs: Vec::new(),
        longest_choices: Vec::new(),
        unique_longest_choices: Vec::new(),
        predictive_choices: Vec::new(),
        recoveries: Vec::new(),
        nullable: HashSet::new(),
        analysis_depth: Cell::new(0),
        recursive_shapes: std::array::from_fn(|_| std::cell::OnceCell::new()),
    }
    .run(schema_checked)?;
    crate::numeric_fields::refine(grammar, &mut ir);
    crate::associative_spines::refine(grammar, &mut ir)?;
    crate::evaluation::apply(grammar, &ir, String::new())?;
    Ok(ir)
}

struct Lowering<'a> {
    grammar: &'a ast::GrammarDecl,
    nested_rule: bool,
    /// Whether the rule being lowered reads trivia between the elements of a sequence.
    rule_trivia: bool,
    /// Lowering the inside of a nested capture, where container alternatives keep their boundaries.
    nested_captured: std::cell::Cell<bool>,
    ids: HashMap<String, usize>,
    tokens: HashMap<String, Expression>,
    bodies: Vec<Expression>,
    mappings: Vec<Option<(String, Vec<String>)>>,
    enums: Vec<Vec<String>>,
    comparisons: Vec<Option<String>>,
    skips: Vec<bool>,
    operators: Vec<Option<Operator>>,
    catalogs: Vec<Option<unlaxer_codegen::lexical::Text>>,
    longest_choices: Vec<bool>,
    unique_longest_choices: Vec<bool>,
    predictive_choices: Vec<bool>,
    recoveries: Vec<Option<(ast::RecoveryMode, Vec<String>)>>,
    nullable: HashSet<usize>,
    analysis_depth: Cell<usize>,
    recursive_shapes: [std::cell::OnceCell<Vec<Shape>>; 2],
}

struct AnalysisDepth<'a>(&'a Cell<usize>);
impl Drop for AnalysisDepth<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

impl Lowering<'_> {
    fn collect_root_enums(
        &self,
        id: usize,
        seen: &mut HashSet<usize>,
        result: &mut HashSet<usize>,
    ) {
        if !seen.insert(id) || self.skips[id] {
            return;
        }
        if !self.enums[id].is_empty() {
            result.insert(id);
            return;
        }
        if self.mappings[id].is_some() {
            return;
        }
        let mut refs = HashSet::new();
        references(&self.bodies[id], &mut refs);
        for target in refs {
            self.collect_root_enums(target, seen, result);
        }
    }
    fn contains_enum(&self, expression: &Expression, seen: &mut HashSet<usize>) -> bool {
        if let Expression::Reference(id) = expression {
            if !self.enums[*id].is_empty() {
                return true;
            }
            if self.mappings[*id].is_some() || self.skips[*id] || !seen.insert(*id) {
                return false;
            }
            return self.contains_enum(&self.bodies[*id], seen);
        }
        children(expression)
            .iter()
            .any(|child| self.contains_enum(child, seen))
    }
    fn lower_recovery(
        &self,
        mode: ast::RecoveryMode,
        sync_tokens: &[String],
        rule_name: &str,
    ) -> (RecoveryMode, Vec<String>) {
        match mode {
            ast::RecoveryMode::Sync => (
                // validate_declarations rejects an empty list; it never means ";" (#1212).
                RecoveryMode::Sync,
                sync_tokens.to_vec(),
            ),
            ast::RecoveryMode::Auto => {
                let follow = self.follow_tokens(rule_name);
                if follow.is_empty() {
                    (RecoveryMode::Sync, vec![";".into()])
                } else {
                    (RecoveryMode::BeforeSync, follow)
                }
            }
            ast::RecoveryMode::Skip => (RecoveryMode::Skip, self.follow_tokens(rule_name)),
        }
    }

    /// Mirrors Java's deliberately conservative immediate-successor heuristic.
    fn follow_tokens(&self, target: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        for rule in &self.grammar.rules {
            self.follow_body(&rule.body, target, &mut tokens);
        }
        tokens
    }

    fn follow_body(&self, body: &ast::RuleBody, target: &str, tokens: &mut Vec<String>) {
        for alternative in &body.alternatives {
            for (index, annotated) in alternative.elements.iter().enumerate() {
                let atom = &annotated.element;
                let next = alternative
                    .elements
                    .get(index + 1)
                    .map(|value| &value.element);
                if matches!(&atom.kind, ElementKind::RuleRef { name, .. } if name == target) {
                    if let Some(next) = next {
                        self.first_atom(next, tokens, &mut HashSet::new());
                    }
                }
                match &atom.kind {
                    ElementKind::OwnedCapture { body: inner, .. }
                    | ElementKind::CaptureScope(inner)
                    | ElementKind::Commit { body: inner, .. }
                    | ElementKind::Label { body: inner, .. }
                    | ElementKind::Catch { choice: inner, .. }
                    | ElementKind::Group(inner)
                    | ElementKind::Optional(inner) => {
                        self.follow_body(inner, target, tokens);
                    }
                    ElementKind::Repeat(inner) => {
                        if direct_ref_in_body(inner, target) {
                            if let Some(next) = next {
                                self.first_atom(next, tokens, &mut HashSet::new());
                            }
                        }
                        self.follow_body(inner, target, tokens);
                    }
                    ElementKind::OneOrMore(inner)
                    | ElementKind::BoundedRepeat { element: inner, .. }
                        if direct_ref(inner, target) =>
                    {
                        if let Some(next) = next {
                            self.first_atom(next, tokens, &mut HashSet::new());
                        }
                        // Java's AtomicElement overload has no internal sequence.
                    }
                    _ => {}
                }
            }
        }
    }

    fn first_body(
        &self,
        body: &ast::RuleBody,
        tokens: &mut Vec<String>,
        visited: &mut HashSet<String>,
    ) {
        for alternative in &body.alternatives {
            for annotated in &alternative.elements {
                let atom = &annotated.element;
                self.first_atom(atom, tokens, visited);
                if !matches!(
                    &atom.kind,
                    ElementKind::Optional(_)
                        | ElementKind::Repeat(_)
                        | ElementKind::BoundedRepeat { min: 0, .. }
                ) {
                    break;
                }
            }
        }
    }

    fn first_atom(
        &self,
        atom: &ast::AtomicElement,
        tokens: &mut Vec<String>,
        visited: &mut HashSet<String>,
    ) {
        match &atom.kind {
            ElementKind::Terminal(value) => {
                if let Some(value) = value.as_str() {
                    if !tokens.iter().any(|token| token == value) {
                        tokens.push(value.into());
                    }
                }
            }
            ElementKind::OwnedCapture { body: inner, .. }
            | ElementKind::CaptureScope(inner)
            | ElementKind::Commit { body: inner, .. }
            | ElementKind::Label { body: inner, .. }
            | ElementKind::Catch { choice: inner, .. }
            | ElementKind::Group(inner)
            | ElementKind::Optional(inner)
            | ElementKind::Repeat(inner) => {
                self.first_body(inner, tokens, visited);
            }
            ElementKind::OneOrMore(inner) | ElementKind::BoundedRepeat { element: inner, .. } => {
                self.first_atom(inner, tokens, visited);
            }
            ElementKind::Separated { element, .. } => self.first_atom(element, tokens, visited),
            ElementKind::RuleRef { name, .. } if visited.insert(name.clone()) => {
                if let Some(rule) = self.grammar.rules.iter().find(|rule| rule.name == *name) {
                    self.first_body(&rule.body, tokens, visited);
                }
            }
            _ => {}
        }
    }

    fn enter_analysis(&self) -> Result<AnalysisDepth<'_>> {
        let depth = self.analysis_depth.get();
        if depth >= 256 {
            return Err("structural analysis depth exceeds 256".into());
        }
        self.analysis_depth.set(depth + 1);
        Ok(AnalysisDepth(&self.analysis_depth))
    }
    fn run(self, schema_checked: bool) -> Result<GrammarIr> {
        let lexical = crate::lexical::compile(self.grammar)
            .map_err(|message| format!("E-LEXICAL: {message}"))?;
        if !self.grammar.imports.is_empty() {
            return Err("unsupported imports".into());
        }
        let (adapter_registry, adapter_issues) = AdapterRegistry::from_grammar(self.grammar);
        if let Some(issue) = adapter_issues.first() {
            return Err(format!("{}: {}", issue.code, issue.subject));
        }
        if let Some(issue) = token_contract_diagnostics(self.grammar).first() {
            return Err(format!("{}: {}", issue.code, issue.subject));
        }
        if let Some(issue) = feature_diagnostics(self.grammar).first() {
            return Err(format!("{}: {}", issue.code, issue.subject));
        }
        if let Some(issue) = crate::token_stream::problems(self.grammar).first() {
            return Err(format!("{}: {}", issue.code, issue.subject));
        }
        if let Some(issue) = crate::global_comment::problems(self.grammar).first() {
            return Err(format!("{}: {}", issue.code, issue.subject));
        }
        crate::lexical_contexts::validate(self.grammar)?;
        crate::indentation::validate(self.grammar)?;
        let name_versions = validate_name_predicates(self.grammar)?;
        crate::semantic_predicates::validate(self.grammar)?;
        crate::embedded::validate(self.grammar)?;
        crate::raising::validate(self.grammar)?;
        validate_global_declarations(self.grammar, &lexical)?;
        if !schema_checked {
            validate_repeat_and_precedence_bounds(self.grammar)?;
            crate::validation::lowering_families(self.grammar)?;
        }
        validate_enum_rules(self.grammar)?;
        let declaration_error = match validate_declarations(self.grammar, &lexical) {
            // Preserve the existing root-projection explanation when it fails;
            // otherwise use the assoc explanation, still before undefined refs.
            Err(error) if error.starts_with("E-ASSOC-NO-MAPPING:") => Some(error),
            result => {
                result?;
                None
            }
        };
        crate::evaluation::validate(self.grammar)?;
        // Preserve the existing assoc root-projection explanation (#833); name
        // predicates have already been checked against the source syntax.
        let deferred = declaration_error.clone();
        self.run_after_declarations(lexical, adapter_registry, declaration_error, name_versions)
            .map_err(|error| match deferred {
                Some(deferred)
                    if deferred.starts_with("E-ASSOC-NO-MAPPING:")
                        && error == "root must resolve to exactly one AST node" =>
                {
                    format!("E-ASSOC-NO-MAPPING: {error}")
                }
                // A semantic predicate refusal follows name predicates in Java too.
                Some(deferred)
                    if !error.starts_with("E-NAME-PREDICATE-")
                        && !error.starts_with("E-PREDICATE-") =>
                {
                    deferred
                }
                _ => error,
            })
    }

    fn run_after_declarations(
        mut self,
        mut lexical: HashMap<String, unlaxer_codegen::lexical::LexicalExpression>,
        adapter_registry: AdapterRegistry,
        declaration_error: Option<String>,
        name_versions: Vec<(String, String)>,
    ) -> Result<GrammarIr> {
        let line_comments = crate::global_comment::line_comments(self.grammar);
        let whitespace_definitions = lexical.clone();
        let mut whitespace = false;
        let mut global_style = "none".to_owned();
        let mut settings = HashSet::new();
        let mut memo_safe_tokens = HashSet::new();
        for setting in &self.grammar.settings {
            if matches!(
                setting.key.as_str(),
                "ubnf" | "tokenAdapter" | "tokenContract" | "embedded" | "embedding" | "comment"
            ) {
                continue;
            }
            if setting.key != "memoSafeToken"
                && setting.key != "feature"
                && !settings.insert(&setting.key)
            {
                return Err(format!("duplicate setting {}", setting.key));
            }
            let SettingValue::String(value) = &setting.value else {
                if setting.key == "memoSafeToken" {
                    return Err("memoSafeToken requires token alias string".into());
                }
                return Err(format!("unsupported block setting {}", setting.key));
            };
            match setting.key.as_str() {
                "feature"
                    if matches!(
                        value.as_str(),
                        "tokenContractsV1"
                            | "contextAccessorsV1"
                            | "parseBindingsV1"
                            | "tokenProgressContractsV1"
                            | "declarativeTokensV1"
                            | crate::modules::RULE_MODULES
                    ) => {}
                "whitespace" => {
                    global_style = value.clone();
                    whitespace = named_whitespace_style(value, &whitespace_definitions)
                        .map_err(|_| format!("unsupported setting whitespace: {value}"))?
                }
                "package" | "tokenStream" | "indentation" | "automaticSemicolon"
                | "literalBoundary" => {}
                "memoSafeToken" => {
                    let alias = value.trim();
                    if !memo_safe_tokens.insert(alias) {
                        return Err(format!("duplicate memoSafeToken alias {alias}"));
                    }
                    let Some(token) = self.grammar.tokens.iter().find(|token| token.name == alias)
                    else {
                        return Err(format!("memoSafeToken undefined token alias {alias}"));
                    };
                    let memo_allowed = match &token.kind {
                        TokenKind::Simple { .. } | TokenKind::Declarative { .. } => true,
                        TokenKind::Adapter { id, version } => matches!(
                            adapter_registry.resolve(id, version),
                            Ok(AdapterBinding::Builtin(_))
                        ),
                        _ => false,
                    };
                    if !memo_allowed {
                        return Err(if matches!(token.kind, TokenKind::Adapter { .. }) {
                            format!("memoSafeToken alias must name a Simple or builtin Adapter token {alias}")
                        } else {
                            format!("memoSafeToken alias must name a Simple token {alias}")
                        });
                    }
                }
                _ => return Err(format!("unsupported setting {}: {value}", setting.key)),
            }
        }
        for token in &self.grammar.tokens {
            let expression = if let Some(expression) = lexical.remove(&token.name) {
                Expression::LexicalToken {
                    name: token.name.clone(),
                    expression,
                }
            } else if token.kind == TokenKind::Empty && lexical_literals(self.grammar) {
                Expression::EmptyLiteralToken
            } else {
                token_expression_with_registry(&token.kind, &adapter_registry)?
            };
            if self.tokens.insert(token.name.clone(), expression).is_some() {
                return Err(format!("duplicate token {}", token.name));
            }
        }
        // Reserved only when opted in; validation rejects same-named rules and tokens (#1113).
        for name in crate::indentation::reserved(self.grammar) {
            let marker = IndentationMarker::from_name(name).expect("layout marker");
            self.tokens
                .insert(name.into(), Expression::IndentationToken(marker));
        }
        let mut root = None;
        let has_scope = self.grammar.rules.iter().any(|rule| {
            rule.annotations
                .iter()
                .any(|annotation| matches!(annotation.kind, AnnotationKind::ScopeTree { .. }))
        });
        let mut rule_effects = Vec::new();
        let mut rule_whitespace = Vec::new();
        let mut rule_line_comments = Vec::new();
        let mut has_local_trivia = false;
        let mut methods = HashMap::new();
        let mut associativity_by_level = HashMap::new();
        for (i, rule) in self.grammar.rules.iter().enumerate() {
            if self.ids.insert(rule.name.clone(), i).is_some()
                || self.tokens.contains_key(&rule.name)
            {
                return Err(format!("duplicate rule/token {}", rule.name));
            }
            let mut mapping = None;
            let skip = rule
                .annotations
                .iter()
                .any(|annotation| matches!(annotation.kind, AnnotationKind::Skip));
            let is_enum = rule
                .annotations
                .iter()
                .any(|annotation| matches!(annotation.kind, AnnotationKind::Enum));
            let mut associativity = None;
            let mut longest_choice = false;
            let mut unique_longest_choice = false;
            let mut predictive_choice = false;
            let mut recovery = None;
            let mut precedence = None;
            let mut local_whitespace = None;
            let mut interleave = false;
            let mut catalog = None;
            let mut effects = RuleEffects::default();
            let mut comparison = None;
            for annotation in &rule.annotations {
                match &annotation.kind {
                    AnnotationKind::NamePredicate { .. } | AnnotationKind::Predicate { .. } => {}
                    AnnotationKind::Root => {
                        if root.replace(i).is_some() {
                            return Err("multiple @root annotations".into());
                        }
                    }
                    AnnotationKind::Mapping { class_name, params } => {
                        if mapping.is_some() {
                            return Err(format!("multiple @mapping on {}", rule.name));
                        }
                        if !skip && !is_enum {
                            identifier(&crate::common_fields::rust_name(class_name))?;
                        }
                        if !skip && !is_enum {
                            let method = method_name(&crate::common_fields::rust_name(class_name));
                            if let Some(previous) = methods.insert(method, class_name.clone()) {
                                if previous != *class_name {
                                    return Err(format!(
                                        "mapping method collision {previous} / {class_name}"
                                    ));
                                }
                            }
                        }
                        mapping =
                            Some((crate::common_fields::rust_name(class_name), params.clone()));
                    }
                    AnnotationKind::Skip => {}
                    AnnotationKind::LeftAssoc | AnnotationKind::RightAssoc => {
                        let value = if matches!(annotation.kind, AnnotationKind::LeftAssoc) {
                            Associativity::Left
                        } else {
                            Associativity::Right
                        };
                        if associativity.replace(value).is_some() {
                            return Err(format!(
                                "duplicate/conflicting associativity on {}",
                                rule.name
                            ));
                        }
                    }
                    AnnotationKind::LongestChoice => {
                        if longest_choice {
                            return Err(format!("duplicate @longestChoice on {}", rule.name));
                        }
                        longest_choice = true;
                    }
                    AnnotationKind::UniqueLongestChoice => {
                        if unique_longest_choice {
                            return Err(format!("duplicate @uniqueLongestChoice on {}", rule.name));
                        }
                        unique_longest_choice = true;
                    }
                    AnnotationKind::PredictiveChoice => {
                        if predictive_choice {
                            return Err(format!("duplicate @predictiveChoice on {}", rule.name));
                        }
                        predictive_choice = true;
                    }
                    AnnotationKind::Recovery { mode, sync_tokens } => {
                        if recovery.replace((*mode, sync_tokens.clone())).is_some() {
                            return Err(format!("duplicate @recovery on {}", rule.name));
                        }
                    }
                    AnnotationKind::Precedence { level } => {
                        if precedence.replace(*level).is_some() {
                            return Err(format!("duplicate @precedence on {}", rule.name));
                        }
                        if *level < 0 {
                            return Err("precedence must be non-negative".into());
                        }
                    }
                    AnnotationKind::LexicalContext { .. } => {}
                    AnnotationKind::Whitespace { style } => {
                        let enabled = named_whitespace_style(
                            style.as_deref().unwrap_or("javaStyle"),
                            &whitespace_definitions,
                        )?;
                        if local_whitespace.replace(enabled).is_some() {
                            return Err(format!("duplicate @whitespace on {}", rule.name));
                        }
                    }
                    AnnotationKind::Interleave { profile } => {
                        if interleave {
                            return Err(format!("duplicate @interleave on {}", rule.name));
                        }
                        if !matches!(profile.trim(), "javaStyle" | "commentsAndSpaces") {
                            return Err(format!("unsupported interleave profile {profile}"));
                        }
                        interleave = true;
                    }
                    AnnotationKind::ScopeTree { mode } => {
                        if effects.scope_mode.is_some() {
                            return Err(format!("duplicate @scopeTree on {}", rule.name));
                        }
                        effects.scope_mode = Some(match mode.trim() {
                            "lexical" => ScopeMode::Lexical,
                            "dynamic" => ScopeMode::Dynamic,
                            _ => return Err(format!("unsupported scopeTree mode {mode}")),
                        });
                    }
                    AnnotationKind::Declares {
                        symbol_capture,
                        description,
                    } => {
                        if effects.declares.is_some() {
                            return Err(format!("duplicate @declares on {}", rule.name));
                        }
                        effects.declares = Some(Declaration {
                            symbol_capture: symbol_capture.clone(),
                            description: description.clone(),
                        });
                    }
                    AnnotationKind::Backref { name } => {
                        let previous = if has_scope {
                            effects.backref.replace(name.clone())
                        } else {
                            comparison.replace(name.clone())
                        };
                        if previous.is_some() {
                            return Err(format!("duplicate @backref on {}", rule.name));
                        }
                    }
                    AnnotationKind::Catalog { context } => {
                        if catalog
                            .replace(crate::lexical::lower_text(context))
                            .is_some()
                        {
                            return Err(format!("duplicate @catalog on {}", rule.name));
                        }
                    }
                    AnnotationKind::Doc { .. }
                    | AnnotationKind::Enum
                    | AnnotationKind::Eval { .. }
                    | AnnotationKind::CommonField { .. } => {}
                    // Retained metadata, generated as if absent like Java; reported as
                    // W-ANNOTATION-IGNORED by `simple_annotations::warnings` (#715).
                    AnnotationKind::Simple { .. } => {}
                }
            }
            rule_effects.push(effects);
            if longest_choice && rule.body.alternatives.len() < 2 {
                return Err(format!(
                    "@longestChoice requires multiple alternatives on {}",
                    rule.name
                ));
            }
            if longest_choice && associativity.is_some() {
                return Err(format!(
                    "@longestChoice conflicts with associativity on {}",
                    rule.name
                ));
            }
            if predictive_choice && rule.body.alternatives.len() < 2 {
                return Err(format!(
                    "@predictiveChoice requires multiple alternatives on {}",
                    rule.name
                ));
            }
            if predictive_choice && (associativity.is_some() || longest_choice) {
                return Err(format!(
                    "@predictiveChoice conflicts with associativity/@longestChoice on {}",
                    rule.name
                ));
            }
            if unique_longest_choice {
                if !(2..=64).contains(&rule.body.alternatives.len()) {
                    return Err(format!(
                        "@uniqueLongestChoice requires 2 to 64 alternatives on {}",
                        rule.name
                    ));
                }
                if associativity.is_some() || longest_choice || predictive_choice {
                    return Err(format!("conflicting @uniqueLongestChoice on {}", rule.name));
                }
            }
            self.unique_longest_choices.push(unique_longest_choice);
            self.longest_choices.push(longest_choice);
            self.predictive_choices.push(predictive_choice);
            self.recoveries.push(recovery);
            has_local_trivia |= local_whitespace.is_some() || interleave;
            rule_whitespace.push(local_whitespace.unwrap_or(whitespace || interleave));
            // A rule-local setting elsewhere must not widen this rule's inherited policy.
            rule_line_comments.push(line_comments && local_whitespace.is_none() && !interleave);
            if associativity.is_some() != precedence.is_some() {
                return Err(format!(
                    "associativity and @precedence must occur together on {}",
                    rule.name
                ));
            }
            if let (Some(level), Some(assoc)) = (precedence, associativity) {
                if let Some(previous) = associativity_by_level.insert(level, assoc) {
                    if previous != assoc {
                        return Err(format!("precedence level {level} mixes associativity"));
                    }
                }
            }
            self.operators.push(precedence.map(|precedence| Operator {
                associativity: associativity.expect("validated annotation pair"),
                precedence,
            }));
            self.catalogs.push(catalog);
            self.enums.push(enum_literals(rule)?);
            self.mappings.push(
                if self.enums[i].is_empty() && !crate::common_fields::is_sum(self.grammar, rule) {
                    mapping
                } else {
                    None
                },
            );
            self.comparisons.push(comparison);
            self.skips.push(skip);
        }
        if root.is_none() && declaration_error.is_none() {
            return Err("exactly one @root is required".into());
        }
        self.check_parser_names()?;
        for (i, rule) in self.grammar.rules.iter().enumerate() {
            self.nested_rule = crate::nested_captures::enabled(rule);
            self.rule_trivia = rule_line_comments[i]
                || !rule_style(rule, &global_style)
                    .trim()
                    .eq_ignore_ascii_case("none");
            self.bodies.push(self.body(&rule.body)?);
        }
        loop {
            let mut changed = false;
            for (i, expression) in self.bodies.iter().enumerate() {
                if self.is_nullable(expression) {
                    changed |= self.nullable.insert(i);
                }
            }
            if !changed {
                break;
            }
        }
        for expression in &self.bodies {
            self.check_repetition(expression)?;
        }
        for i in 0..self.bodies.len() {
            self.check_left_recursion(i, &mut HashSet::new(), &mut HashSet::new())?;
        }
        if let Some(root) = root {
            if !self.expression_reaches_skip(&Expression::Reference(root), &mut HashSet::new())?
                && {
                    let shape = self.rule_shape_projected(root, &mut HashSet::new(), true)?;
                    shape.cardinality != Cardinality::One
                        || !(shape.kind == Kind::Node || matches!(shape.kind, Kind::Enum(_)))
                }
            {
                if self.contains_enum(&Expression::Reference(root), &mut HashSet::new()) {
                    return Err("E-ENUM: root must project exactly one AST node".into());
                }
                return Err("root must resolve to exactly one AST node".into());
            }
        }
        if let Some(error) = declaration_error {
            return Err(error);
        }
        let root = root.ok_or("exactly one @root is required")?;
        if self.enums.iter().any(|values| !values.is_empty())
            && self
                .mappings
                .iter()
                .flatten()
                .any(|(name, _)| name.split('.').next() == Some("EnumValue"))
        {
            return Err("E-ENUM: mapping collides with EnumValue occurrence wrapper".into());
        }
        let mut projected_enums = HashSet::new();
        self.collect_root_enums(root, &mut HashSet::new(), &mut projected_enums);
        for id in &projected_enums {
            let wrapper = format!("{}Node", self.grammar.rules[*id].name);
            if let Some(previous) = methods.insert(method_name(&wrapper), wrapper.clone()) {
                if previous != wrapper {
                    return Err("E-ENUM: enum root semantic method collision".into());
                }
            }
            if self
                .mappings
                .iter()
                .flatten()
                .any(|(name, _)| name == &wrapper)
            {
                return Err("E-ENUM: enum root wrapper name collision".into());
            }
        }
        let mut rules = Vec::new();
        for (i, expression) in self.bodies.iter().enumerate() {
            let captures = self.captures(expression)?;
            let constraint_names = typeof_names(&self.grammar.rules[i].body);
            let effects = &rule_effects[i];
            for target in effects
                .declares
                .iter()
                .map(|decl| &decl.symbol_capture)
                .chain(effects.backref.iter())
                .chain(self.comparisons[i].iter())
            {
                if !captures.contains_key(target) {
                    return Err(format!(
                        "missing rule-effect capture {target} on {}",
                        self.grammar.rules[i].name
                    ));
                }
            }
            let mapping = if projected_enums.contains(&i) {
                Some(Mapping {
                    name: format!("{}Node", self.grammar.rules[i].name),
                    fields: vec![Field {
                        name: "value".into(),
                        kind: Kind::Enum(self.grammar.rules[i].name.clone()),
                        cardinality: Cardinality::One,
                    }],
                })
            } else if let Some((name, params)) = &self.mappings[i] {
                let names: HashSet<_> = params.iter().collect();
                if names.len() != params.len()
                    || !params.iter().all(|name| captures.contains_key(name))
                    || !captures
                        .keys()
                        .all(|name| params.contains(name) || constraint_names.contains(name))
                {
                    return Err(format!(
                        "@mapping params must match capture names on {}",
                        self.grammar.rules[i].name
                    ));
                }
                let mut fields = Vec::new();
                for name in params {
                    if !self.skips[i] {
                        identifier(name)?;
                        if name == "span" || name == "semantics" {
                            return Err(format!("reserved capture name {name}"));
                        }
                    }
                    let shape = captures[name].clone();
                    fields.push(Field {
                        name: name.clone(),
                        kind: if crate::nested_captures::enabled(&self.grammar.rules[i]) {
                            crate::nested_captures::field(
                                self.grammar,
                                &self.grammar.rules[i],
                                name,
                            )?
                        } else {
                            shape.kind
                        },
                        cardinality: if crate::nested_captures::enabled(&self.grammar.rules[i]) {
                            Cardinality::One
                        } else {
                            shape.cardinality
                        },
                    });
                }
                let mapping = Mapping {
                    name: name.clone(),
                    fields,
                };
                Some(mapping)
            } else {
                // Helper-local captures remain CST metadata; only a mapping publishes AST fields.
                None
            };
            let catalog = self.catalogs[i].as_ref().map(|context| {
                let mut names: Vec<_> = captures.keys().cloned().collect();
                names.sort();
                Catalog {
                    context: context.clone(),
                    captures: names,
                }
            });
            if self.catalogs[i].is_some() && captures.is_empty() {
                return Err(format!(
                    "@catalog requires at least one capture on {}",
                    self.grammar.rules[i].name
                ));
            }
            if let Some(operator) = self.operators[i] {
                match operator.associativity {
                    // nested_captures::validate has already checked the fold of a nested owner.
                    _ if crate::nested_captures::enabled(&self.grammar.rules[i]) => {}
                    Associativity::Left => self.check_assoc(i, mapping.as_ref())?,
                    Associativity::Right => {
                        self.lower_right_assoc(i, mapping.as_ref())?;
                    }
                    Associativity::None => unreachable!("validated annotation pair"),
                }
                let mut refs = HashSet::new();
                references(expression, &mut refs);
                for reference in refs {
                    if reference == i {
                        continue;
                    }
                    if let Some(operand) = self.operators[reference] {
                        if operand.precedence <= operator.precedence {
                            return Err(format!(
                                "precedence order: {} must be lower than {}",
                                self.grammar.rules[i].name, self.grammar.rules[reference].name
                            ));
                        }
                    }
                }
            }
            let body = if self.unique_longest_choices[i] {
                let Expression::Choice(alternatives) = expression else {
                    unreachable!("validated unique longest choice shape")
                };
                Expression::UniqueLongestChoice(alternatives.clone())
            } else if self.longest_choices[i] {
                let Expression::Choice(alternatives) = expression else {
                    unreachable!("validated longest choice shape")
                };
                Expression::LongestChoice(alternatives.clone())
            } else if self.predictive_choices[i] {
                let Expression::Choice(alternatives) = expression else {
                    unreachable!("validated predictive choice shape")
                };
                let mut predictor_cache = HashMap::new();
                Expression::PredictiveChoice {
                    predictors: alternatives
                        .iter()
                        .map(|alternative| {
                            self.first_predictor(
                                alternative,
                                &mut HashSet::new(),
                                &mut predictor_cache,
                            )
                        })
                        .collect(),
                    alternatives: alternatives.clone(),
                }
            } else {
                expression.clone()
            };
            rules.push(Rule {
                name: self.grammar.rules[i].name.clone(),
                body,
                skip: self.skips[i],
                mapping: if self.skips[i] { None } else { mapping },
                operator: self.operators[i],
                catalog,
                enum_literals: self.enums[i].clone(),
                type_constraints: self.type_constraints(i, &captures)?,
                documentation: self.grammar.rules[i]
                    .annotations
                    .iter()
                    .filter_map(|annotation| {
                        if let AnnotationKind::Doc { text } = &annotation.kind {
                            Some(crate::lexical::lower_text(text))
                        } else {
                            None
                        }
                    })
                    .collect(),
            });
        }
        // A shared variant has one public type contract, independent of declaration order.
        let mut variants: HashMap<String, Mapping> = HashMap::new();
        for mapping in rules.iter().filter_map(|rule| rule.mapping.as_ref()) {
            if let Some(previous) = variants.get_mut(&mapping.name) {
                if previous.fields.len() != mapping.fields.len()
                    || previous
                        .fields
                        .iter()
                        .zip(&mapping.fields)
                        .any(|(a, b)| a.name != b.name || a.cardinality != b.cardinality)
                {
                    if previous
                        .fields
                        .iter()
                        .chain(&mapping.fields)
                        .any(|f| matches!(f.kind, Kind::Enum(_)))
                    {
                        return Err(
                            "E-ENUM-JOIN: incompatible shared enum mapping schema requires #539"
                                .into(),
                        );
                    }
                    return Err(format!(
                        "incompatible shared mapping schema {}",
                        mapping.name
                    ));
                }
                for (field, other) in previous.fields.iter_mut().zip(&mapping.fields) {
                    field.kind = join_kind(field.kind.clone(), other.kind.clone());
                }
            } else {
                variants.insert(mapping.name.clone(), mapping.clone());
            }
        }
        let needs_values = variants
            .values()
            .flat_map(|m| &m.fields)
            .any(|f| f.kind == Kind::Value)
            || rules
                .iter()
                .flat_map(|rule| &rule.type_constraints)
                .any(|value| {
                    value.capture.kind == Kind::Value || value.reference.kind == Kind::Value
                });
        for (i, rule) in rules.iter_mut().enumerate() {
            if let Some(mapping) = &rule.mapping {
                rule.mapping = Some(variants[&mapping.name].clone());
            }
            for constraint in &mut rule.type_constraints {
                if let Some(mapping) = &rule.mapping {
                    for value in [&mut constraint.capture, &mut constraint.reference] {
                        if let Some(field) =
                            mapping.fields.iter().find(|field| field.name == value.name)
                        {
                            *value = field.clone();
                        }
                    }
                }
            }
            if needs_values && !rule.skip {
                rule.body = if rule.mapping.is_none() {
                    self.project_helper_value(&rule.body)?
                } else {
                    let mut projection = rule.mapping.clone().unwrap();
                    for constraint in &rule.type_constraints {
                        for value in [&constraint.capture, &constraint.reference] {
                            if !projection
                                .fields
                                .iter()
                                .any(|field| field.name == value.name)
                            {
                                projection.fields.push(value.clone());
                            }
                        }
                    }
                    self.project_text_values(&rule.body, Some(&projection))?
                };
            }
            if rule
                .operator
                .is_some_and(|op| op.associativity == Associativity::Right)
            {
                // Shape validation happened before projection. Only the outer structure changes.
                rule.body = right_associative_body(&rule.body);
            }
            // Resolve unannotated callees against the grammar, not a caller's local mode.
            let style = rule_style(&self.grammar.rules[i], &global_style);
            if let Some(definition) = whitespace_definitions
                .get(style.trim())
                .filter(|_| whitespace_style(style).is_err())
            {
                rule.body = Expression::LexicalTriviaScope {
                    child: Box::new(rule.body.clone()),
                    definition: definition.clone(),
                };
            } else if has_local_trivia || line_comments || whitespace_style(&global_style).is_err()
            {
                rule.body = Expression::TriviaScope {
                    child: Box::new(rule.body.clone()),
                    java_whitespace: rule_whitespace[i],
                    line_comments: rule_line_comments[i],
                };
            }
            for annotation in &self.grammar.rules[i].annotations {
                if let AnnotationKind::LexicalContext { tokens, literals } = &annotation.kind {
                    rule.body = Expression::LexicalContextScope {
                        child: Box::new(rule.body.clone()),
                        terminals: crate::lexical_contexts::terminals(
                            self.grammar,
                            tokens,
                            literals,
                        )?,
                    };
                }
            }
            if crate::indentation::is_block(self.grammar, &self.grammar.rules[i]) {
                rule.body = Expression::IndentationScope(Box::new(rule.body.clone()));
            }
            if rule_effects[i] != RuleEffects::default() {
                rule.body = Expression::RuleEffects {
                    child: Box::new(rule.body.clone()),
                    effects: rule_effects[i].clone(),
                };
            }
            if let Some(name) = &self.comparisons[i] {
                rule.body = Expression::CaptureEquality {
                    child: Box::new(rule.body.clone()),
                    name: name.clone(),
                };
            }
            if let Some((mode, sync_tokens)) = &self.recoveries[i] {
                let (mode, tokens) = self.lower_recovery(*mode, sync_tokens, &rule.name);
                rule.body = Expression::Recovery {
                    child: Box::new(rule.body.clone()),
                    mode,
                    tokens,
                    message: "syntax error: skipped to sync point".into(),
                };
            }
        }
        for (i, rule) in rules.iter_mut().enumerate() {
            for annotation in &self.grammar.rules[i].annotations {
                if let AnnotationKind::NamePredicate {
                    snapshot,
                    version,
                    name,
                    kind,
                } = &annotation.kind
                {
                    rule.body = Expression::NamePredicate {
                        child: Box::new(rule.body.clone()),
                        snapshot: snapshot.clone(),
                        version: version.clone(),
                        capture: name.clone(),
                        kind: kind.clone(),
                    };
                }
            }
        }
        if !name_versions.is_empty() {
            rules[root].body = Expression::NameResolutionScope {
                child: Box::new(rules[root].body.clone()),
                requirements: name_versions,
            };
        }
        for (i, rule) in rules.iter_mut().enumerate() {
            if let Some(name) = crate::semantic_predicates::annotation(&self.grammar.rules[i]) {
                rule.body = Expression::SemanticPredicate {
                    child: Box::new(rule.body.clone()),
                    name: name.to_owned(),
                };
            }
        }
        if crate::semantic_predicates::enabled(self.grammar) {
            rules[root].body = Expression::SemanticPredicateScope {
                child: Box::new(rules[root].body.clone()),
                requirements: crate::semantic_predicates::requirements(self.grammar),
            };
        }
        let ir = GrammarIr {
            rules,
            root,
            java_whitespace: whitespace,
        };
        crate::common_fields::emit(self.grammar, &ir)?;
        Ok(ir)
    }

    fn check_parser_names(&self) -> Result<()> {
        // Match the shared frontend's Java-name collision guard, including short token bindings.
        let rule_classes: HashSet<_> = self
            .grammar
            .rules
            .iter()
            .map(|rule| format!("{}Parser", rule.name))
            .collect();
        let mut token_classes = HashMap::new();
        for token in &self.grammar.tokens {
            let class = match &token.kind {
                TokenKind::Simple { parser_class } if !parser_class.contains('.') => {
                    Some(parser_class.clone())
                }
                TokenKind::Simple { .. }
                | TokenKind::Adapter { .. }
                | TokenKind::Until { .. }
                | TokenKind::Negation { .. }
                | TokenKind::CharRange { .. } => Some(parser_class_name(&token.name)),
                _ => None,
            };
            if let Some(name) = &class {
                let adapter = matches!(token.kind, TokenKind::Adapter { .. });
                // UNTIL is emitted inline, so it does not introduce or reference this class.
                let previous = if matches!(token.kind, TokenKind::Until { .. }) {
                    None
                } else {
                    token_classes.insert(name.clone(), adapter)
                };
                if let Some(previous_adapter) = previous {
                    if adapter || previous_adapter {
                        return Err(format!(
                            "token/adapter parser name collision for {}",
                            token.name
                        ));
                    }
                }
            }
            if class
                .as_ref()
                .is_some_and(|name| rule_classes.contains(name))
            {
                return Err(format!(
                    "rule/token parser name collision for {}",
                    token.name
                ));
            }
        }
        Ok(())
    }

    fn type_constraints(
        &self,
        index: usize,
        captures: &HashMap<String, Shape>,
    ) -> Result<Vec<TypeConstraint>> {
        let rule = &self.grammar.rules[index];
        let mut usages = Vec::new();
        collect_typeof(&rule.body, &mut usages)?;
        if !usages.is_empty() && (self.skips[index] || !self.enums[index].is_empty()) {
            return Err("E-TYPEOF-MAPPING: @typeof requires a non-skipped @mapping rule".into());
        }
        let nested_sites = if crate::nested_captures::enabled(rule) {
            Some(crate::nested_captures::sites(rule)?)
        } else {
            None
        };
        let field = |name: &str| -> Result<Field> {
            if let Some(sites) = &nested_sites {
                let _element = sites
                    .get(name)
                    .ok_or_else(|| format!("E-TYPEOF-UNKNOWN-CAPTURE: {name}"))?;
                return Ok(Field {
                    name: name.to_owned(),
                    kind: crate::nested_captures::field(self.grammar, rule, name)?,
                    cardinality: Cardinality::One,
                });
            }
            let shape = captures
                .get(name)
                .ok_or_else(|| format!("E-TYPEOF-UNKNOWN-CAPTURE: {name}"))?;
            Ok(Field {
                name: name.to_owned(),
                kind: shape.kind.clone(),
                cardinality: shape.cardinality,
            })
        };
        usages
            .into_iter()
            .map(|(own, reference)| {
                Ok(TypeConstraint {
                    capture: field(&own)?,
                    reference: field(&reference)?,
                })
            })
            .collect()
    }

    fn body(&self, body: &ast::RuleBody) -> Result<Expression> {
        if body.alternatives.is_empty() {
            return Err("empty choice".into());
        }
        let mixed_nested = self.nested_rule
            && crate::nested_captures::mixed(self.grammar, body, self.nested_captured.get());
        let mut alternatives = Vec::new();
        for sequence in &body.alternatives {
            if sequence.elements.is_empty() {
                return Err("empty sequence".into());
            }
            let mut elements = Vec::new();
            for element in &sequence.elements {
                elements.push(match &element.capture {
                    Some(name) => self.captured_element(name, &element.element)?,
                    None => self.atomic(&element.element)?,
                });
            }
            alternatives.push(self.body_alternative(
                sequence,
                elements,
                body.alternatives.len() > 1,
                mixed_nested,
            )?);
        }
        Ok(if alternatives.len() == 1 {
            alternatives.remove(0)
        } else {
            Expression::Choice(alternatives)
        })
    }

    /// A captured element of a body. Kept out of the recursive `body` frame (#1205).
    #[inline(never)]
    fn captured_element(&self, name: &str, atom: &ast::AtomicElement) -> Result<Expression> {
        if self.nested_rule {
            // Nested captures lower transparent aliases as their single body element.
            let expanded = crate::nested_captures::expand_aliases(self.grammar, atom);
            Ok(Expression::Capture {
                name: name.to_string(),
                expression: Box::new(crate::nested_captures::boundary(
                    self.captured(&expanded, true)?,
                    None,
                    crate::nested_captures::reads_trivia(self.grammar),
                )),
            })
        } else {
            capture(name, self.atomic(atom)?)
        }
    }

    /// One lowered alternative of a body. Kept out of the recursive `body` frame (#1205).
    #[inline(never)]
    fn body_alternative(
        &self,
        sequence: &ast::Sequence,
        mut elements: Vec<Expression>,
        several: bool,
        mixed_nested: bool,
    ) -> Result<Expression> {
        let mut value = if several && elements.len() == 1 {
            elements.remove(0)
        } else {
            Expression::Sequence(elements)
        };
        if mixed_nested {
            let kind = if let [element] = sequence.elements.as_slice() {
                crate::nested_captures::shape(self.grammar, &element.element, 0)?
            } else {
                Kind::Text
            };
            value = match kind {
                Kind::Text => Expression::TextValue(Box::new(value)),
                Kind::Integer => Expression::ValueBoundary(Box::new(value)),
                Kind::Nested { leaf, .. } => crate::nested_captures::boundary(
                    value,
                    Some(&leaf),
                    crate::nested_captures::reads_trivia(self.grammar),
                ),
                _ => value,
            };
        }
        Ok(value)
    }

    fn captured(&self, atom: &ast::AtomicElement, inside: bool) -> Result<Expression> {
        let outer = self.nested_captured.replace(inside);
        let result = self.atomic(atom);
        self.nested_captured.set(outer);
        result
    }

    fn atomic(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        // A group adds no IR wrapper. Keep it out of the large enum-construction
        // frame below: `( ... )?` / `( ... )*` otherwise retain that frame twice
        // per source level and overflow before structural validation (#805).
        if let ElementKind::Group(body) = &atom.kind {
            self.body(body)
        } else {
            self.atomic_inner(atom)
        }
    }

    // Every source nesting level holds this frame. On a debug build each arm's temporary
    // `Expression` takes its own slot, so the arms are separate non-inline functions and
    // only the taken one stays on the stack while the child is lowered (#1205).
    #[inline(never)]
    fn atomic_inner(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        match &atom.kind {
            ElementKind::Terminal(_)
            | ElementKind::RuleRef { .. }
            | ElementKind::Replay { .. }
            | ElementKind::Error(_) => self.atomic_leaf(atom),
            ElementKind::OwnedCapture { .. }
            | ElementKind::CaptureScope(_)
            | ElementKind::Commit { .. }
            | ElementKind::Label { .. }
            | ElementKind::Optional(_)
            | ElementKind::Repeat(_) => self.atomic_wrapped(atom),
            ElementKind::Catch { .. } => self.atomic_catch(atom),
            ElementKind::Group(body) => self.body(body),
            ElementKind::OneOrMore(_) | ElementKind::BoundedRepeat { .. } => {
                self.atomic_repeated(atom)
            }
            ElementKind::Separated { .. } => self.atomic_separated(atom),
        }
    }

    #[inline(never)]
    fn atomic_leaf(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        Ok(match &atom.kind {
            ElementKind::Terminal(text) => {
                let lexical = lexical_literals(self.grammar);
                match text {
                    unlaxer_ubnf::SourceText::Scalar(text) if text.is_empty() && !lexical => {
                        // Java WordParser("") never matches; lexical empty literals do.
                        Expression::EmptyWordToken
                    }
                    unlaxer_ubnf::SourceText::Scalar(text) if !text.is_empty() && lexical => {
                        Expression::LexicalLiteral(text.to_string())
                    }
                    unlaxer_ubnf::SourceText::Scalar(text) => Expression::Literal(text.to_string()),
                    unlaxer_ubnf::SourceText::Units(units) => Expression::Utf16Literal {
                        units: units.clone(),
                        lexical,
                    },
                }
            }
            ElementKind::RuleRef { namespace, name } => {
                if namespace.is_some() {
                    return Err("unsupported qualified rule reference".into());
                }
                if let Some(token) = self.tokens.get(name) {
                    token.clone()
                } else {
                    Expression::Reference(
                        *self
                            .ids
                            .get(name)
                            .ok_or_else(|| format!("unknown reference {name}"))?,
                    )
                }
            }
            ElementKind::Replay { name } => Expression::Replay(name.clone()),
            ElementKind::Error(message) => Expression::ErrorExpected(message.clone()),
            _ => unreachable!("leaf lowered by kind"),
        })
    }

    /// The wrappers around one body; the child is lowered before the wrapper is built.
    #[inline(never)]
    fn atomic_wrapped(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        let (body, only_reference) = match &atom.kind {
            ElementKind::OwnedCapture { body, .. }
            | ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Repeat(body) => (body, true),
            ElementKind::Optional(body) => (body, false),
            _ => unreachable!("wrapper lowered by kind"),
        };
        let child = Box::new(self.single_body(body, only_reference)?);
        let child = self.delimit_token(atom, child);
        Ok(match &atom.kind {
            ElementKind::OwnedCapture { name, .. } => Expression::OwnedCapture {
                name: name.clone(),
                child,
            },
            ElementKind::CaptureScope(_) => Expression::CaptureScope(child),
            ElementKind::Commit { message, .. } => Expression::Commit {
                child,
                message: message.clone(),
            },
            ElementKind::Label { label, .. } => Expression::Label {
                label: label.clone(),
                child,
            },
            ElementKind::Optional(_) => Expression::OptionalExpr(child),
            ElementKind::Repeat(_) => Expression::Repeat {
                child,
                min: 0,
                max: None,
            },
            _ => unreachable!("wrapper lowered by kind"),
        })
    }

    /// The items of `{ T }` read the trivia of this rule when `T` is one token (#1211). Kept out of
    /// the recursive `atomic_wrapped` frame (#1205).
    #[inline(never)]
    fn delimit_token(&self, atom: &ast::AtomicElement, child: Box<Expression>) -> Box<Expression> {
        let ElementKind::Repeat(body) = &atom.kind else {
            return child;
        };
        match body.alternatives.as_slice() {
            [sequence]
                if sequence.elements.len() == 1
                    && self.repeats_token(&sequence.elements[0].element) =>
            {
                Box::new(Expression::Delimited(child))
            }
            _ => child,
        }
    }

    #[inline(never)]
    fn atomic_catch(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        let ElementKind::Catch { choice, operands } = &atom.kind else {
            unreachable!("catch lowered by kind")
        };
        let child = Box::new(self.single_body(&operands.body(choice), true)?);
        let alternative = Box::new(self.single_body(&operands.alternative(choice), true)?);
        Ok(Expression::CatchLabels {
            child,
            alternative,
            labels: operands.labels.clone(),
        })
    }

    #[inline(never)]
    fn atomic_repeated(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        let element = match &atom.kind {
            ElementKind::OneOrMore(element) | ElementKind::BoundedRepeat { element, .. } => element,
            _ => unreachable!("repeat lowered by kind"),
        };
        let child = Box::new(self.repeated_atom(element)?);
        Ok(match &atom.kind {
            ElementKind::BoundedRepeat { min, max, .. } => Expression::Repeat {
                child,
                min: *min as usize,
                max: max
                    .filter(|value| *value != i32::MAX as u32)
                    .map(|value| value as usize),
            },
            _ => Expression::Repeat {
                child,
                min: 1,
                max: None,
            },
        })
    }

    #[inline(never)]
    fn atomic_separated(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        let ElementKind::Separated { element, separator } = &atom.kind else {
            unreachable!("separated lowered by kind")
        };
        let child = Box::new(self.atomic(element)?);
        let separator = Box::new(self.captured(separator, false)?);
        Ok(Expression::Separated { child, separator })
    }

    fn single_body(&self, body: &ast::RuleBody, only_reference: bool) -> Result<Expression> {
        let lowered = self.body(body)?;
        if let Expression::Sequence(elements) = &lowered {
            if elements.len() == 1 {
                let child = &elements[0];
                let bare = if let Expression::Capture { expression, .. } = child {
                    expression.as_ref()
                } else {
                    child
                };
                if matches!(
                    body.alternatives[0].elements[0].element.kind,
                    ElementKind::RuleRef { .. }
                ) || (!only_reference
                    && matches!(
                        bare,
                        Expression::Literal(_)
                            | Expression::LexicalLiteral(_)
                            | Expression::EmptyWordToken
                    ))
                {
                    return Ok(child.clone());
                }
            }
        }
        Ok(lowered)
    }

    fn repeated_atom(&self, atom: &ast::AtomicElement) -> Result<Expression> {
        let child = self.atomic(atom)?;
        Ok(repeated_child(atom, child, self.repeats_token(atom)))
    }

    /// Whether repeated `atom` is one token whose items need the trivia of this rule (#1211).
    fn repeats_token(&self, atom: &ast::AtomicElement) -> bool {
        self.rule_trivia
            && matches!(&atom.kind, ElementKind::RuleRef { name, .. }
                if self.grammar.tokens.iter().any(|token| token.name == *name))
    }

    fn is_nullable(&self, expression: &Expression) -> bool {
        match expression {
            Expression::CatchLabels { .. } => self.is_nullable(&catch_choice(expression)),
            Expression::LexicalToken { expression, .. } => expression.nullable(),
            Expression::Literal(text) => text.is_empty(),
            Expression::Replay(_)
            | Expression::EmptyToken
            | Expression::EmptyLiteralToken
            | Expression::EofToken
            // Layout markers may consume nothing when a delimiter already skipped the line break.
            | Expression::IndentationToken(_)
            | Expression::LookaheadToken { .. }
            | Expression::UntilToken(_)
            | Expression::CustomToken(_)
            | Expression::OptionalExpr(_) => true,
            Expression::Reference(rule) => self.nullable.contains(rule),
            Expression::OwnedCapture {
                child: expression, ..
            }
            | Expression::CaptureScope(expression)
            | Expression::Commit {
                child: expression, ..
            }
            | Expression::Label {
                child: expression, ..
            }
            | Expression::Capture { expression, .. }
            | Expression::CaptureBoundary {
                child: expression, ..
            }
            | Expression::Delimited(expression)
            | Expression::IndentationScope(expression)
            | Expression::CaptureEquality {
                child: expression, ..
            } => self.is_nullable(expression),
            Expression::Sequence(elements) => elements.iter().all(|e| self.is_nullable(e)),
            Expression::Choice(elements) => elements.iter().any(|e| self.is_nullable(e)),
            Expression::Repeat { child, min, .. } => *min == 0 || self.is_nullable(child),
            Expression::Separated { child, .. } => self.is_nullable(child),
            _ => false,
        }
    }

    fn check_repetition(&self, expression: &Expression) -> Result<()> {
        // Generated repeats use JavaRepeat's successful no-progress termination.
        // Source left-recursion and lexical nullability are validated independently.
        if let Expression::Separated { separator, .. } = expression {
            if self.shape(separator, &mut HashSet::new())?.kind != Kind::Text {
                return Err("mapped separator".into());
            }
        }
        for child in children(expression) {
            self.check_repetition(child)?;
        }
        Ok(())
    }

    fn check_left_recursion(
        &self,
        rule: usize,
        visiting: &mut HashSet<usize>,
        done: &mut HashSet<usize>,
    ) -> Result<()> {
        if done.contains(&rule) {
            return Ok(());
        }
        if !visiting.insert(rule) {
            return Err(format!(
                "E-LEFT-RECURSION: left recursion at {}",
                self.grammar.rules[rule].name
            ));
        }
        if visiting.len() > 256 {
            return Err("rule analysis depth exceeds 256".into());
        }
        // Ordered so the reported rule does not depend on hash iteration order; Java visits in this order too.
        let mut leading = BTreeSet::new();
        self.leading_rules(&self.bodies[rule], &mut leading);
        for child in leading {
            self.check_left_recursion(child, visiting, done)?;
        }
        visiting.remove(&rule);
        done.insert(rule);
        Ok(())
    }

    fn leading_rules(&self, expression: &Expression, result: &mut BTreeSet<usize>) {
        match expression {
            Expression::Repeat { max: Some(0), .. } => {}
            Expression::Reference(rule) => {
                result.insert(*rule);
            }
            Expression::Sequence(elements) => {
                for element in elements {
                    self.leading_rules(element, result);
                    if !self.is_nullable(element) {
                        break;
                    }
                }
            }
            Expression::Separated { child, separator } => {
                self.leading_rules(child, result);
                if self.is_nullable(child) {
                    self.leading_rules(separator, result);
                }
            }
            _ => {
                for child in children(expression) {
                    self.leading_rules(child, result);
                }
            }
        }
    }

    fn root_projection_reaches_skip(
        &self,
        rule: usize,
        visiting: &mut HashSet<usize>,
    ) -> Result<bool> {
        if self.skips[rule] || (self.mappings[rule].is_none() && self.comparisons[rule].is_some()) {
            return Ok(true);
        }
        if self.mappings[rule].is_some() || !visiting.insert(rule) {
            return Ok(false);
        }
        self.expression_reaches_skip(&self.bodies[rule], visiting)
    }

    fn expression_reaches_skip(
        &self,
        expression: &Expression,
        visiting: &mut HashSet<usize>,
    ) -> Result<bool> {
        let _depth = self.enter_analysis()?;
        match expression {
            Expression::Reference(rule) => self.root_projection_reaches_skip(*rule, visiting),
            _ => {
                for child in children(expression) {
                    if self.expression_reaches_skip(child, visiting)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
        }
    }

    fn shape(&self, expression: &Expression, visiting: &mut HashSet<usize>) -> Result<Shape> {
        self.shape_projected(expression, visiting, false)
    }

    fn rule_shape_projected(
        &self,
        rule: usize,
        visiting: &mut HashSet<usize>,
        enum_nodes: bool,
    ) -> Result<Shape> {
        let _depth = self.enter_analysis()?;
        if self.skips[rule] {
            return Ok(text_shape());
        }
        if !self.enums[rule].is_empty() {
            return Ok(Shape {
                kind: if enum_nodes {
                    Kind::Node
                } else {
                    Kind::Enum(self.grammar.rules[rule].name.clone())
                },
                cardinality: Cardinality::One,
            });
        }
        if self.mappings[rule].is_some() {
            return Ok(Shape {
                kind: Kind::Node,
                cardinality: Cardinality::One,
            });
        }
        if !visiting.insert(rule) {
            let cache = &self.recursive_shapes[usize::from(enum_nodes)];
            if cache.get().is_none() {
                // The fixed point is solved once for every rule, not as a nested part of
                // the caller's analysis, so it starts from a fresh structural depth (#740).
                let outer = self.analysis_depth.replace(0);
                let solved = self.recursive_shapes(enum_nodes);
                self.analysis_depth.set(outer);
                let _ = cache.set(solved?);
            }
            return Ok(cache.get().expect("shape cache initialized")[rule].clone());
        }
        if visiting.len() > 256 {
            return Err("rule shape depth exceeds 256".into());
        }
        let shape = self.shape_projected(&self.bodies[rule], visiting, enum_nodes)?;
        visiting.remove(&rule);
        Ok(shape)
    }

    // Solve rule references as a finite graph. None is an as-yet unknown finite
    // derivation, not a text alternative: using Text as a cycle seed widens
    // otherwise pure node/enum aliases incorrectly.
    // AST 版は preferred_plan.rs の recursive_shapes / fixed_body / fixed_atom を参照。
    fn recursive_shapes(&self, enum_nodes: bool) -> Result<Vec<Shape>> {
        let terminal = |rule: usize| -> Option<Shape> {
            if self.skips[rule] {
                return Some(text_shape());
            }
            if !self.enums[rule].is_empty() {
                return Some(Shape {
                    kind: if enum_nodes {
                        Kind::Node
                    } else {
                        Kind::Enum(self.grammar.rules[rule].name.clone())
                    },
                    cardinality: Cardinality::One,
                });
            }
            self.mappings[rule].as_ref().map(|_| Shape {
                kind: Kind::Node,
                cardinality: Cardinality::One,
            })
        };
        let mut current: Vec<_> = (0..self.bodies.len())
            .map(|r| {
                terminal(r)
                    .map(FixedShape::Value)
                    .unwrap_or(FixedShape::Unknown)
            })
            .collect();
        let mut work = 0;
        for _ in 0..4 * self.bodies.len() + 4 {
            let mut next = current.clone();
            for (rule, body) in self.bodies.iter().enumerate() {
                if terminal(rule).is_some() {
                    continue;
                }
                next[rule] = self.fixed_shape(body, &current, &mut work)?;
            }
            if next == current {
                return Ok(next
                    .into_iter()
                    .map(|shape| {
                        if let FixedShape::Value(value) = shape {
                            value
                        } else {
                            text_shape()
                        }
                    })
                    .collect());
            }
            current = next;
        }
        Err("E-RECURSIVE-SHAPE: transparent shape analysis did not converge".into())
    }

    fn fixed_shape(
        &self,
        expression: &Expression,
        state: &[FixedShape],
        work: &mut usize,
    ) -> Result<FixedShape> {
        *work += 1;
        if *work > 1_000_000 {
            return Err("E-RECURSIVE-SHAPE: analysis work exceeds 1000000".into());
        }
        let _depth = self.enter_analysis()?;
        match expression {
            Expression::CatchLabels { .. } => {
                self.fixed_shape(&catch_choice(expression), state, work)
            }
            Expression::CaptureBoundary {
                kind: unlaxer_codegen::BoundaryKind::Separator,
                ..
            } => Ok(FixedShape::Value(text_shape())),
            Expression::Reference(rule) => Ok(state[*rule].clone()),
            Expression::OwnedCapture {
                child: expression, ..
            }
            | Expression::CaptureScope(expression)
            | Expression::Commit {
                child: expression, ..
            }
            | Expression::Label {
                child: expression, ..
            }
            | Expression::Capture { expression, .. }
            | Expression::CaptureBoundary {
                child: expression, ..
            }
            | Expression::Delimited(expression)
            | Expression::CaptureEquality {
                child: expression, ..
            } => self.fixed_shape(expression, state, work),
            Expression::OptionalExpr(child) => Ok(self
                .fixed_shape(child, state, work)?
                .wrap(Cardinality::Optional, true)),
            Expression::Repeat { child, min, .. } => Ok(self
                .fixed_shape(child, state, work)?
                .wrap(Cardinality::Many, *min == 0)),
            Expression::Separated { child, separator } => {
                if matches!(self.fixed_shape(separator, state, work)?, FixedShape::Value(s) if s.kind != Kind::Text)
                {
                    return Err("mapped separator".into());
                }
                Ok(self
                    .fixed_shape(child, state, work)?
                    .wrap(Cardinality::Many, false))
            }
            Expression::Sequence(elements) => {
                let mut result = FixedShape::Empty;
                let mut text = false;
                for element in elements {
                    let shape = self.fixed_shape(element, state, work)?;
                    if matches!(&shape, FixedShape::Value(s) if s.kind == Kind::Text) {
                        text = true;
                        continue;
                    }
                    result = result.join(shape, true)?;
                }
                Ok(if text && result == FixedShape::Empty {
                    FixedShape::Value(text_shape())
                } else {
                    result
                })
            }
            Expression::Choice(elements)
            | Expression::PredictiveChoice {
                alternatives: elements,
                ..
            } => {
                let mut result = FixedShape::Unknown;
                for element in elements {
                    result = result.join(self.fixed_shape(element, state, work)?, false)?;
                }
                Ok(result)
            }
            _ => Ok(FixedShape::Value(text_shape())),
        }
    }

    // Each nesting level holds this frame; the arms with `Shape` temporaries are separate
    // non-inline functions so that only the taken one stays on a debug stack (#1205).
    fn shape_projected(
        &self,
        expression: &Expression,
        visiting: &mut HashSet<usize>,
        enum_nodes: bool,
    ) -> Result<Shape> {
        let _depth = self.enter_analysis()?;
        match expression {
            Expression::CatchLabels { .. } => {
                self.catch_shape_projected(expression, visiting, enum_nodes)
            }
            Expression::CaptureBoundary {
                kind: unlaxer_codegen::BoundaryKind::Separator,
                ..
            } => Ok(text_shape()),
            Expression::Reference(rule) => self.rule_shape_projected(*rule, visiting, enum_nodes),
            Expression::OwnedCapture {
                child: expression, ..
            }
            | Expression::CaptureScope(expression)
            | Expression::Commit {
                child: expression, ..
            }
            | Expression::Label {
                child: expression, ..
            }
            | Expression::Capture { expression, .. }
            | Expression::CaptureBoundary {
                child: expression, ..
            }
            | Expression::Delimited(expression)
            | Expression::CaptureEquality {
                child: expression, ..
            } => self.shape_projected(expression, visiting, enum_nodes),
            Expression::OptionalExpr(_)
            | Expression::Repeat { .. }
            | Expression::Separated { .. } => {
                self.collection_shape_projected(expression, visiting, enum_nodes)
            }
            Expression::Sequence(elements) => {
                self.sequence_shape_projected(elements, visiting, enum_nodes)
            }
            Expression::Choice(alternatives)
            | Expression::PredictiveChoice { alternatives, .. } => {
                self.choice_shape_projected(alternatives, visiting, enum_nodes)
            }
            _ => Ok(text_shape()),
        }
    }

    #[inline(never)]
    fn catch_shape_projected(
        &self,
        expression: &Expression,
        visiting: &mut HashSet<usize>,
        enum_nodes: bool,
    ) -> Result<Shape> {
        self.shape_projected(&catch_choice(expression), visiting, enum_nodes)
    }

    #[inline(never)]
    fn collection_shape_projected(
        &self,
        expression: &Expression,
        visiting: &mut HashSet<usize>,
        enum_nodes: bool,
    ) -> Result<Shape> {
        let (child, cardinality) = match expression {
            Expression::OptionalExpr(child) => (child, Cardinality::Optional),
            Expression::Repeat { child, .. } => (child, Cardinality::Many),
            Expression::Separated { child, separator } => {
                if self.shape_projected(separator, visiting, enum_nodes)?.kind != Kind::Text {
                    return Err("mapped separator".into());
                }
                (child, Cardinality::Many)
            }
            _ => unreachable!("collection shaped by variant"),
        };
        Ok(wrap_node(
            self.shape_projected(child, visiting, enum_nodes)?,
            cardinality,
        ))
    }

    #[inline(never)]
    fn sequence_shape_projected(
        &self,
        elements: &[Expression],
        visiting: &mut HashSet<usize>,
        enum_nodes: bool,
    ) -> Result<Shape> {
        let mut nodes = Vec::new();
        for element in elements {
            let shape = self.shape_projected(element, visiting, enum_nodes)?;
            if shape.kind != Kind::Text {
                nodes.push(shape);
            }
        }
        Ok(match nodes.len() {
            0 => text_shape(),
            1 => nodes[0].clone(),
            _ => Shape {
                kind: nodes
                    .iter()
                    .map(|s| s.kind.clone())
                    .reduce(join_kind)
                    .expect("nonempty nodes"),
                cardinality: Cardinality::Many,
            },
        })
    }

    #[inline(never)]
    fn choice_shape_projected(
        &self,
        alternatives: &[Expression],
        visiting: &mut HashSet<usize>,
        enum_nodes: bool,
    ) -> Result<Shape> {
        let mut result = self.shape_projected(&alternatives[0], visiting, enum_nodes)?;
        for element in &alternatives[1..] {
            result = merge(
                result,
                self.shape_projected(element, visiting, enum_nodes)?,
                false,
            )?;
        }
        Ok(result)
    }

    /// Preserve a helper's scalar semantic value, but never collapse its collection.
    /// Container children use the same boundary so inline repeated groups retain
    /// their own delimiters even when an outer capture collects many values.
    fn project_helper_value(&self, expression: &Expression) -> Result<Expression> {
        let projected = self.project_text_values(expression, None)?;
        let shape = self.shape(expression, &mut HashSet::new())?;
        Ok(
            if shape.kind == Kind::Value && shape.cardinality != Cardinality::Many {
                Expression::ValueBoundary(Box::new(projected))
            } else {
                projected
            },
        )
    }

    /// Compute a conservative FIRST predicate. Any nullable, recursive, or
    /// otherwise uncertain path disables pruning for that alternative.
    fn first_predictor(
        &self,
        expression: &Expression,
        visiting: &mut HashSet<usize>,
        cache: &mut HashMap<usize, Predictor>,
    ) -> Predictor {
        if self.is_nullable(expression) {
            return Predictor::Any;
        }
        match expression {
            Expression::Literal(value) | Expression::LexicalLiteral(value) if !value.is_empty() => {
                Predictor::Literal(value.clone())
            }
            Expression::NumberToken => Predictor::Number,
            Expression::IdentifierToken => Predictor::Identifier,
            Expression::QuotedToken(quote) => Predictor::Quoted(*quote),
            Expression::Reference(rule) => {
                if self.recoveries[*rule].is_some()
                    || self.nullable.contains(rule)
                    || !visiting.insert(*rule)
                {
                    return Predictor::Any;
                }
                if let Some(cached) = cache.get(rule) {
                    visiting.remove(rule);
                    return cached.clone();
                }
                let result = self.first_predictor(&self.bodies[*rule], visiting, cache);
                visiting.remove(rule);
                cache.insert(*rule, result.clone());
                result
            }
            Expression::Sequence(elements) => {
                let Some(first) = elements.first() else {
                    return Predictor::Any;
                };
                if self.is_nullable(first) {
                    Predictor::Any
                } else {
                    self.first_predictor(first, visiting, cache)
                }
            }
            Expression::Choice(alternatives)
            | Expression::LongestChoice(alternatives)
            | Expression::UniqueLongestChoice(alternatives) => {
                let mut values = Vec::new();
                for alternative in alternatives {
                    let predictor = self.first_predictor(alternative, visiting, cache);
                    if !append_predictor_atoms(&mut values, predictor) {
                        return Predictor::Any;
                    }
                }
                match values.len() {
                    0 => Predictor::Any,
                    1 => values.pop().expect("one predictor"),
                    _ => Predictor::OneOf(values),
                }
            }
            Expression::OwnedCapture {
                child: expression, ..
            }
            | Expression::CaptureScope(expression)
            | Expression::Capture { expression, .. }
            | Expression::CaptureBoundary {
                child: expression, ..
            }
            | Expression::TextValue(expression)
            | Expression::ValueBoundary(expression)
            | Expression::Delimited(expression)
            | Expression::RuleEffects {
                child: expression, ..
            }
            | Expression::CaptureEquality {
                child: expression, ..
            } => self.first_predictor(expression, visiting, cache),
            Expression::Repeat { child, min, .. } if *min > 0 => {
                self.first_predictor(child, visiting, cache)
            }
            Expression::Separated { child, .. } => self.first_predictor(child, visiting, cache),
            _ => Predictor::Any,
        }
    }

    /// Preserve each lexical alternative as a CST node before a value mapper visits it.
    /// The original bodies remain untouched for shape analysis (including recursive references).
    // Each nesting level of a helper or mapped body holds this frame. On a debug build every
    // temporary `Expression` of every arm takes its own slot (about 12 KiB in one frame on
    // rustc 1.100), so the arms are separate non-inline functions and only the taken one
    // stays on the stack while its child is projected (#1205).
    fn project_text_values(
        &self,
        expression: &Expression,
        mapping: Option<&Mapping>,
    ) -> Result<Expression> {
        let _depth = self.enter_analysis()?;
        match expression {
            Expression::OwnedCapture { .. }
            | Expression::CaptureScope(_)
            | Expression::Commit { .. }
            | Expression::Label { .. }
            | Expression::Delimited(_)
            | Expression::CaptureEquality { .. } => {
                self.project_wrapper_values(expression, mapping)
            }
            Expression::CatchLabels { .. } => self.project_catch_values(expression, mapping),
            Expression::Choice(_)
            | Expression::LongestChoice(_)
            | Expression::UniqueLongestChoice(_)
            | Expression::PredictiveChoice { .. } => {
                self.project_choice_values(expression, mapping)
            }
            Expression::Capture { .. } => self.project_capture_values(expression, mapping),
            Expression::Sequence(elements) => self.project_sequence_values(elements, mapping),
            Expression::OptionalExpr(_)
            | Expression::Repeat { .. }
            | Expression::Separated { .. } => self.project_collection_values(expression, mapping),
            _ => Ok(expression.clone()),
        }
    }

    #[inline(never)]
    fn project_wrapper_values(
        &self,
        expression: &Expression,
        mapping: Option<&Mapping>,
    ) -> Result<Expression> {
        let child = match expression {
            Expression::OwnedCapture { child, .. }
            | Expression::CaptureScope(child)
            | Expression::Commit { child, .. }
            | Expression::Label { child, .. }
            | Expression::Delimited(child)
            | Expression::CaptureEquality { child, .. } => child,
            _ => unreachable!("wrapper projected by variant"),
        };
        let child = Box::new(self.project_text_values(child, mapping)?);
        Ok(rewrap(expression, child))
    }

    #[inline(never)]
    fn project_catch_values(
        &self,
        expression: &Expression,
        mapping: Option<&Mapping>,
    ) -> Result<Expression> {
        let Expression::CatchLabels {
            child,
            alternative,
            labels,
        } = expression
        else {
            unreachable!("catch projected by variant")
        };
        let child = Box::new(self.project_text_values(child, mapping)?);
        let alternative = Box::new(self.project_text_values(alternative, mapping)?);
        Ok(Expression::CatchLabels {
            child,
            alternative,
            labels: labels.clone(),
        })
    }

    #[inline(never)]
    fn project_choice_values(
        &self,
        expression: &Expression,
        mapping: Option<&Mapping>,
    ) -> Result<Expression> {
        let alternatives = match expression {
            Expression::Choice(alternatives)
            | Expression::LongestChoice(alternatives)
            | Expression::UniqueLongestChoice(alternatives)
            | Expression::PredictiveChoice { alternatives, .. } => alternatives,
            _ => unreachable!("choice projected by variant"),
        };
        let mixed = self.choice_has_value_shape(expression)?;
        let mut projected = Vec::with_capacity(alternatives.len());
        for alternative in alternatives {
            projected.push(self.project_alternative_values(alternative, mapping, mixed)?);
        }
        Ok(match expression {
            Expression::Choice(_) => Expression::Choice(projected),
            Expression::LongestChoice(_) => Expression::LongestChoice(projected),
            Expression::UniqueLongestChoice(_) => Expression::UniqueLongestChoice(projected),
            Expression::PredictiveChoice { predictors, .. } => Expression::PredictiveChoice {
                alternatives: projected,
                predictors: predictors.clone(),
            },
            _ => unreachable!("choice projected by variant"),
        })
    }

    /// Whether the choice, as an ordinary choice, has a value shape.
    #[inline(never)]
    fn choice_has_value_shape(&self, expression: &Expression) -> Result<bool> {
        let shape = match expression {
            Expression::Choice(_) => self.shape(expression, &mut HashSet::new())?,
            Expression::LongestChoice(alternatives)
            | Expression::UniqueLongestChoice(alternatives)
            | Expression::PredictiveChoice { alternatives, .. } => self.shape(
                &Expression::Choice(alternatives.clone()),
                &mut HashSet::new(),
            )?,
            _ => unreachable!("choice projected by variant"),
        };
        Ok(shape.kind == Kind::Value)
    }

    #[inline(never)]
    fn project_alternative_values(
        &self,
        alternative: &Expression,
        mapping: Option<&Mapping>,
        mixed: bool,
    ) -> Result<Expression> {
        let projected = self.project_text_values(alternative, mapping)?;
        Ok(
            if mixed && self.shape(alternative, &mut HashSet::new())?.kind == Kind::Text {
                Expression::TextValue(Box::new(projected))
            } else {
                projected
            },
        )
    }

    #[inline(never)]
    fn project_capture_values(
        &self,
        expression: &Expression,
        mapping: Option<&Mapping>,
    ) -> Result<Expression> {
        let Expression::Capture {
            name,
            expression: child,
        } = expression
        else {
            unreachable!("capture projected by variant")
        };
        let projected = self.project_text_values(child, mapping)?;
        let is_value = mapping.is_some_and(|m| {
            m.fields
                .iter()
                .any(|f| f.name == *name && f.kind == Kind::Value)
        });
        let shape = self.shape(child, &mut HashSet::new())?;
        let projected = if is_value && shape.kind == Kind::Text {
            Expression::TextValue(Box::new(projected))
        } else if is_value && shape.kind == Kind::Value && shape.cardinality != Cardinality::Many {
            Expression::ValueBoundary(Box::new(projected))
        } else {
            projected
        };
        Ok(Expression::Capture {
            name: name.clone(),
            expression: Box::new(projected),
        })
    }

    // A plain loop: the iterator adapters of `collect::<Result<_>>` add about ten frames
    // per nesting level on a debug build (#1205).
    #[inline(never)]
    fn project_sequence_values(
        &self,
        elements: &[Expression],
        mapping: Option<&Mapping>,
    ) -> Result<Expression> {
        let mut projected = Vec::with_capacity(elements.len());
        for element in elements {
            projected.push(self.project_text_values(element, mapping)?);
        }
        Ok(Expression::Sequence(projected))
    }

    #[inline(never)]
    fn project_collection_values(
        &self,
        expression: &Expression,
        mapping: Option<&Mapping>,
    ) -> Result<Expression> {
        let child = match expression {
            Expression::OptionalExpr(child)
            | Expression::Repeat { child, .. }
            | Expression::Separated { child, .. } => child,
            _ => unreachable!("collection projected by variant"),
        };
        let child = Box::new(if mapping.is_none() {
            self.project_helper_value(child)?
        } else {
            self.project_text_values(child, mapping)?
        });
        Ok(match expression {
            Expression::OptionalExpr(_) => Expression::OptionalExpr(child),
            Expression::Repeat { min, max, .. } => Expression::Repeat {
                child,
                min: *min,
                max: *max,
            },
            Expression::Separated { separator, .. } => Expression::Separated {
                child,
                separator: Box::new(self.project_text_values(separator, mapping)?),
            },
            _ => unreachable!("collection projected by variant"),
        })
    }

    fn captures(&self, expression: &Expression) -> Result<HashMap<String, Shape>> {
        let _depth = self.enter_analysis()?;
        Ok(match expression {
            Expression::CatchLabels { .. } => self.captures(&catch_choice(expression))?,
            Expression::Capture { name, expression } => {
                let mut result = self.captures(expression)?;
                insert_capture(
                    &mut result,
                    name,
                    self.shape(expression, &mut HashSet::new())?,
                    true,
                )?;
                result
            }
            Expression::OptionalExpr(child) => {
                self.wrapped_captures(child, Cardinality::Optional)?
            }
            Expression::OwnedCapture { child, .. }
            | Expression::CaptureScope(child)
            | Expression::Commit { child, .. }
            | Expression::Label { child, .. }
            | Expression::Delimited(child)
            | Expression::CaptureBoundary { child, .. }
            | Expression::CaptureEquality { child, .. } => self.captures(child)?,
            Expression::Repeat { child, .. } => self.wrapped_captures(child, Cardinality::Many)?,
            Expression::Separated { child, separator } => {
                if !self.captures(separator)?.is_empty() {
                    return Err("captures in separator".into());
                }
                self.wrapped_captures(child, Cardinality::Many)?
            }
            Expression::Sequence(elements) => {
                let mut result = HashMap::new();
                for element in elements {
                    for (name, shape) in self.captures(element)? {
                        insert_capture(&mut result, &name, shape, true)?;
                    }
                }
                result
            }
            Expression::Choice(elements) => {
                let alternatives = elements
                    .iter()
                    .map(|e| self.captures(e))
                    .collect::<Result<Vec<_>>>()?;
                let mut result = HashMap::new();
                for alternative in &alternatives {
                    for (name, shape) in alternative {
                        insert_capture(&mut result, name, shape.clone(), false)?;
                    }
                }
                for (name, shape) in &mut result {
                    if alternatives
                        .iter()
                        .any(|alternative| !alternative.contains_key(name))
                    {
                        *shape = wrap(shape.clone(), Cardinality::Optional);
                    }
                }
                result
            }
            _ => HashMap::new(),
        })
    }

    fn wrapped_captures(
        &self,
        child: &Expression,
        cardinality: Cardinality,
    ) -> Result<HashMap<String, Shape>> {
        Ok(self
            .captures(child)?
            .into_iter()
            .map(|(name, shape)| (name, wrap(shape, cardinality)))
            .collect())
    }

    /// Keep the original vector schema; every CST node has zero or one recursive tail.
    fn lower_right_assoc(&self, rule: usize, mapping: Option<&Mapping>) -> Result<Expression> {
        let error = || {
            format!("@rightAssoc requires left {{ op Self }} with scalar base and params=[left, op, right] on {}", self.grammar.rules[rule].name)
        };
        // Normalization erases the difference between { tail } and (tail){0,}.
        // Java's right-associative parser rewrite accepts only the former syntax.
        let [declared] = self.grammar.rules[rule].body.alternatives.as_slice() else {
            return Err(error());
        };
        if declared.elements.len() != 2
            || !matches!(declared.elements[1].element.kind, ElementKind::Repeat(_))
        {
            return Err(error());
        }
        let Some(mapping) = mapping else {
            return Err(error());
        };
        if mapping
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            != ["left", "op", "right"]
        {
            return Err(error());
        }
        let Expression::Sequence(elements) = &self.bodies[rule] else {
            return Err(error());
        };
        let [left @ Expression::Capture {
            name: left_name,
            expression: base,
        }, Expression::Repeat {
            child,
            min: 0,
            max: None,
        }] = elements.as_slice()
        else {
            return Err(error());
        };
        let Expression::Sequence(tail) = child.as_ref() else {
            return Err(error());
        };
        let [op @ Expression::Capture {
            name: op_name,
            expression: operator,
        }, right @ Expression::Capture {
            name: right_name,
            expression: recursive,
        }] = tail.as_slice()
        else {
            return Err(error());
        };
        if left_name != "left"
            || op_name != "op"
            || right_name != "right"
            || recursive.as_ref() != &Expression::Reference(rule)
            || !self.captures(base)?.is_empty()
            || !self.captures(operator)?.is_empty()
            || mapping.fields[0].cardinality != Cardinality::One
            || mapping.fields[1]
                != (Field {
                    name: "op".into(),
                    kind: Kind::Text,
                    cardinality: Cardinality::Many,
                })
            || mapping.fields[2]
                != (Field {
                    name: "right".into(),
                    kind: if self.skips[rule] {
                        Kind::Text
                    } else {
                        Kind::Node
                    },
                    cardinality: Cardinality::Many,
                })
        {
            return Err(error());
        }
        Ok(Expression::Choice(vec![
            Expression::Sequence(vec![left.clone(), op.clone(), right.clone()]),
            left.clone(),
        ]))
    }

    fn check_assoc(&self, rule: usize, mapping: Option<&Mapping>) -> Result<()> {
        let error = || {
            format!("@leftAssoc requires left {{ op right }} with scalar operands and params=[left, op, right] on {}", self.grammar.rules[rule].name)
        };
        let Some(mapping) = mapping else {
            return Err(error());
        };
        if mapping
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            != ["left", "op", "right"]
        {
            return Err(error());
        }
        let elements = assoc_skeleton(&self.bodies[rule]);
        let [Expression::Capture {
            name: left_name,
            expression: left,
        }, Expression::Repeat {
            child,
            min: 0,
            max: None,
        }] = elements.as_slice()
        else {
            return Err(error());
        };
        let tail = assoc_skeleton(child);
        let [Expression::Capture {
            name: op_name,
            expression: op,
        }, Expression::Capture {
            name: right_name,
            expression: right,
        }] = tail.as_slice()
        else {
            return Err(error());
        };
        if left_name != "left"
            || op_name != "op"
            || right_name != "right"
            || !self.captures(left)?.is_empty()
            || !self.captures(op)?.is_empty()
            || !self.captures(right)?.is_empty()
            || mapping.fields[0].cardinality != Cardinality::One
            || mapping.fields[1]
                != (Field {
                    name: "op".into(),
                    kind: Kind::Text,
                    cardinality: Cardinality::Many,
                })
            || mapping.fields[2].cardinality != Cardinality::Many
            || mapping.fields[0].kind != mapping.fields[2].kind
            || self.shape(right, &mut HashSet::new())?.cardinality != Cardinality::One
        {
            return Err(error());
        }
        Ok(())
    }
}

/// Inspect the semantic skeleton without removing delimiters from the emitted body.
fn assoc_skeleton(expression: &Expression) -> Vec<&Expression> {
    match expression {
        Expression::Sequence(elements) => elements
            .iter()
            .filter(|element| !assoc_delimiter(element))
            .collect(),
        _ => Vec::new(),
    }
}

fn assoc_delimiter(expression: &Expression) -> bool {
    match expression {
        Expression::Literal(_) | Expression::LexicalLiteral(_) | Expression::EmptyWordToken => true,
        Expression::OptionalExpr(child)
        | Expression::Repeat {
            child,
            min: 0,
            max: None,
        } => literal_delimiter_body(child),
        _ => false,
    }
}

// Only one Optional/Repeat around a literal sequence: no recursive semantic inference.
fn literal_delimiter_body(expression: &Expression) -> bool {
    match expression {
        Expression::Literal(_) | Expression::LexicalLiteral(_) | Expression::EmptyWordToken => true,
        Expression::Sequence(elements) => {
            !elements.is_empty()
                && elements.iter().all(|element| {
                    matches!(
                        element,
                        Expression::Literal(_)
                            | Expression::LexicalLiteral(_)
                            | Expression::EmptyWordToken
                    )
                })
        }
        _ => false,
    }
}

fn append_predictor_atoms(values: &mut Vec<Predictor>, predictor: Predictor) -> bool {
    match predictor {
        Predictor::Any => false,
        Predictor::OneOf(nested) => nested
            .into_iter()
            .all(|predictor| append_predictor_atoms(values, predictor)),
        atom => {
            if !values.contains(&atom) {
                if values.len() == MAX_PREDICTOR_ATOMS {
                    return false;
                }
                values.push(atom);
            }
            true
        }
    }
}

fn identifier(value: &str) -> Result<()> {
    if !value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || ["Self", "self", "super", "crate"].contains(&value)
    {
        return Err(format!("unsupported identifier {value}"));
    }
    Ok(())
}

pub(crate) fn method_name(value: &str) -> String {
    let mut method = String::from("eval_");
    let mut previous = None;
    for ch in value.chars() {
        if ch.is_ascii_uppercase()
            && previous.is_some_and(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            method.push('_');
        }
        method.push(ch.to_ascii_lowercase());
        previous = Some(ch);
    }
    method
}

fn parser_class_name(name: &str) -> String {
    let mut result = String::new();
    for part in name.split('_').filter(|s| !s.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            result.extend(first.to_uppercase());
            result.push_str(&chars.as_str().to_lowercase());
        }
    }
    result.push_str("Parser");
    result
}

/// Java generates `Lexing.LiteralParser` for literals and `EMPTY` in these grammars.
fn lexical_literals(grammar: &ast::GrammarDecl) -> bool {
    crate::token_stream::enabled(grammar) || crate::lexical_contexts::enabled(grammar)
}

pub(crate) fn token_expression(token: &TokenKind) -> Result<Expression> {
    token_expression_with_registry(token, &AdapterRegistry::builtins())
}

fn token_expression_with_registry(
    token: &TokenKind,
    registry: &AdapterRegistry,
) -> Result<Expression> {
    Ok(match token {
        TokenKind::Adapter { id, version } => match registry.resolve(id, version) {
            Ok(AdapterBinding::Builtin(BuiltinAdapter::StringLiteral)) => Expression::Choice(vec![
                Expression::QuotedToken('"'),
                Expression::QuotedToken('\''),
            ]),
            Ok(AdapterBinding::Builtin(BuiltinAdapter::CodeStart)) => Expression::CodeStartToken,
            Ok(AdapterBinding::Builtin(BuiltinAdapter::CodeEnd)) => Expression::CodeEndToken,
            Ok(AdapterBinding::Builtin(BuiltinAdapter::LongCodeBlock)) => {
                Expression::LongCodeBlockToken
            }
            Ok(AdapterBinding::Custom(custom)) => {
                Expression::CustomToken(custom.rust_function.clone())
            }
            Err((code, subject)) => return Err(format!("{code}: {subject}")),
        },
        TokenKind::Simple { parser_class } => match parser_class.as_str() {
            "NumberParser" | "org.unlaxer.parser.elementary.NumberParser" => {
                Expression::NumberToken
            }
            "DigitParser" | "org.unlaxer.parser.posix.DigitParser" => {
                Expression::CharRangeToken { min: '0', max: '9' }
            }
            "GraphemeParser" | "org.unlaxer.parser.elementary.GraphemeParser" => {
                Expression::GraphemeToken
            }
            "IdentifierParser" | "org.unlaxer.parser.clang.IdentifierParser" => {
                Expression::IdentifierToken
            }
            "SingleQuotedParser" | "org.unlaxer.parser.elementary.SingleQuotedParser" => {
                Expression::QuotedToken('\'')
            }
            "DoubleQuotedParser" | "org.unlaxer.parser.elementary.DoubleQuotedParser" => {
                Expression::QuotedToken('"')
            }
            "org.unlaxer.tinyexpression.parser.StringLiteralParser" => Expression::Choice(vec![
                Expression::QuotedToken('"'),
                Expression::QuotedToken('\''),
            ]),
            "org.unlaxer.tinyexpression.parser.javalang.CodeStartParser" => {
                Expression::CodeStartToken
            }
            "org.unlaxer.tinyexpression.parser.javalang.CodeEndParser" => Expression::CodeEndToken,
            "org.unlaxer.tinyexpression.parser.javalang.LongCodeBlockParser" => {
                Expression::LongCodeBlockToken
            }
            "EndOfSourceParser" | "org.unlaxer.parser.elementary.EndOfSourceParser" => {
                Expression::EofToken
            }
            other => return Err(format!("unsupported external token {other}")),
        },
        TokenKind::Any => Expression::AnyToken,
        TokenKind::Eof => Expression::EofToken,
        TokenKind::Empty => Expression::EmptyToken,
        TokenKind::CharRange { min, max } => {
            if min > max || *max as u32 > 0xffff {
                return Err("invalid BMP character range".into());
            }
            Expression::CharRangeToken {
                min: *min,
                max: *max,
            }
        }
        TokenKind::CaseInsensitive { word } => {
            if word.is_empty() {
                return Err("empty CI literal".into());
            }
            Expression::CaseInsensitiveToken(word.clone())
        }
        TokenKind::Negation { excluded_chars } => Expression::ExceptToken(excluded_chars.clone()),
        TokenKind::Until { terminator } => Expression::UntilToken(terminator.clone()),
        TokenKind::Lookahead { pattern } => Expression::LookaheadToken {
            pattern: pattern.clone(),
            positive: true,
        },
        TokenKind::NegativeLookahead { pattern } => Expression::LookaheadToken {
            pattern: pattern.clone(),
            positive: false,
        },
        other => return Err(format!("unsupported token {other:?}")),
    })
}

fn validate_typeof(rule: &ast::RuleDecl) -> Result<()> {
    let mut constraints = Vec::new();
    collect_typeof(&rule.body, &mut constraints)?;
    if constraints.is_empty() {
        return Ok(());
    }
    if rule
        .annotations
        .iter()
        .any(|a| matches!(a.kind, AnnotationKind::Skip | AnnotationKind::Enum))
        || !rule
            .annotations
            .iter()
            .any(|a| matches!(a.kind, AnnotationKind::Mapping { .. }))
    {
        return Err("E-TYPEOF-MAPPING: @typeof requires a non-skipped @mapping rule".into());
    }
    let mut names = HashSet::new();
    collect_capture_names(&rule.body, &mut names);
    for (_, reference) in constraints {
        if !names.contains(&reference) {
            return Err(format!("E-TYPEOF-UNKNOWN-CAPTURE: {reference}"));
        }
    }
    Ok(())
}
fn annotated_elements(body: &ast::RuleBody) -> Vec<&ast::AnnotatedElement> {
    enum Pending<'a> {
        Body(&'a ast::RuleBody),
        Element(&'a ast::AtomicElement),
        Annotated(&'a ast::AnnotatedElement),
    }
    let mut pending = vec![Pending::Body(body)];
    let mut found = Vec::new();
    while let Some(value) = pending.pop() {
        match value {
            Pending::Body(body) => {
                for sequence in body.alternatives.iter().rev() {
                    for value in sequence.elements.iter().rev() {
                        pending.push(Pending::Annotated(value));
                    }
                }
            }
            Pending::Annotated(value) => {
                found.push(value);
                pending.push(Pending::Element(&value.element));
            }
            Pending::Element(value) => match &value.kind {
                ElementKind::OwnedCapture { body, .. }
                | ElementKind::CaptureScope(body)
                | ElementKind::Commit { body, .. }
                | ElementKind::Label { body, .. }
                | ElementKind::Catch { choice: body, .. }
                | ElementKind::Group(body)
                | ElementKind::Optional(body)
                | ElementKind::Repeat(body) => pending.push(Pending::Body(body)),
                ElementKind::OneOrMore(child)
                | ElementKind::BoundedRepeat { element: child, .. } => {
                    pending.push(Pending::Element(child))
                }
                ElementKind::Separated { element, separator } => {
                    pending.push(Pending::Element(separator));
                    pending.push(Pending::Element(element));
                }
                _ => (),
            },
        }
    }
    found
}
fn collect_capture_names(body: &ast::RuleBody, names: &mut HashSet<String>) {
    names.extend(
        annotated_elements(body)
            .into_iter()
            .filter_map(|value| value.capture.clone()),
    );
}
pub(crate) fn collect_typeof(
    body: &ast::RuleBody,
    result: &mut Vec<(String, String)>,
) -> Result<()> {
    for value in annotated_elements(body) {
        if let Some(reference) = &value.typeof_constraint {
            let own = value
                .capture
                .clone()
                .ok_or("E-TYPEOF-MISSING-CAPTURE: @typeof must be paired with its own capture")?;
            result.push((own, reference.clone()));
        }
    }
    Ok(())
}

/// Every capture name of a body, at any depth (Java `CaptureBindingPlan.namesBySite`).
pub(crate) fn capture_names(body: &ast::RuleBody) -> HashSet<&str> {
    annotated_elements(body)
        .into_iter()
        .filter_map(|value| value.capture.as_deref())
        .collect()
}

fn typeof_names(body: &ast::RuleBody) -> HashSet<String> {
    let mut values = Vec::new();
    let _ = collect_typeof(body, &mut values);
    values
        .into_iter()
        .flat_map(|(own, reference)| [own, reference])
        .collect()
}

// validation::flat_container mirrors the rejection below on the source tree.
fn capture(name: &str, expression: Expression) -> Result<Expression> {
    if let Expression::Sequence(elements) = &expression {
        if elements.len() == 1 {
            let mut inner = &elements[0];
            while let Expression::Sequence(nested) = inner {
                if nested.len() != 1 {
                    break;
                }
                inner = &nested[0];
            }
            if matches!(
                inner,
                Expression::OptionalExpr(_)
                    | Expression::Repeat { .. }
                    | Expression::Separated { .. }
            ) {
                // Not a Rust subset limit: every generator rejects it (#1155).
                return Err(crate::validation::capture_message(name));
            }
        }
    }
    Ok(match expression {
        Expression::Delimited(child) => Expression::Delimited(Box::new(capture(name, *child)?)),
        Expression::OptionalExpr(child) => {
            Expression::OptionalExpr(Box::new(capture(name, *child)?))
        }
        Expression::Repeat { child, min, max } => Expression::Repeat {
            child: Box::new(capture(name, *child)?),
            min,
            max,
        },
        Expression::Separated { child, separator } => Expression::Separated {
            child: Box::new(capture(name, *child)?),
            separator,
        },
        expression => Expression::Capture {
            name: name.into(),
            expression: Box::new(expression),
        },
    })
}

/// Analyses see a CATCH (#700) as the choice of its operands, as on the Java host.
fn catch_choice(expression: &Expression) -> Expression {
    match expression {
        Expression::CatchLabels {
            child, alternative, ..
        } => Expression::Choice(vec![(**child).clone(), (**alternative).clone()]),
        _ => unreachable!("catch_choice of a non-CATCH expression"),
    }
}

fn children(expression: &Expression) -> Vec<&Expression> {
    match expression {
        Expression::CatchLabels {
            child, alternative, ..
        } => vec![child, alternative],
        Expression::Sequence(elements) | Expression::Choice(elements) => elements.iter().collect(),
        Expression::OwnedCapture {
            child: expression, ..
        }
        | Expression::CaptureScope(expression)
        | Expression::Commit {
            child: expression, ..
        }
        | Expression::Label {
            child: expression, ..
        }
        | Expression::Capture { expression, .. }
        | Expression::CaptureBoundary {
            child: expression, ..
        }
        | Expression::Delimited(expression)
        | Expression::CaptureEquality {
            child: expression, ..
        }
        | Expression::OptionalExpr(expression)
        | Expression::Repeat {
            child: expression, ..
        } => vec![expression],
        Expression::Separated { child, separator } => vec![child, separator],
        _ => vec![],
    }
}

fn references(expression: &Expression, result: &mut HashSet<usize>) {
    if let Expression::Reference(rule) = expression {
        result.insert(*rule);
    }
    for child in children(expression) {
        references(child, result);
    }
}

fn right_associative_body(body: &Expression) -> Expression {
    let Expression::Sequence(elements) = body else {
        unreachable!("validated right-associative sequence");
    };
    let Expression::Repeat { child, .. } = &elements[1] else {
        unreachable!("validated right-associative repeat");
    };
    let Expression::Sequence(tail) = child.as_ref() else {
        unreachable!("validated right-associative tail");
    };
    Expression::Choice(vec![
        Expression::Sequence(vec![elements[0].clone(), tail[0].clone(), tail[1].clone()]),
        elements[0].clone(),
    ])
}

fn join_kind(left: Kind, right: Kind) -> Kind {
    if left == right {
        left
    } else {
        Kind::Value
    }
}

fn text_shape() -> Shape {
    Shape {
        kind: Kind::Text,
        cardinality: Cardinality::One,
    }
}
fn wrap_node(shape: Shape, cardinality: Cardinality) -> Shape {
    if shape.kind == Kind::Text {
        shape
    } else {
        wrap(shape, cardinality)
    }
}
fn wrap(shape: Shape, cardinality: Cardinality) -> Shape {
    Shape {
        kind: shape.kind,
        cardinality: if shape.cardinality == Cardinality::Many || cardinality == Cardinality::Many {
            Cardinality::Many
        } else if cardinality == Cardinality::Optional {
            Cardinality::Optional
        } else {
            shape.cardinality
        },
    }
}
fn merge(left: Shape, right: Shape, sequence: bool) -> Result<Shape> {
    Ok(Shape {
        kind: join_kind(left.kind, right.kind),
        cardinality: if sequence
            || left.cardinality == Cardinality::Many
            || right.cardinality == Cardinality::Many
        {
            Cardinality::Many
        } else if left.cardinality == Cardinality::Optional
            || right.cardinality == Cardinality::Optional
        {
            Cardinality::Optional
        } else {
            Cardinality::One
        },
    })
}
fn insert_capture(
    result: &mut HashMap<String, Shape>,
    name: &str,
    shape: Shape,
    sequence: bool,
) -> Result<()> {
    let shape = if let Some(previous) = result.get(name) {
        merge(previous.clone(), shape, sequence)?
    } else {
        shape
    };
    result.insert(name.into(), shape);
    Ok(())
}

fn enum_literals(rule: &ast::RuleDecl) -> Result<Vec<String>> {
    if !rule
        .annotations
        .iter()
        .any(|a| matches!(a.kind, AnnotationKind::Enum))
    {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    for sequence in &rule.body.alternatives {
        if sequence.elements.len() != 1 {
            return Err("E-ENUM: requires one literal per alternative".into());
        }
        let element = &sequence.elements[0];
        if element.capture.is_some() || element.typeof_constraint.is_some() {
            return Err("E-ENUM: requires uncaptured literal alternatives".into());
        }
        let ElementKind::Terminal(text) = &element.element.kind else {
            return Err("E-ENUM: requires literal alternatives".into());
        };
        result.push(
            text.as_str()
                .ok_or("E-ENUM: unencodable literal name")?
                .to_owned(),
        );
    }
    Ok(result)
}
pub(crate) fn validate_enum_rules(grammar: &ast::GrammarDecl) -> Result<()> {
    let mut types = HashSet::new();
    types.insert(format!("{}AST", grammar.name));
    for rule in &grammar.rules {
        if !rule
            .annotations
            .iter()
            .any(|a| matches!(a.kind, AnnotationKind::Enum))
        {
            // Java publishes a rule's first mapping; a skipped rule has none.
            if let Some((class_name, _)) = crate::common_fields::mapping(rule) {
                types.insert(class_name.to_owned());
            }
        }
    }
    for rule in &grammar.rules {
        let literals = enum_literals(rule)?;
        if literals.is_empty() {
            continue;
        }
        if rule
            .annotations
            .iter()
            .filter(|a| matches!(a.kind, AnnotationKind::Enum))
            .count()
            != 1
            || rule.annotations.iter().any(|a| {
                matches!(
                    a.kind,
                    AnnotationKind::Skip
                        | AnnotationKind::Eval { .. }
                        | AnnotationKind::CommonField { .. }
                )
            })
        {
            return Err("E-ENUM: conflicting or duplicate @enum annotation".into());
        }
        unlaxer_codegen::validate_enum_type(&rule.name).map_err(|e| e.0)?;
        if rule
            .annotations
            .iter()
            .any(|a| matches!(&a.kind,AnnotationKind::Mapping{params,..} if !params.is_empty()))
        {
            return Err("E-ENUM: enum mapping parameters are not supported".into());
        }
        if !types.insert(rule.name.clone()) {
            return Err("E-ENUM: enum type name collision".into());
        }
        let mut names = HashSet::new();
        let mut texts = HashSet::new();
        for literal in literals {
            let name = unlaxer_codegen::enum_constant_name(&literal).map_err(|e| e.0)?;
            if !texts.insert(literal) {
                return Err("E-ENUM: duplicate enum literal".into());
            }
            if !names.insert(name) {
                return Err("E-ENUM: enum constant name collision".into());
            }
        }
    }
    Ok(())
}

/// `expression` with its single child replaced; for the wrappers projected together (#1205).
fn rewrap(expression: &Expression, child: Box<Expression>) -> Expression {
    match expression {
        Expression::OwnedCapture { name, .. } => Expression::OwnedCapture {
            name: name.clone(),
            child,
        },
        Expression::CaptureScope(_) => Expression::CaptureScope(child),
        Expression::Commit { message, .. } => Expression::Commit {
            child,
            message: message.clone(),
        },
        Expression::Label { label, .. } => Expression::Label {
            label: label.clone(),
            child,
        },
        Expression::Delimited(_) => Expression::Delimited(child),
        Expression::CaptureEquality { name, .. } => Expression::CaptureEquality {
            child,
            name: name.clone(),
        },
        _ => unreachable!("wrapper rebuilt by variant"),
    }
}

/// The child of a repeat, delimited or wrapped in a sequence. Kept out of the recursive
/// `repeated_atom` frame (#1205).
#[inline(never)]
fn repeated_child(atom: &ast::AtomicElement, child: Expression, token: bool) -> Expression {
    if token
        || matches!(
            child,
            Expression::Choice(_)
                | Expression::Literal(_)
                | Expression::LexicalLiteral(_)
                | Expression::EmptyWordToken
        )
    {
        Expression::Delimited(Box::new(child))
    } else if matches!(atom.kind, ElementKind::RuleRef { .. })
        || matches!(child, Expression::Sequence(_))
    {
        child
    } else {
        Expression::Sequence(vec![child])
    }
}
