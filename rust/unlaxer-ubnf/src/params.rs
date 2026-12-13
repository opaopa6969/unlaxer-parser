//! First-order parameterized rules (#701), expanded before any backend sees the AST.
//!
//! The parser records `Name(p1, ..., pn) ::= ...` definitions and `Name(e1, ..., en)`
//! calls in side tables; a call is a private placeholder reference that never leaves
//! this module. Expansion then runs in a fixed order:
//!
//! 1. definition checks (reserved names, annotations, duplicates, shadowing),
//! 2. use checks (arity, undefined names, captures),
//! 3. rejection of every cycle in the parameterized call graph,
//! 4. monomorphization into ordinary zero-arity rules under a size limit.
//!
//! Existing validators (left recursion, nullable repetition, ...) run afterwards on the
//! expanded grammar only. Checking the unexpanded grammar is unsound (lean4-peg CE-002:
//! `F(x) ::= x; S ::= F(S)`). See docs/parameterized-rules.md for the argument.
//!
//! A value parameter `=p` (#704) is sugar over the existing owned captures: the instance
//! body becomes `CAPTURE_SCOPE(CAPTURE(F(=p), arg) body)` and each use of `p` becomes
//! `SAME_AS(F(=p))`. See docs/call-by-value-arguments.md.
use crate::ast::*;
use crate::{diagnostic, Diagnostic, DiagnosticKind};
use std::collections::{HashMap, HashSet};

/// Total atomic elements in all expanded instances, aligned with the existing
/// 65536-visit traversal limits of the generators.
pub const MAX_EXPANDED_ELEMENTS: usize = 65_536;
/// Inline nesting of the expansion, aligned with [`crate::MAX_NESTING`]: the rule bodies
/// open at a call plus the nesting of the instance body or argument created there, as if
/// every instance were written at its call site. This bounds the expansion recursion
/// (call chain times body nesting) with one fixed budget on both hosts.
pub const MAX_EXPANDED_NESTING: usize = crate::MAX_NESTING;
/// Builtin call spellings that a parameterized rule must not reuse.
const RESERVED: [&str; 7] = [
    "CAPTURE",
    "SAME_AS",
    "CAPTURE_SCOPE",
    "COMMIT",
    "LABEL",
    "CATCH",
    "ERROR",
];
/// Placeholder prefix. NUL never occurs in an identifier, so no user name can match.
const CALL_PREFIX: &str = "\u{0}call";
/// The hidden by-name parameter that carries a value argument into its CAPTURE.
const VALUE_PREFIX: &str = "\u{0}value";

/// One declared parameter; `=name` declares a value parameter (#704), `name/k` a rule
/// parameter taking k arguments (#1114; k as written, saturated, checked to be 1..=255).
pub(crate) struct Param {
    pub name: String,
    pub by_value: bool,
    pub arity: Option<u32>,
}

/// The largest `k` of a rule parameter `f/k`.
const MAX_RULE_PARAMETER_ARITY: u32 = 255;

/// The owned capture name of value parameter `param` of `rule`. It contains `(`, `=`
/// and `)`, which no CAPTURE / SAME_AS name written in UBNF (an identifier) can contain,
/// so expansion never shares a binding with a user capture of any grammar.
fn capture_name(rule: &str, param: &str) -> String {
    format!("{rule}(={param})")
}

pub(crate) struct Call {
    pub name: String,
    pub args: Vec<RuleBody>,
    pub span: Span,
}

pub(crate) fn placeholder(index: usize) -> String {
    format!("{CALL_PREFIX}{index}")
}

fn call_index(name: &str) -> Option<usize> {
    name.strip_prefix(CALL_PREFIX)?.parse().ok()
}

type Result<T> = std::result::Result<T, Diagnostic>;

fn error(source: crate::source::SourceRef<'_>, span: Span, message: String) -> Diagnostic {
    diagnostic(source, span, DiagnosticKind::InvalidValue, message)
}

fn position(source: crate::source::SourceRef<'_>, span: Span) -> String {
    let at = diagnostic(source, span, DiagnosticKind::InvalidValue, "");
    format!("line {}, column {}", at.line, at.column)
}

/// For each `grammar Name { ... }` in source order, the names defined there as
/// `Name(params) ::=` with the opening parenthesis adjacent. Only these names turn
/// an adjacent `Name(` of the same grammar into a call; every other spelling keeps its
/// previous meaning (a reference followed by a group), so grammars without
/// parameterized definitions parse exactly as before.
pub(crate) fn prescan(tokens: &[crate::lexer::Token]) -> Vec<HashSet<String>> {
    use crate::lexer::Kind;
    let mut grammars = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let header = matches!(&tokens[i].kind, Kind::Identifier(word) if word == "grammar")
            && matches!(
                tokens.get(i + 1).map(|t| &t.kind),
                Some(Kind::Identifier(_))
            )
            && tokens
                .get(i + 2)
                .is_some_and(|t| t.kind == Kind::Symbol('{'));
        if !header {
            i += 1;
            continue;
        }
        // Braces are balanced inside a valid grammar (settings, repeats, bounds).
        let (start, mut end, mut depth) = (i + 3, i + 2, 0usize);
        while end < tokens.len() {
            match tokens[end].kind {
                Kind::Symbol('{') => depth += 1,
                Kind::Symbol('}') => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Kind::Eof => break,
                _ => {}
            }
            end += 1;
        }
        grammars.push(definitions(&tokens[start..end.min(tokens.len())]));
        i = end + 1;
    }
    grammars
}

fn definitions(tokens: &[crate::lexer::Token]) -> HashSet<String> {
    use crate::lexer::Kind;
    let mut names = HashSet::new();
    for (i, token) in tokens.iter().enumerate() {
        let Kind::Identifier(name) = &token.kind else {
            continue;
        };
        let Some(open) = tokens.get(i + 1) else {
            continue;
        };
        if open.kind != Kind::Symbol('(') || open.span.codepoint_start != token.span.codepoint_end {
            continue;
        }
        let mut j = i + 2;
        loop {
            if tokens.get(j).is_some_and(|t| t.kind == Kind::Symbol('=')) {
                j += 1;
            }
            if !matches!(tokens.get(j).map(|t| &t.kind), Some(Kind::Identifier(_))) {
                j = usize::MAX;
                break;
            }
            j += 1;
            // `f/k`: a rule parameter (#1114).
            if tokens.get(j).is_some_and(|t| t.kind == Kind::Symbol('/'))
                && matches!(tokens.get(j + 1).map(|t| &t.kind), Some(Kind::Number(_)))
            {
                j += 2;
            }
            if tokens.get(j).is_some_and(|t| t.kind == Kind::Symbol(',')) {
                j += 1;
            } else {
                break;
            }
        }
        if j != usize::MAX
            && tokens.get(j).is_some_and(|t| t.kind == Kind::Symbol(')'))
            && tokens.get(j + 1).is_some_and(|t| t.kind == Kind::Define)
        {
            names.insert(name.clone());
        }
    }
    names
}

struct Def<'a> {
    rule: usize,
    params: &'a [String],
    /// Per parameter: k for a rule parameter `f/k` (#1114), 0 for an expression.
    arities: Vec<usize>,
    /// For a rule with value parameters: the capture names, indexed like `params`, and the
    /// body `CAPTURE_SCOPE(CAPTURE(F(=p), <hidden p>) ... body)` that instances expand.
    values: Option<(Vec<Option<String>>, RuleBody)>,
}

/// Validate and expand one grammar. `params[i]` belongs to `grammar.rules[i]`.
pub(crate) fn expand(
    source: crate::source::SourceRef<'_>,
    grammar: GrammarDecl,
    declared: Vec<Option<Vec<Param>>>,
    calls: &[Call],
) -> Result<GrammarDecl> {
    if calls.is_empty() && declared.iter().all(Option::is_none) {
        return Ok(grammar);
    }
    let params: Vec<Option<Vec<String>>> = declared
        .iter()
        .map(|list| {
            list.as_ref()
                .map(|l| l.iter().map(|p| p.name.clone()).collect())
        })
        .collect();
    // Valid once the definition checks pass: k of `f/k`, 0 for an expression parameter.
    let arities: Vec<Vec<usize>> = declared
        .iter()
        .map(|list| {
            list.iter()
                .flatten()
                .map(|p| p.arity.map_or(0, |k| k as usize))
                .collect()
        })
        .collect();
    let rules = &grammar.rules;
    let tokens: HashSet<&str> = grammar.tokens.iter().map(|t| t.name.as_str()).collect();
    let mut rule_counts: HashMap<&str, usize> = HashMap::new();
    for rule in rules {
        *rule_counts.entry(rule.name.as_str()).or_default() += 1;
    }
    let mut defs: HashMap<&str, Def> = HashMap::new();
    for (index, rule) in rules.iter().enumerate() {
        let Some(list) = &params[index] else {
            continue;
        };
        let name = rule.name.as_str();
        if RESERVED.contains(&name) {
            return Err(error(
                source,
                rule.span,
                format!(
                "E-PARAM-RESERVED: parameterized rule name {name} is reserved by a builtin call"
            ),
            ));
        }
        if !rule.annotations.is_empty() {
            return Err(error(source, rule.span, format!(
                "E-PARAM-ANNOTATION: parameterized rule {name} cannot have annotations; only transparent rules take parameters"
            )));
        }
        if tokens.contains(name) || rule_counts[name] > 1 {
            return Err(error(
                source,
                rule.span,
                format!("E-PARAM-DUPLICATE: rule {name} is defined more than once"),
            ));
        }
        let mut seen = HashSet::new();
        for parameter in list {
            if !seen.insert(parameter.as_str()) {
                return Err(error(source, rule.span, format!(
                    "E-PARAM-DUPLICATE: parameter {parameter} is declared more than once in rule {name}"
                )));
            }
            if tokens.contains(parameter.as_str()) || rule_counts.contains_key(parameter.as_str()) {
                return Err(error(source, rule.span, format!(
                    "E-PARAM-SHADOW: parameter {parameter} of rule {name} has the same name as a rule or token"
                )));
            }
        }
        for parameter in declared[index].iter().flatten() {
            let Some(arity) = parameter.arity else {
                continue;
            };
            let parameter = &parameter.name;
            if declared[index]
                .iter()
                .flatten()
                .any(|p| p.name == *parameter && p.by_value)
            {
                return Err(error(source, rule.span, format!(
                    "E-PARAM-KIND: parameter {parameter} of rule {name} cannot be both a value parameter and a rule parameter"
                )));
            }
            if !(1..=MAX_RULE_PARAMETER_ARITY).contains(&arity) {
                return Err(error(source, rule.span, format!(
                    "E-PARAM-ARITY: rule parameter {parameter} of rule {name} must take 1 to {MAX_RULE_PARAMETER_ARITY} argument(s)"
                )));
            }
        }
        let values = declared[index]
            .as_deref()
            .filter(|list| list.iter().any(|p| p.by_value))
            .map(|list| value_template(rule, list));
        defs.insert(
            name,
            Def {
                rule: index,
                params: list,
                arities: arities[index].clone(),
                values,
            },
        );
    }
    // Value scopes are analysed on the written callees, which a rule parameter hides.
    if let Some(first) = arities.iter().position(|a| a.iter().any(|&k| k > 0)) {
        if defs.values().any(|d| d.values.is_some()) {
            return Err(error(
                source,
                rules[first].span,
                format!(
                    "E-PARAM-KIND: rule parameters cannot be combined with value parameters in grammar {}",
                    grammar.name
                ),
            ));
        }
    }
    let mut known: HashSet<&str> = tokens.clone();
    known.extend(rules.iter().map(|r| r.name.as_str()));
    // The value parameter names of each definition that owns its name (#704).
    let value_params: Vec<Vec<&str>> = rules
        .iter()
        .enumerate()
        .map(|(index, rule)| match defs.get(rule.name.as_str()) {
            Some(Def {
                rule: owner,
                params,
                values: Some((captures, _)),
                ..
            }) if *owner == index => params
                .iter()
                .zip(captures)
                .filter(|(_, capture)| capture.is_some())
                .map(|(name, _)| name.as_str())
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    let mut check = Check {
        source,
        grammar: &grammar.name,
        calls,
        defs: &defs,
        known: &known,
        rules,
        edges: vec![Vec::new(); rules.len()],
        unknown: Vec::new(),
    };
    for (index, rule) in rules.iter().enumerate() {
        let owner = defs
            .get(rule.name.as_str())
            .filter(|d| d.rule == index)
            .map(|_| index);
        let values = &value_params[index];
        let scope = Scope {
            owner,
            params: params[index].as_deref().unwrap_or(&[]),
            arities: &arities[index],
            call: None,
            rule: rule.span,
            index,
            values,
        };
        check.body(&rule.body, &scope)?;
    }
    let edges = check.edges;
    let unknown = check.unknown;
    reject_cycles(source, rules, &defs, &edges)?;
    reject_scoped_captures(source, rules, calls, &defs, &edges)?;

    let mut expander = Expander {
        source,
        calls,
        rules,
        defs: &defs,
        known: &known,
        instances: Vec::new(),
        by_key: HashMap::new(),
        names: HashSet::new(),
        total: 0,
        level: 0,
    };
    let empty = HashMap::new();
    let mut expanded = Vec::with_capacity(rules.len());
    for (index, rule) in rules.iter().enumerate() {
        if params[index].is_some() {
            continue;
        }
        expanded.push(RuleDecl {
            annotations: rule.annotations.clone(),
            name: rule.name.clone(),
            body: expander.body(&rule.body, &empty)?,
            span: rule.span,
        });
    }
    // A written reference that only an expansion name satisfies would reach the
    // instance (and its value bindings) from outside the call that created it.
    if let Some((rule, name, span)) = unknown
        .into_iter()
        .find(|(_, name, _)| expander.names.contains(*name))
    {
        return Err(error(
            source,
            span,
            format!(
                "E-PARAM-UNDEFINED: rule {} references '{name}', which only names a rule created by parameterized expansion",
                rules[rule].name
            ),
        ));
    }
    expanded.extend(
        expander
            .instances
            .into_iter()
            .map(|rule| rule.expect("instance body completed")),
    );
    Ok(GrammarDecl {
        rules: expanded,
        ..grammar
    })
}

#[derive(Clone, Copy)]
struct Scope<'a> {
    /// Rule index when walking a parameterized definition body.
    owner: Option<usize>,
    params: &'a [String],
    /// Like `Def::arities`, indexed like `params`.
    arities: &'a [usize],
    /// Innermost enclosing call, when walking an argument.
    call: Option<Span>,
    rule: Span,
    /// Index of the rule being walked.
    index: usize,
    /// Value parameter names of the definition being walked.
    values: &'a [&'a str],
}

impl Scope<'_> {
    /// k when `name` is a rule parameter `name/k` of the definition being walked.
    fn rule_parameter(&self, name: &str) -> Option<usize> {
        let index = self.params.iter().position(|p| p == name)?;
        Some(self.arities[index]).filter(|&k| k > 0)
    }
}

/// The name of an argument written as one plain reference, if it is one.
fn bare_name(argument: &RuleBody) -> Option<&str> {
    let [sequence] = argument.alternatives.as_slice() else {
        return None;
    };
    let [element] = sequence.elements.as_slice() else {
        return None;
    };
    if element.capture.is_some() || element.typeof_constraint.is_some() {
        return None;
    }
    match &element.element.kind {
        ElementKind::RuleRef {
            namespace: None,
            name,
        } if call_index(name).is_none() => Some(name),
        _ => None,
    }
}

struct Check<'a> {
    source: crate::source::SourceRef<'a>,
    grammar: &'a str,
    calls: &'a [Call],
    defs: &'a HashMap<&'a str, Def<'a>>,
    known: &'a HashSet<&'a str>,
    rules: &'a [RuleDecl],
    edges: Vec<Vec<(usize, Span)>>,
    /// Undefined references outside parameterized definitions, in traversal order; checked
    /// against the expansion names once they are known.
    unknown: Vec<(usize, &'a str, Span)>,
}

impl<'a> Check<'a> {
    fn body(&mut self, body: &'a RuleBody, scope: &Scope) -> Result<()> {
        for sequence in &body.alternatives {
            for element in &sequence.elements {
                if (scope.owner.is_some() || scope.call.is_some())
                    && (element.capture.is_some() || element.typeof_constraint.is_some())
                {
                    return Err(error(
                        self.source,
                        scope.call.unwrap_or(scope.rule),
                        "E-PARAM-CAPTURE: captures and @typeof are not allowed in parameterized rule bodies or call arguments".into(),
                    ));
                }
                self.atomic(&element.element, scope)?;
            }
        }
        Ok(())
    }

    fn atomic(&mut self, element: &'a AtomicElement, scope: &Scope) -> Result<()> {
        match &element.kind {
            ElementKind::RuleRef {
                namespace: None,
                name,
            } => {
                if let Some(index) = call_index(name) {
                    let call = &self.calls[index];
                    let inner = Scope {
                        call: Some(call.span),
                        ..*scope
                    };
                    if let Some(arity) = scope.rule_parameter(&call.name) {
                        if arity != call.args.len() {
                            return Err(error(
                                self.source,
                                call.span,
                                format!(
                                    "E-PARAM-ARITY: rule parameter {} of rule {} expects {arity} argument(s), got {}",
                                    call.name,
                                    self.rules[scope.index].name,
                                    call.args.len()
                                ),
                            ));
                        }
                        for argument in &call.args {
                            self.body(argument, &inner)?;
                        }
                        return Ok(());
                    }
                    let Some(def) = self.defs.get(call.name.as_str()) else {
                        return Err(error(
                            self.source,
                            call.span,
                            format!(
                                "E-PARAM-UNDEFINED: parameterized rule {} is not defined in grammar {}",
                                call.name, self.grammar
                            ),
                        ));
                    };
                    if def.params.len() != call.args.len() {
                        return Err(error(
                            self.source,
                            call.span,
                            format!(
                                "E-PARAM-ARITY: rule {} expects {} argument(s), got {}; defined at {}",
                                call.name,
                                def.params.len(),
                                call.args.len(),
                                position(self.source, self.rules[def.rule].span)
                            ),
                        ));
                    }
                    if let Some(owner) = scope.owner {
                        self.edges[owner].push((def.rule, call.span));
                    }
                    for (j, argument) in call.args.iter().enumerate() {
                        match def.arities[j] {
                            0 => self.body(argument, &inner)?,
                            arity => self.rule_argument(argument, arity, def, j, scope)?,
                        }
                    }
                } else if let Some(arity) = scope.rule_parameter(name) {
                    return Err(error(
                        self.source,
                        element.span,
                        format!(
                            "E-PARAM-KIND: rule parameter {name} of rule {} takes {arity} argument(s) and must be called",
                            self.rules[scope.index].name
                        ),
                    ));
                } else if scope.params.contains(name) {
                    return Ok(());
                } else if let Some(def) = self.defs.get(name.as_str()) {
                    return Err(error(
                        self.source,
                        element.span,
                        format!(
                            "E-PARAM-ARITY: rule {name} expects {} argument(s), got 0; defined at {}",
                            def.params.len(),
                            position(self.source, self.rules[def.rule].span)
                        ),
                    ));
                } else if let Some(owner) = scope.owner {
                    if !self.known.contains(name.as_str()) {
                        return Err(error(
                            self.source,
                            element.span,
                            format!(
                                "E-PARAM-UNDEFINED: rule {} references undefined parameter, rule or token '{name}'",
                                self.rules[owner].name
                            ),
                        ));
                    }
                } else if !self.known.contains(name.as_str()) {
                    self.unknown.push((scope.index, name, element.span));
                }
            }
            ElementKind::Replay { name } if scope.values.contains(&name.as_str()) => {
                return Err(error(
                    self.source,
                    element.span,
                    format!(
                        "E-PARAM-SHADOW: SAME_AS({name}) in rule {} names value parameter {name}; write {name} to replay its value",
                        self.rules[scope.index].name
                    ),
                ));
            }
            ElementKind::RuleRef { .. }
            | ElementKind::Terminal(_)
            | ElementKind::Replay { .. }
            | ElementKind::Error(_) => {}
            ElementKind::OwnedCapture { body, .. }
            | ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Catch { choice: body, .. }
            | ElementKind::Group(body)
            | ElementKind::Optional(body)
            | ElementKind::Repeat(body) => self.body(body, scope)?,
            ElementKind::OneOrMore(inner) | ElementKind::BoundedRepeat { element: inner, .. } => {
                self.atomic(inner, scope)?
            }
            ElementKind::Separated { element, separator } => {
                self.atomic(element, scope)?;
                self.atomic(separator, scope)?;
            }
        }
        Ok(())
    }
}

impl<'a> Check<'a> {
    /// The argument at rule parameter `j` (taking `arity` arguments) of `def` (#1114): the
    /// name of a first-order parameterized rule, or of a rule parameter of the enclosing
    /// definition, taking `arity` arguments. Passing a rule adds an edge to it.
    fn rule_argument(
        &mut self,
        argument: &'a RuleBody,
        arity: usize,
        def: &Def,
        j: usize,
        scope: &Scope,
    ) -> Result<()> {
        let callee = &self.rules[def.rule].name;
        let parameter = &def.params[j];
        let name = bare_name(argument);
        if let Some(name) = name {
            if let Some(own) = scope.rule_parameter(name) {
                if own == arity {
                    return Ok(());
                }
                return Err(error(self.source, argument.span, format!(
                    "E-PARAM-ARITY: rule parameter {name} of rule {} expects {own} argument(s), but parameter {parameter} of rule {callee} calls it with {arity}",
                    self.rules[scope.index].name
                )));
            }
        }
        match name.and_then(|n| self.defs.get(n).map(|d| (n, d))) {
            Some((name, passed)) if passed.arities.iter().any(|&k| k > 0) => Err(error(
                self.source,
                argument.span,
                format!(
                    "E-PARAM-KIND: rule {name} takes rule parameters; only first-order rules are passed to parameter {parameter} of rule {callee}"
                ),
            )),
            Some((name, passed)) if passed.params.len() != arity => Err(error(
                self.source,
                argument.span,
                format!(
                    "E-PARAM-ARITY: rule {name} expects {} argument(s), but parameter {parameter} of rule {callee} calls it with {arity}; defined at {}",
                    passed.params.len(),
                    position(self.source, self.rules[passed.rule].span)
                ),
            )),
            Some((_, passed)) => {
                if let Some(owner) = scope.owner {
                    self.edges[owner].push((passed.rule, argument.span));
                }
                Ok(())
            }
            None => Err(error(
                self.source,
                argument.span,
                format!(
                    "E-PARAM-KIND: parameter {parameter} of rule {callee} takes the name of a first-order parameterized rule with {arity} argument(s)"
                ),
            )),
        }
    }
}

/// Depth-first search in definition order; edges keep body traversal order, so the
/// reported back edge is deterministic and identical in the Java frontend.
fn reject_cycles(
    source: crate::source::SourceRef<'_>,
    rules: &[RuleDecl],
    defs: &HashMap<&str, Def>,
    edges: &[Vec<(usize, Span)>],
) -> Result<()> {
    let mut state = vec![0u8; rules.len()];
    let mut roots: Vec<usize> = defs.values().map(|d| d.rule).collect();
    roots.sort_unstable();
    for root in roots {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut stack = vec![(root, 0usize)];
        while let Some(top) = stack.last_mut() {
            let node = top.0;
            if top.1 == edges[node].len() {
                state[node] = 2;
                stack.pop();
                continue;
            }
            let (target, span) = edges[node][top.1];
            top.1 += 1;
            match state[target] {
                0 => {
                    state[target] = 1;
                    stack.push((target, 0));
                }
                1 => {
                    let from = stack.iter().position(|(n, _)| *n == target).unwrap();
                    let mut path: Vec<&str> = stack[from..]
                        .iter()
                        .map(|(n, _)| rules[*n].name.as_str())
                        .collect();
                    path.push(&rules[target].name);
                    return Err(error(
                        source,
                        span,
                        format!(
                        "E-PARAM-CYCLE: parameterized call cycle {}; expansion would not terminate",
                        path.join(" -> ")
                    ),
                    ));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

struct Expander<'a> {
    source: crate::source::SourceRef<'a>,
    calls: &'a [Call],
    rules: &'a [RuleDecl],
    defs: &'a HashMap<&'a str, Def<'a>>,
    known: &'a HashSet<&'a str>,
    /// Pre-order: an instance takes its slot before its own callees.
    instances: Vec<Option<RuleDecl>>,
    by_key: HashMap<String, String>,
    names: HashSet<String>,
    /// Atomic elements materialized so far: call arguments and instance bodies.
    total: usize,
    /// Rule bodies open in the expansion recursion, across instance boundaries.
    level: usize,
}

/// A substituted argument with its measured size and nesting, so that measuring a
/// body never walks into a replacement again.
struct Rep {
    element: AtomicElement,
    size: usize,
    depth: usize,
    /// A value parameter's SAME_AS, which takes the span of each use it replaces.
    at_use: bool,
}

type Env<'a> = HashMap<&'a str, Rep>;

impl Expander<'_> {
    fn body(&mut self, body: &RuleBody, env: &Env) -> Result<RuleBody> {
        // An error aborts the whole expansion, so the level is restored only on success.
        self.level += 1;
        let mut alternatives = Vec::with_capacity(body.alternatives.len());
        for sequence in &body.alternatives {
            let mut elements = Vec::with_capacity(sequence.elements.len());
            for element in &sequence.elements {
                elements.push(AnnotatedElement {
                    element: self.atomic(&element.element, env)?,
                    capture: element.capture.clone(),
                    typeof_constraint: element.typeof_constraint.clone(),
                    capture_span: element.capture_span,
                    typeof_span: element.typeof_span,
                    span: element.span,
                });
            }
            alternatives.push(Sequence {
                elements,
                span: sequence.span,
            });
        }
        self.level -= 1;
        Ok(RuleBody {
            alternatives,
            span: body.span,
        })
    }

    fn atomic(&mut self, element: &AtomicElement, env: &Env) -> Result<AtomicElement> {
        let kind = match &element.kind {
            ElementKind::RuleRef {
                namespace: None,
                name,
            } => {
                if let Some(index) = call_index(name) {
                    let call = &self.calls[index];
                    // A rule parameter calls the rule bound to it (#1114).
                    let callee = match env.get(call.name.as_str()).map(|r| &r.element.kind) {
                        Some(ElementKind::RuleRef { name, .. }) => name.clone(),
                        _ => call.name.clone(),
                    };
                    // Bound the arguments before materializing them or their key: a
                    // shared callee can still receive exponentially growing arguments.
                    let (mut size, mut depth) = (0usize, 0usize);
                    for argument in &call.args {
                        let (n, d) = measure_body(argument, env);
                        size = size.saturating_add(n);
                        depth = depth.max(d);
                    }
                    let inline = self.level.saturating_add(depth);
                    if inline > MAX_EXPANDED_NESTING {
                        return Err(error(self.source, call.span, format!(
                            "E-PARAM-LIMIT: argument of rule {callee} nests {inline} levels; the limit is {MAX_EXPANDED_NESTING}"
                        )));
                    }
                    self.charge(size, call.span)?;
                    let mut args = Vec::with_capacity(call.args.len());
                    for argument in &call.args {
                        args.push(self.body(argument, env)?);
                    }
                    ElementKind::RuleRef {
                        namespace: None,
                        name: self.instance(&callee, args, call.span)?,
                    }
                } else if let Some(replacement) = env.get(name.as_str()) {
                    if replacement.at_use {
                        return Ok(Spanned {
                            kind: replacement.element.kind.clone(),
                            span: element.span,
                        });
                    }
                    return Ok(replacement.element.clone());
                } else {
                    return Ok(element.clone());
                }
            }
            ElementKind::RuleRef { .. }
            | ElementKind::Terminal(_)
            | ElementKind::Replay { .. }
            | ElementKind::Error(_) => return Ok(element.clone()),
            ElementKind::OwnedCapture { name, body } => ElementKind::OwnedCapture {
                name: name.clone(),
                body: self.body(body, env)?,
            },
            ElementKind::CaptureScope(body) => ElementKind::CaptureScope(self.body(body, env)?),
            ElementKind::Commit { body, message } => ElementKind::Commit {
                body: self.body(body, env)?,
                message: message.clone(),
            },
            ElementKind::Label { label, body } => ElementKind::Label {
                label: label.clone(),
                body: self.body(body, env)?,
            },
            // Substitution keeps every alternative, so the operand split stays valid.
            ElementKind::Catch { choice, operands } => ElementKind::Catch {
                choice: self.body(choice, env)?,
                operands: operands.clone(),
            },
            ElementKind::Group(body) => ElementKind::Group(self.body(body, env)?),
            ElementKind::Optional(body) => ElementKind::Optional(self.body(body, env)?),
            ElementKind::Repeat(body) => ElementKind::Repeat(self.body(body, env)?),
            ElementKind::OneOrMore(inner) => {
                ElementKind::OneOrMore(Box::new(self.atomic(inner, env)?))
            }
            ElementKind::BoundedRepeat {
                element: inner,
                min,
                max,
            } => ElementKind::BoundedRepeat {
                element: Box::new(self.atomic(inner, env)?),
                min: *min,
                max: *max,
            },
            ElementKind::Separated { element, separator } => ElementKind::Separated {
                element: Box::new(self.atomic(element, env)?),
                separator: Box::new(self.atomic(separator, env)?),
            },
        };
        Ok(Spanned {
            kind,
            span: element.span,
        })
    }

    fn charge(&mut self, size: usize, span: Span) -> Result<()> {
        self.total = self.total.saturating_add(size);
        if self.total > MAX_EXPANDED_ELEMENTS {
            return Err(error(self.source, span, format!(
                "E-PARAM-LIMIT: expanded parameterized rules exceed {MAX_EXPANDED_ELEMENTS} elements"
            )));
        }
        Ok(())
    }

    fn instance(&mut self, callee: &str, args: Vec<RuleBody>, span: Span) -> Result<String> {
        let mut key = format!("{callee}(");
        for (index, argument) in args.iter().enumerate() {
            if index > 0 {
                key.push(',');
            }
            write_body(&mut key, argument);
        }
        key.push(')');
        if let Some(name) = self.by_key.get(&key) {
            return Ok(name.clone());
        }
        let name = format!("{callee}_{:016x}", fnv1a64(key.as_bytes()));
        if self.known.contains(name.as_str()) || self.names.contains(&name) {
            return Err(error(self.source, span, format!(
                "E-PARAM-NAME-COLLISION: expanded rule name {name} collides with another rule, token or expansion"
            )));
        }
        let def = &self.defs[callee];
        let rule = &self.rules[def.rule];
        let empty = HashMap::new();
        let hidden: Vec<String> = match &def.values {
            Some((names, _)) => (0..names.len())
                .map(|index| format!("{VALUE_PREFIX}{index}"))
                .collect(),
            None => Vec::new(),
        };
        let mut env: Env = HashMap::with_capacity(args.len());
        for (index, argument) in args.into_iter().enumerate() {
            let element = replacement(argument);
            let (size, depth) = measure_atomic(&element, &empty);
            let argument = Rep {
                element,
                size,
                depth,
                at_use: false,
            };
            let parameter = def.params[index].as_str();
            match def
                .values
                .as_ref()
                .and_then(|(names, _)| names[index].as_ref())
            {
                // The argument goes into the CAPTURE; every use of the parameter replays it.
                Some(capture) => {
                    env.insert(hidden[index].as_str(), argument);
                    env.insert(
                        parameter,
                        Rep {
                            element: Spanned {
                                kind: ElementKind::Replay {
                                    name: capture.clone(),
                                },
                                span: rule.span,
                            },
                            size: 1,
                            depth: 0,
                            at_use: true,
                        },
                    );
                }
                None => {
                    env.insert(parameter, argument);
                }
            }
        }
        let template = def.values.as_ref().map_or(&rule.body, |(_, body)| body);
        let (size, depth) = measure_body(template, &env);
        let inline = self.level.saturating_add(depth);
        if inline > MAX_EXPANDED_NESTING {
            return Err(error(self.source, span, format!(
                "E-PARAM-LIMIT: expansion of rule {callee} nests {inline} levels; the limit is {MAX_EXPANDED_NESTING}"
            )));
        }
        self.charge(size, span)?;
        self.by_key.insert(key, name.clone());
        self.names.insert(name.clone());
        let slot = self.instances.len();
        self.instances.push(None);
        let body = self.body(template, &env)?;
        self.instances[slot] = Some(RuleDecl {
            annotations: Vec::new(),
            name: name.clone(),
            body,
            span: rule.span,
        });
        Ok(name)
    }
}

/// What a walk of a written body meets, with the enclosing value scopes relative to that
/// body (as [`Least`]).
enum Event<'a> {
    Use(&'a str),
    Call(usize),
    Capture(&'a str, Span),
}

/// A set of rules with value parameters, kept only as what the report needs: whether it
/// is empty, and otherwise its rule with the smallest name. Merging is `least`, so the
/// analysis stays linear however many scopes surround a position.
type Least = Option<usize>;

fn least(rules: &[RuleDecl], a: Least, b: Least) -> Least {
    match (a, b) {
        (Some(x), Some(y)) => Some(if rules[y].name < rules[x].name { y } else { x }),
        (a, None) => a,
        (None, b) => b,
    }
}

/// How each argument of each parameterized rule lands once expanded (#704): whether its
/// content is materialized at all (`kept`), and which value scopes of that rule's expansion
/// enclose it (`scopes`). Arguments that are never used are discarded with their content.
struct Flow<'a> {
    rules: &'a [RuleDecl],
    calls: &'a [Call],
    defs: &'a HashMap<&'a str, Def<'a>>,
    kept: Vec<Vec<bool>>,
    scopes: Vec<Vec<Least>>,
}

impl<'a> Flow<'a> {
    fn walk(&self, body: &'a RuleBody, rel: Least, out: &mut Vec<(Event<'a>, Least)>) {
        for element in body.alternatives.iter().flat_map(|s| &s.elements) {
            self.atomic(&element.element, rel, out);
        }
    }

    fn atomic(&self, element: &'a AtomicElement, rel: Least, out: &mut Vec<(Event<'a>, Least)>) {
        match &element.kind {
            ElementKind::RuleRef {
                namespace: None,
                name,
            } => match call_index(name) {
                Some(index) => {
                    let call = &self.calls[index];
                    let callee = self.defs[call.name.as_str()].rule;
                    out.push((Event::Call(callee), rel));
                    for (j, argument) in call.args.iter().enumerate() {
                        if self.kept[callee][j] {
                            let inner = least(self.rules, rel, self.scopes[callee][j]);
                            self.walk(argument, inner, out);
                        }
                    }
                }
                None => out.push((Event::Use(name), rel)),
            },
            ElementKind::OwnedCapture { name, body } => {
                out.push((Event::Capture(name, element.span), rel));
                self.walk(body, rel, out);
            }
            ElementKind::RuleRef { .. }
            | ElementKind::Terminal(_)
            | ElementKind::Replay { .. }
            | ElementKind::Error(_) => {}
            ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Catch { choice: body, .. }
            | ElementKind::Group(body)
            | ElementKind::Optional(body)
            | ElementKind::Repeat(body) => self.walk(body, rel, out),
            ElementKind::OneOrMore(inner) | ElementKind::BoundedRepeat { element: inner, .. } => {
                self.atomic(inner, rel, out)
            }
            ElementKind::Separated { element, separator } => {
                self.atomic(element, rel, out);
                self.atomic(separator, rel, out);
            }
        }
    }
}

/// Rejects every user CAPTURE that would run inside the CAPTURE_SCOPE of a rule with value
/// parameters (#704), decided on the written grammar so that neither the order of the
/// declarations nor instance sharing changes the result. A CAPTURE is inside such a scope
/// when it is materialized in the expansion of a value rule, of a parameterized rule whose
/// call lies inside such a scope, or in an argument that one of them materializes inside
/// its scope (relays through by-name parameters included). Ordinary rules are not entered:
/// their bodies are not part of any expansion. The smallest source position is reported,
/// then the smallest rule name.
fn reject_scoped_captures(
    source: crate::source::SourceRef<'_>,
    rules: &[RuleDecl],
    calls: &[Call],
    defs: &HashMap<&str, Def>,
    edges: &[Vec<(usize, Span)>],
) -> Result<()> {
    if defs.values().all(|d| d.values.is_none()) {
        return Ok(());
    }
    let owned: Vec<Option<&Def>> = rules
        .iter()
        .enumerate()
        .map(|(i, r)| defs.get(r.name.as_str()).filter(|d| d.rule == i))
        .collect();
    // Callees before callers (the parameterized call graph is acyclic here).
    let mut order = Vec::new();
    let mut state = vec![0u8; rules.len()];
    let mut roots: Vec<usize> = defs.values().map(|d| d.rule).collect();
    roots.sort_unstable();
    for root in roots {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut stack = vec![(root, 0usize)];
        while let Some(top) = stack.last_mut() {
            let node = top.0;
            if top.1 == edges[node].len() {
                state[node] = 2;
                order.push(node);
                stack.pop();
                continue;
            }
            let target = edges[node][top.1].0;
            top.1 += 1;
            if state[target] == 0 {
                state[target] = 1;
                stack.push((target, 0));
            }
        }
    }
    let mut flow = Flow {
        rules,
        calls,
        defs,
        kept: owned
            .iter()
            .map(|d| vec![false; d.map_or(0, |d| d.params.len())])
            .collect(),
        scopes: owned
            .iter()
            .map(|d| vec![None; d.map_or(0, |d| d.params.len())])
            .collect(),
    };
    for &rule in &order {
        let def = owned[rule].expect("parameterized definition");
        let mut events = Vec::new();
        flow.walk(&rules[rule].body, None, &mut events);
        let value = def.values.as_ref().map(|(captures, _)| captures);
        for (event, rel) in events {
            if let Event::Use(name) = event {
                if let Some(j) = def.params.iter().position(|p| p == name) {
                    flow.kept[rule][j] = true;
                    flow.scopes[rule][j] = least(rules, flow.scopes[rule][j], rel);
                }
            }
        }
        if let Some(captures) = value {
            for (j, capture) in captures.iter().enumerate() {
                if capture.is_some() {
                    // A value argument is matched by the CAPTURE at the top of the scope.
                    flow.kept[rule][j] = true;
                    flow.scopes[rule][j] = Some(rule);
                } else if flow.kept[rule][j] {
                    flow.scopes[rule][j] = least(rules, flow.scopes[rule][j], Some(rule));
                }
            }
        }
    }
    // Scopes around each parameterized rule's expansion, from its callers (callers first).
    let mut around: Vec<Least> = owned
        .iter()
        .enumerate()
        .map(|(i, d)| d.and_then(|d| d.values.as_ref()).map(|_| i))
        .collect();
    let bodies: Vec<usize> = (0..rules.len())
        .filter(|&i| !defs.contains_key(rules[i].name.as_str()))
        .chain(order.iter().rev().copied())
        .collect();
    for &rule in &bodies {
        let mut events = Vec::new();
        flow.walk(&rules[rule].body, None, &mut events);
        for (event, rel) in events {
            if let Event::Call(callee) = event {
                let outer = least(rules, rel, around[rule]);
                around[callee] = least(rules, around[callee], outer);
            }
        }
    }
    let mut found: Option<(usize, &str, &str, Span)> = None;
    for &rule in &bodies {
        let mut events = Vec::new();
        flow.walk(&rules[rule].body, None, &mut events);
        for (event, rel) in events {
            let Event::Capture(name, span) = event else {
                continue;
            };
            let Some(scope) = least(rules, rel, around[rule]).map(|r| rules[r].name.as_str())
            else {
                continue;
            };
            let candidate = (span.codepoint_start, scope, name, span);
            if found
                .as_ref()
                .is_none_or(|l| (candidate.0, candidate.1) < (l.0, l.1))
            {
                found = Some(candidate);
            }
        }
    }
    match found {
        Some((_, scope, name, span)) => Err(error(source, span, format!(
            "E-PARAM-CAPTURE: CAPTURE({name}, ...) cannot appear in the body or call arguments of rule {scope}, whose value parameters restore every capture when it returns"
        ))),
        None => Ok(()),
    }
}

/// `CAPTURE_SCOPE(CAPTURE(F(=p), <hidden p>) ... body)` for a rule with value parameters,
/// written once per definition so that measuring and expanding an instance treat it as an
/// ordinary body. A one-alternative body is spliced after the captures, a choice is
/// grouped. Every synthetic node takes the span of the definition body.
fn value_template(rule: &RuleDecl, list: &[Param]) -> (Vec<Option<String>>, RuleBody) {
    let span = rule.body.span;
    let plain = |kind: ElementKind| AnnotatedElement {
        element: Spanned { kind, span },
        capture: None,
        typeof_constraint: None,
        capture_span: None,
        typeof_span: None,
        span,
    };
    let sequence = |elements: Vec<AnnotatedElement>| RuleBody {
        alternatives: vec![Sequence { elements, span }],
        span,
    };
    let mut names = Vec::with_capacity(list.len());
    let mut elements = Vec::new();
    for (index, param) in list.iter().enumerate() {
        if !param.by_value {
            names.push(None);
            continue;
        }
        let name = capture_name(&rule.name, &param.name);
        elements.push(plain(ElementKind::OwnedCapture {
            name: name.clone(),
            body: sequence(vec![plain(ElementKind::RuleRef {
                namespace: None,
                name: format!("{VALUE_PREFIX}{index}"),
            })]),
        }));
        names.push(Some(name));
    }
    match rule.body.alternatives.as_slice() {
        [only] => elements.extend(only.elements.iter().cloned()),
        _ => elements.push(plain(ElementKind::Group(rule.body.clone()))),
    }
    (
        names,
        sequence(vec![plain(ElementKind::CaptureScope(sequence(elements)))]),
    )
}

/// A single plain element is substituted as itself; anything else keeps its
/// grouping, exactly as if the argument had been written in parentheses.
fn replacement(argument: RuleBody) -> AtomicElement {
    if let [sequence] = argument.alternatives.as_slice() {
        if let [element] = sequence.elements.as_slice() {
            if element.capture.is_none() && element.typeof_constraint.is_none() {
                return element.element.clone();
            }
        }
    }
    Spanned {
        span: argument.span,
        kind: ElementKind::Group(argument),
    }
}

/// (atomic elements, nesting in bodies) after substitution, saturating. Calls count
/// as one element (they become references); arguments are measured at their call.
fn measure_body(body: &RuleBody, env: &Env) -> (usize, usize) {
    let (mut size, mut depth) = (0usize, 0);
    for sequence in &body.alternatives {
        for element in &sequence.elements {
            let (n, d) = measure_atomic(&element.element, env);
            size = size.saturating_add(n);
            depth = depth.max(d);
        }
    }
    (size, depth + 1)
}

fn measure_atomic(element: &AtomicElement, env: &Env) -> (usize, usize) {
    match &element.kind {
        ElementKind::RuleRef {
            namespace: None,
            name,
        } if call_index(name).is_none() && env.contains_key(name.as_str()) => {
            let rep = &env[name.as_str()];
            (rep.size, rep.depth)
        }
        ElementKind::RuleRef { .. }
        | ElementKind::Terminal(_)
        | ElementKind::Replay { .. }
        | ElementKind::Error(_) => (1, 0),
        ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. }
        | ElementKind::Group(body)
        | ElementKind::Optional(body)
        | ElementKind::Repeat(body) => {
            let (n, d) = measure_body(body, env);
            (n.saturating_add(1), d)
        }
        ElementKind::OneOrMore(inner) | ElementKind::BoundedRepeat { element: inner, .. } => {
            let (n, d) = measure_atomic(inner, env);
            (n.saturating_add(1), d)
        }
        ElementKind::Separated { element, separator } => {
            let (a, da) = measure_atomic(element, env);
            let (b, db) = measure_atomic(separator, env);
            (a.saturating_add(b).saturating_add(1), da.max(db))
        }
    }
}

/// Injective, host-independent spelling of call-free arguments (docs/parameterized-rules.md).
fn write_body(out: &mut String, body: &RuleBody) {
    for (i, sequence) in body.alternatives.iter().enumerate() {
        if i > 0 {
            out.push('|');
        }
        for (j, element) in sequence.elements.iter().enumerate() {
            if j > 0 {
                out.push(' ');
            }
            write_atomic(out, &element.element);
        }
    }
}

fn write_codepoints(out: &mut String, points: impl Iterator<Item = u32>) {
    for (i, point) in points.enumerate() {
        if i > 0 {
            out.push('.');
        }
        out.push_str(&format!("{point:x}"));
    }
}

fn wrap(out: &mut String, tag: &str, body: &RuleBody) {
    out.push_str(tag);
    out.push('(');
    write_body(out, body);
    out.push(')');
}

fn write_atomic(out: &mut String, element: &AtomicElement) {
    match &element.kind {
        ElementKind::Terminal(text) => {
            out.push_str("t(");
            write_codepoints(out, text.points().map(crate::source::SourcePoint::value));
            out.push(')');
        }
        ElementKind::Error(text) => {
            out.push_str("e(");
            write_codepoints(out, text.chars().map(u32::from));
            out.push(')');
        }
        ElementKind::RuleRef { namespace, name } => {
            out.push_str("r(");
            if let Some(namespace) = namespace {
                out.push_str(namespace);
                out.push('.');
            }
            out.push_str(name);
            out.push(')');
        }
        ElementKind::Replay { name } => {
            out.push_str("y(");
            out.push_str(name);
            out.push(')');
        }
        ElementKind::Group(body) => wrap(out, "g", body),
        ElementKind::Optional(body) => wrap(out, "o", body),
        ElementKind::Repeat(body) => wrap(out, "z", body),
        ElementKind::CaptureScope(body) => wrap(out, "k", body),
        // #700: m(...) / n(message,...) COMMIT, l(label,...) LABEL, h(g(..),g(..),labels) CATCH.
        ElementKind::Commit {
            body,
            message: None,
        } => wrap(out, "m", body),
        ElementKind::Commit {
            body,
            message: Some(message),
        } => {
            out.push_str("n(");
            write_codepoints(out, message.chars().map(u32::from));
            out.push(',');
            write_body(out, body);
            out.push(')');
        }
        ElementKind::Label { label, body } => {
            out.push_str("l(");
            out.push_str(label);
            out.push(',');
            write_body(out, body);
            out.push(')');
        }
        ElementKind::Catch { choice, operands } => {
            out.push_str("h(");
            wrap(out, "g", &operands.body(choice));
            out.push(',');
            wrap(out, "g", &operands.alternative(choice));
            for label in &operands.labels {
                out.push(',');
                out.push_str(label);
            }
            out.push(')');
        }
        ElementKind::OwnedCapture { name, body } => {
            out.push_str("c(");
            out.push_str(name);
            out.push(',');
            write_body(out, body);
            out.push(')');
        }
        ElementKind::OneOrMore(inner) => {
            out.push_str("p(");
            write_atomic(out, inner);
            out.push(')');
        }
        ElementKind::BoundedRepeat {
            element: inner,
            min,
            max,
        } => {
            out.push_str(&format!("b({min},"));
            match max {
                Some(max) if *max != i32::MAX as u32 => out.push_str(&max.to_string()),
                _ => out.push('*'),
            }
            out.push(',');
            write_atomic(out, inner);
            out.push(')');
        }
        ElementKind::Separated { element, separator } => {
            out.push_str("s(");
            write_atomic(out, element);
            out.push(',');
            write_atomic(out, separator);
            out.push(')');
        }
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
