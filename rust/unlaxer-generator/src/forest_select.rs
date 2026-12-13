//! Narrows a parse forest to one tree with `@precedence`, `@leftAssoc`, `@rightAssoc` and explicit
//! preferences, or reports where it stays ambiguous. It never picks the first candidate.
//! With `--names`, `@namePredicate` readings are narrowed by a declared name table (#1115).
//! See `docs/forest-selection.md`; Java's `org.unlaxer.dsl.tooling.ForestSelection` prints the same JSON.
use crate::forest::{ChildValue, Forest, Limits, Node, DERIVATION_CAP};
use crate::portability::quote;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt::Write;
use unlaxer_runtime::names::{self, Kind, Snapshot};
use unlaxer_ubnf::*;

const FREE: i64 = i64::MIN;
/// Where an operand stands in its operator: only a reading open toward the operator conflicts.
const NONE: u8 = 0;
const FIRST: u8 = 1;
const LAST: u8 = 2;

/// Operator annotations and preferences by rule name.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    /// Level and whether it is left associative.
    operators: HashMap<String, (i64, bool)>,
    prefer: HashMap<String, usize>,
    /// `@mapping` params, and those captured inside a repetition, by rule name.
    mappings: HashMap<String, (Vec<String>, HashSet<String>)>,
    /// `@namePredicate` by rule name.
    names: HashMap<String, NameRule>,
    /// `--claim R=L`: rule and literal, in command line order.
    claims: Vec<(String, String)>,
}

/// `@namePredicate(snapshot, version, name, kind)` of a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NameRule {
    snapshot: String,
    version: String,
    capture: String,
    kind: String,
}

/// The declared name tables of `--names`, by snapshot id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    snapshots: BTreeMap<String, Snapshot>,
}

/// A name read by a remaining reading of an `@namePredicate` rule. Fields are in the order of
/// `selection.names`; `found` is `type`, `value` or `unknown`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NameCheck {
    pub start: usize,
    pub end: usize,
    pub rule: String,
    pub snapshot: String,
    pub name: String,
    pub required: String,
    pub found: &'static str,
}

impl NameCheck {
    /// `[{"rule","snapshot","name","start","end","required","found"}...]`.
    pub fn to_json(checks: &[NameCheck]) -> String {
        let mut json = String::from("[");
        for (at, check) in checks.iter().enumerate() {
            let _ = write!(
                json,
                "{}{{\"rule\":{},\"snapshot\":{},\"name\":{},\"start\":{},\"end\":{},\"required\":{},\"found\":\"{}\"}}",
                if at == 0 { "" } else { "," },
                quote(&check.rule),
                quote(&check.snapshot),
                quote(&check.name),
                check.start,
                check.end,
                quote(&check.required),
                check.found
            );
        }
        json.push(']');
        json
    }
}

const MALFORMED: &str = "malformed name table";

/// Reads `{"snapshots":[{"id","version","types","values"}]}` with the runtime snapshot checks.
pub fn names(json: &str) -> Result<Names, String> {
    let document: serde_json::Value =
        serde_json::from_str(json).map_err(|_| MALFORMED.to_owned())?;
    let strings = |value: &serde_json::Value| -> Result<Vec<String>, String> {
        value
            .as_array()
            .ok_or(MALFORMED)?
            .iter()
            .map(|item| item.as_str().map(str::to_owned).ok_or(MALFORMED.to_owned()))
            .collect()
    };
    let object = document.as_object().ok_or(MALFORMED)?;
    if object.len() != 1 {
        return Err(MALFORMED.into());
    }
    let mut read = vec![];
    for snapshot in object
        .get("snapshots")
        .and_then(serde_json::Value::as_array)
        .ok_or(MALFORMED)?
    {
        let fields = snapshot.as_object().ok_or(MALFORMED)?;
        let text = |key: &str| fields.get(key).and_then(serde_json::Value::as_str);
        let (Some(id), Some(version), Some(types), Some(values), 4) = (
            text("id"),
            text("version"),
            fields.get("types"),
            fields.get("values"),
            fields.len(),
        ) else {
            return Err(MALFORMED.into());
        };
        read.push((
            id.to_owned(),
            version.to_owned(),
            strings(types)?,
            strings(values)?,
        ));
    }
    let mut snapshots = vec![];
    for (id, version, types, values) in read {
        let mut table = BTreeMap::new();
        for (kind, list) in [(Kind::Type, types), (Kind::Value, values)] {
            for name in list {
                if table.insert(name, kind).is_some() {
                    return Err("duplicate snapshot name".into());
                }
            }
        }
        snapshots.push(Snapshot::new(id, version, table)?);
    }
    names::bindings_of(&snapshots)?;
    Ok(Names {
        snapshots: snapshots
            .into_iter()
            .map(|snapshot| (snapshot.id().to_owned(), snapshot))
            .collect(),
    })
}

/// Every `@namePredicate`, in rule order, needs a snapshot of its id and version.
pub fn require(file: &UbnfFile, names: &Names) -> Result<(), String> {
    for rule in file.grammars.iter().flat_map(|grammar| &grammar.rules) {
        for annotation in &rule.annotations {
            if let AnnotationKind::NamePredicate {
                snapshot, version, ..
            } = &annotation.kind
            {
                if names
                    .snapshots
                    .get(snapshot)
                    .is_none_or(|found| found.version() != version)
                {
                    return Err(format!(
                        "missing name snapshot {snapshot}@{version} for {}",
                        rule.name
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The grammar without `@namePredicate`, to build the candidates that the name table narrows.
pub fn without_name_predicates(file: &UbnfFile) -> UbnfFile {
    let mut file = file.clone();
    for rule in file
        .grammars
        .iter_mut()
        .flat_map(|grammar| &mut grammar.rules)
    {
        rule.annotations
            .retain(|annotation| !matches!(annotation.kind, AnnotationKind::NamePredicate { .. }));
    }
    file
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// The chosen node and alternative (index into `alternatives`) of every tree node, in preorder.
    Selected(Vec<Pick>),
    /// Remaining trees, capped; `None` when infinitely many.
    Ambiguous {
        derivations: Option<u64>,
        ambiguities: Vec<Ambiguity>,
    },
    Excluded,
    Limit(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub node: usize,
    pub alternative: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ambiguity {
    /// `None` when more than one root remains.
    pub node: Option<usize>,
    pub rule: String,
    pub start: usize,
    pub end: usize,
    /// Remaining indexes into the node's `alternatives`, or into `roots`.
    pub alternatives: Vec<usize>,
}

/// Reads the operator annotations, or names the construct that cannot be selected with.
/// `prefer` holds rule names and choices in command line order.
pub fn rules(file: &UbnfFile, prefer: &[(String, usize)]) -> Result<Rules, String> {
    let mut rules = Rules::default();
    let Some(grammar) = file.grammars.first() else {
        return Ok(rules);
    };
    let mut by_level = HashMap::new();
    let mut choices = HashMap::new();
    for rule in &grammar.rules {
        let (mut left, mut right, mut levels) = (false, false, vec![]);
        for annotation in &rule.annotations {
            match &annotation.kind {
                AnnotationKind::LeftAssoc => left = true,
                AnnotationKind::RightAssoc => right = true,
                AnnotationKind::Precedence { level } => levels.push(*level),
                _ => {}
            }
        }
        let name = &rule.name;
        choices.insert(name.as_str(), rule.body.alternatives.len());
        let mut params = None;
        for annotation in &rule.annotations {
            if let AnnotationKind::Mapping { params: names, .. } = &annotation.kind {
                params = Some(names.clone());
            }
        }
        let predicates: Vec<NameRule> = rule
            .annotations
            .iter()
            .filter_map(|annotation| match &annotation.kind {
                AnnotationKind::NamePredicate {
                    snapshot,
                    version,
                    name,
                    kind,
                } => Some(NameRule {
                    snapshot: snapshot.clone(),
                    version: version.clone(),
                    capture: name.clone(),
                    kind: kind.clone(),
                }),
                _ => None,
            })
            .collect();
        if predicates.len() > 1 {
            return Err(format!("duplicate @namePredicate in {name}"));
        }
        if let Some(predicate) = predicates.into_iter().next() {
            if !["type", "value", "resolved"].contains(&predicate.kind.as_str()) {
                return Err(format!("@namePredicate kind in {name}"));
            }
            if !name_capture(grammar, &rule.body, &predicate.capture) {
                return Err(format!("@namePredicate capture in {name}"));
            }
            rules.names.insert(name.clone(), predicate);
        }
        if let Some(params) = params {
            let mut inside = HashSet::new();
            repeated_body(&rule.body, false, &mut inside);
            rules.mappings.insert(name.clone(), (params, inside));
        }
        if left && right {
            return Err(format!("@leftAssoc and @rightAssoc in {name}"));
        }
        if levels.len() > 1 {
            return Err(format!("duplicate @precedence in {name}"));
        }
        if levels == [i32::MIN] {
            return Err(format!("@precedence in {name}"));
        }
        if (left || right) && levels.is_empty() {
            let side = if left { "left" } else { "right" };
            return Err(format!("@{side}Assoc without @precedence in {name}"));
        }
        let Some(&level) = levels.first() else {
            continue;
        };
        if !left && !right {
            return Err(format!(
                "@precedence without @leftAssoc or @rightAssoc in {name}"
            ));
        }
        if *by_level.entry(level).or_insert(left) != left {
            return Err(format!("mixed associativity at level {level}"));
        }
        rules
            .operators
            .insert(name.clone(), (i64::from(level), left));
    }
    for (rule, choice) in prefer {
        match choices.get(rule.as_str()) {
            Some(count) if choice < count => {
                rules.prefer.insert(rule.clone(), *choice);
            }
            _ => return Err(format!("--prefer {rule}={choice}")),
        }
    }
    Ok(rules)
}

/// Every alternative captures `capture` exactly once, outermost, from a token or a literal.
fn name_capture(grammar: &GrammarDecl, body: &RuleBody, capture: &str) -> bool {
    body.alternatives.iter().all(|sequence| {
        let mut found = sequence
            .elements
            .iter()
            .filter(|element| element.capture.as_deref() == Some(capture));
        let token = |element: &AnnotatedElement| match &element.element.kind {
            ElementKind::Terminal(_) => true,
            ElementKind::RuleRef {
                namespace: None,
                name,
            } => grammar.tokens.iter().any(|token| token.name == *name),
            _ => false,
        };
        let mut nested = HashSet::new();
        for element in &sequence.elements {
            repeated(&element.element.kind, None, true, &mut nested);
        }
        matches!((found.next(), found.next()), (Some(element), None) if token(element))
            && !nested.contains(capture)
    })
}

/// Adds `--claim R=L`: where an `R` node reads the literal `L` at a position, readings of other
/// rules that read `L` there are dropped. `claims` holds rule names and literals in command line
/// order; a rule that has no outermost literal `L` cannot claim it.
pub fn claim(
    mut rules: Rules,
    file: &UbnfFile,
    claims: &[(String, String)],
) -> Result<Rules, String> {
    let declared = file
        .grammars
        .first()
        .map_or(&[][..], |grammar| &grammar.rules[..]);
    for (rule, literal) in claims {
        let found = declared.iter().find(|declared| declared.name == *rule).is_some_and(|declared| {
            declared.body.alternatives.iter().any(|sequence| {
                sequence.elements.iter().any(|element| {
                    matches!(&element.element.kind, ElementKind::Terminal(text) if *text == literal.as_str())
                })
            })
        });
        if !found {
            return Err(format!("--claim {rule}={literal}"));
        }
        rules.claims.push((rule.clone(), literal.clone()));
    }
    Ok(rules)
}

fn repeated_body(body: &RuleBody, inside: bool, out: &mut HashSet<String>) {
    for sequence in &body.alternatives {
        for element in &sequence.elements {
            repeated(&element.element.kind, element.capture.as_ref(), inside, out);
        }
    }
}

/// Captures written inside `{ }`, `+`, `{n,m}` or `%`.
fn repeated(
    element: &ElementKind,
    capture: Option<&String>,
    inside: bool,
    out: &mut HashSet<String>,
) {
    if let (true, Some(capture)) = (inside, capture) {
        out.insert(capture.clone());
    }
    match element {
        ElementKind::Group(body) | ElementKind::Optional(body) => repeated_body(body, inside, out),
        ElementKind::Repeat(body) => repeated_body(body, true, out),
        ElementKind::OneOrMore(element) | ElementKind::BoundedRepeat { element, .. } => {
            repeated(&element.kind, None, true, out);
        }
        ElementKind::Separated { element, separator } => {
            repeated(&element.kind, None, true, out);
            repeated(&separator.kind, None, true, out);
        }
        _ => {}
    }
}

/// Selects one tree, or reports the outermost places where several remain.
pub fn select(rules: &Rules, forest: &Forest, limits: Limits) -> Selection {
    select_named(rules, forest, limits, None, "").0
}

/// `select` that also drops `@namePredicate` readings whose name has the other kind in `names`.
/// A tree that reads a name missing from the table is never selected. Returns the names read by
/// the remaining trees, sorted and without duplicates.
pub fn select_named(
    rules: &Rules,
    forest: &Forest,
    limits: Limits,
    names: Option<&Names>,
    input: &str,
) -> (Selection, Vec<NameCheck>) {
    Selector {
        rules,
        nodes: &forest.nodes,
        names,
        chars: input.chars().collect(),
        checks: vec![],
        check_ids: HashMap::new(),
        claimed: claimed(rules, forest),
        states: vec![],
        ids: HashMap::new(),
        readings: vec![],
        productive: vec![],
        kept: vec![],
    }
    .run(&forest.roots, limits)
}

/// Where the nodes of each claiming rule read the claimed literal, in the whole forest.
fn claimed<'a>(rules: &'a Rules, forest: &Forest) -> Vec<(&'a str, &'a str, HashSet<usize>)> {
    rules
        .claims
        .iter()
        .map(|(rule, literal)| {
            let mut at = HashSet::new();
            for node in forest
                .nodes
                .iter()
                .filter(|node| node.kind == "rule" && node.rule == *rule)
            {
                for alternative in &node.alternatives {
                    for child in &alternative.children {
                        if let ChildValue::Literal { text, start, .. } = &child.value {
                            if text == literal {
                                at.insert(*start);
                            }
                        }
                    }
                }
            }
            (rule.as_str(), literal.as_str(), at)
        })
        .collect()
}

/// A node read as an operand at a side, under a lower bound on the level of its reading.
type State = (usize, i64, u8);

/// A reading allowed under the bound: its alternative and the states of its node children.
struct Reading {
    alternative: usize,
    children: Vec<usize>,
    /// The name it reads, an index into `checks`.
    check: Option<usize>,
}

struct Selector<'a> {
    rules: &'a Rules,
    nodes: &'a [Node],
    names: Option<&'a Names>,
    chars: Vec<char>,
    checks: Vec<NameCheck>,
    check_ids: HashMap<NameCheck, usize>,
    /// `--claim`: the rule, the literal and where nodes of the rule read it.
    claimed: Vec<(&'a str, &'a str, HashSet<usize>)>,
    states: Vec<State>,
    ids: HashMap<State, usize>,
    readings: Vec<Vec<Reading>>,
    productive: Vec<bool>,
    /// Readings whose children are all productive, after `--prefer`.
    kept: Vec<Vec<Reading>>,
}

impl Selector<'_> {
    fn run(mut self, forest_roots: &[usize], limits: Limits) -> (Selection, Vec<NameCheck>) {
        let roots: Vec<usize> = forest_roots
            .iter()
            .map(|&root| self.state((root, FREE, NONE)))
            .collect();
        let mut id = 0;
        while id < self.states.len() {
            let readings = self.readings(self.states[id]);
            self.readings.push(readings);
            id += 1;
        }
        self.productive();
        self.kept = (0..self.states.len()).map(|id| self.keep(id)).collect();
        let live: Vec<usize> = (0..roots.len())
            .filter(|&index| self.productive[roots[index]])
            .collect();
        if live.is_empty() {
            return (Selection::Excluded, vec![]);
        }
        let checks = self.checked(&roots, &live);
        let derivations = self.count(&roots, &live);
        let selection = if derivations == Some(1) && checks.iter().all(|c| c.found != "unknown") {
            self.picks(roots[live[0]], limits)
        } else if derivations == Some(1) {
            Selection::Ambiguous {
                derivations,
                ambiguities: vec![],
            }
        } else {
            Selection::Ambiguous {
                derivations,
                ambiguities: self.ambiguities(forest_roots, &roots, &live),
            }
        };
        (selection, checks)
    }

    /// Whether the reading reads a literal at a position that a node of another rule claims.
    fn claims_away(&self, node: &Node, children: &[crate::forest::Child]) -> bool {
        self.claimed.iter().any(|(rule, literal, at)| {
            node.rule != *rule
                && children.iter().any(|child| {
                    matches!(&child.value, ChildValue::Literal { text, start, .. }
                        if text == literal && at.contains(start))
                })
        })
    }

    /// The names read by the trees under the live roots.
    fn checked(&self, roots: &[usize], live: &[usize]) -> Vec<NameCheck> {
        let mut reached = HashSet::new();
        let mut pending: Vec<usize> = live.iter().map(|&index| roots[index]).collect();
        let mut found = std::collections::BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !reached.insert(id) {
                continue;
            }
            for reading in &self.kept[id] {
                if let Some(check) = reading.check {
                    found.insert(&self.checks[check]);
                }
                pending.extend(&reading.children);
            }
        }
        found.into_iter().cloned().collect()
    }

    /// The name that an `@namePredicate` reading reads, or `Err` when the table has it with the
    /// other kind.
    fn check(
        &mut self,
        node: &Node,
        children: &[crate::forest::Child],
    ) -> Result<Option<usize>, ()> {
        let (Some(names), true) = (self.names, node.kind == "rule") else {
            return Ok(None);
        };
        let Some(predicate) = self.rules.names.get(&node.rule) else {
            return Ok(None);
        };
        let spelled = children
            .iter()
            .find(|child| child.capture.as_deref() == Some(predicate.capture.as_str()))
            .and_then(|child| match &child.value {
                ChildValue::Token { start, end, .. } => {
                    Some((self.chars[*start..*end].iter().collect(), *start, *end))
                }
                ChildValue::Literal { text, start, end } => Some((text.clone(), *start, *end)),
                ChildValue::Node(_) => None,
            });
        let Some((name, start, end)) = spelled else {
            return Ok(None);
        };
        let table = names
            .snapshots
            .get(&predicate.snapshot)
            .filter(|snapshot| snapshot.version() == predicate.version);
        let found = match table.and_then(|snapshot| snapshot.lookup(&name)) {
            Some(Kind::Type) => "type",
            Some(Kind::Value) => "value",
            None => "unknown",
        };
        if matches!(
            (predicate.kind.as_str(), found),
            ("type", "value") | ("value", "type")
        ) {
            return Err(());
        }
        let check = NameCheck {
            start,
            end,
            rule: node.rule.clone(),
            snapshot: predicate.snapshot.clone(),
            name,
            required: predicate.kind.clone(),
            found,
        };
        let next = self.checks.len();
        let id = *self.check_ids.entry(check.clone()).or_insert(next);
        if id == next {
            self.checks.push(check);
        }
        Ok(Some(id))
    }

    fn state(&mut self, state: State) -> usize {
        if let Some(&id) = self.ids.get(&state) {
            return id;
        }
        self.ids.insert(state, self.states.len());
        self.states.push(state);
        self.states.len() - 1
    }

    fn rule_child(&self, value: &ChildValue) -> Option<usize> {
        match value {
            ChildValue::Node(id) if self.nodes[*id].kind == "rule" => Some(*id),
            _ => None,
        }
    }

    /// Readings of the node that the bound allows, discovering their child states.
    fn readings(&mut self, (node, bound, side): State) -> Vec<Reading> {
        let nodes = self.nodes;
        let node = &nodes[node];
        let rule = node.kind == "rule";
        let operator = if rule {
            self.rules.operators.get(&node.rule).copied()
        } else {
            None
        };
        let mut result = vec![];
        for (index, alternative) in node.alternatives.iter().enumerate() {
            let children = &alternative.children;
            let Ok(check) = self.check(node, children) else {
                continue;
            };
            if self.claims_away(node, children) {
                continue;
            }
            let last = children.len().saturating_sub(1);
            let is_rule = |at: usize| self.rule_child(&children[at].value).is_some();
            let (mut first, mut end) = (FREE, FREE);
            let unit = rule && children.len() == 1 && is_rule(0);
            if unit {
                first = bound;
            } else if let Some((level, left)) = operator {
                if children.len() >= 2 && (is_rule(0) || is_rule(last)) {
                    let open = match side {
                        FIRST => is_rule(last),
                        LAST => is_rule(0),
                        _ => false,
                    };
                    if open && level < bound {
                        continue;
                    }
                    first = if left { level } else { level + 1 };
                    end = if left { level + 1 } else { level };
                }
            }
            let mut states = vec![];
            for (at, child) in children.iter().enumerate() {
                let ChildValue::Node(id) = child.value else {
                    continue;
                };
                let operand = self.rule_child(&child.value).is_some();
                let place = if unit {
                    (first, side)
                } else if operand && at == 0 && first != FREE {
                    (first, FIRST)
                } else if operand && at == last && end != FREE {
                    (end, LAST)
                } else {
                    (FREE, NONE)
                };
                states.push(self.state((id, place.0, place.1)));
            }
            result.push(Reading {
                alternative: index,
                children: states,
                check,
            });
        }
        result
    }

    /// States with at least one finite tree: the least fixed point.
    fn productive(&mut self) {
        let count = self.states.len();
        self.productive = vec![false; count];
        let mut parents: Vec<Vec<(usize, usize)>> = vec![vec![]; count];
        let mut missing: Vec<Vec<usize>> = Vec::with_capacity(count);
        let mut ready = VecDeque::new();
        for id in 0..count {
            let mut counts = vec![];
            for (index, reading) in self.readings[id].iter().enumerate() {
                counts.push(reading.children.len());
                for &child in &reading.children {
                    parents[child].push((id, index));
                }
                if reading.children.is_empty() && !self.productive[id] {
                    self.productive[id] = true;
                    ready.push_back(id);
                }
            }
            missing.push(counts);
        }
        while let Some(id) = ready.pop_front() {
            for &(parent, index) in &parents[id] {
                missing[parent][index] -= 1;
                if missing[parent][index] == 0 && !self.productive[parent] {
                    self.productive[parent] = true;
                    ready.push_back(parent);
                }
            }
        }
    }

    fn keep(&self, id: usize) -> Vec<Reading> {
        let result: Vec<&Reading> = self.readings[id]
            .iter()
            .filter(|reading| reading.children.iter().all(|&child| self.productive[child]))
            .collect();
        let node = &self.nodes[self.states[id].0];
        let choice = if node.kind == "rule" {
            self.rules.prefer.get(&node.rule)
        } else {
            None
        };
        let preferred: Vec<&Reading> = match choice {
            Some(&choice) => result
                .iter()
                .copied()
                .filter(|reading| node.alternatives[reading.alternative].choice == choice)
                .collect(),
            None => vec![],
        };
        let chosen = if preferred.is_empty() {
            result
        } else {
            preferred
        };
        chosen
            .into_iter()
            .map(|reading| Reading {
                alternative: reading.alternative,
                children: reading.children.clone(),
                check: reading.check,
            })
            .collect()
    }

    /// Trees under the live roots, or `None` when a reachable state contains itself.
    fn count(&self, roots: &[usize], live: &[usize]) -> Option<u64> {
        let mut reached = HashSet::new();
        let mut pending = VecDeque::new();
        for &index in live {
            if reached.insert(roots[index]) {
                pending.push_back(roots[index]);
            }
        }
        while let Some(id) = pending.pop_front() {
            for reading in &self.kept[id] {
                for &child in &reading.children {
                    if reached.insert(child) {
                        pending.push_back(child);
                    }
                }
            }
        }
        let mut parents: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut waiting = HashMap::new();
        let mut ready = VecDeque::new();
        for &id in &reached {
            let children: HashSet<usize> = self.kept[id]
                .iter()
                .flat_map(|reading| reading.children.iter().copied())
                .collect();
            for &child in &children {
                parents.entry(child).or_default().push(id);
            }
            waiting.insert(id, children.len());
            if children.is_empty() {
                ready.push_back(id);
            }
        }
        let mut counts: HashMap<usize, u64> = HashMap::new();
        while let Some(id) = ready.pop_front() {
            let mut sum = 0u64;
            for reading in &self.kept[id] {
                let mut product = 1u64;
                for child in &reading.children {
                    product = DERIVATION_CAP.min(product * counts[child]);
                }
                sum = DERIVATION_CAP.min(sum + product);
            }
            counts.insert(id, sum);
            for &parent in parents.get(&id).into_iter().flatten() {
                let left = waiting.get_mut(&parent).expect("reached parent");
                *left -= 1;
                if *left == 0 {
                    ready.push_back(parent);
                }
            }
        }
        if counts.len() != reached.len() {
            return None;
        }
        Some(live.iter().fold(0, |total, &index| {
            DERIVATION_CAP.min(total + counts[&roots[index]])
        }))
    }

    fn picks(&self, root: usize, limits: Limits) -> Selection {
        let mut picks = vec![];
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            if picks.len() == limits.alternatives {
                return Selection::Limit("alternatives");
            }
            let reading = &self.kept[id][0];
            picks.push(Pick {
                node: self.states[id].0,
                alternative: reading.alternative,
            });
            pending.extend(reading.children.iter().rev());
        }
        Selection::Selected(picks)
    }

    /// The first states, from the roots and left to right, where more than one reading remains.
    fn ambiguities(
        &self,
        forest_roots: &[usize],
        roots: &[usize],
        live: &[usize],
    ) -> Vec<Ambiguity> {
        if live.len() > 1 {
            let first = &self.nodes[forest_roots[live[0]]];
            let end = live
                .iter()
                .map(|&index| self.nodes[forest_roots[index]].end)
                .max()
                .unwrap_or(0);
            return vec![Ambiguity {
                node: None,
                rule: first.rule.clone(),
                start: first.start,
                end,
                alternatives: live.to_vec(),
            }];
        }
        let mut result = vec![];
        let mut seen = HashSet::new();
        let mut pending = vec![roots[live[0]]];
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let remaining = &self.kept[id];
            if remaining.len() > 1 {
                let node_id = self.states[id].0;
                let node = &self.nodes[node_id];
                result.push(Ambiguity {
                    node: Some(node_id),
                    rule: node.rule.clone(),
                    start: node.start,
                    end: node.end,
                    alternatives: remaining
                        .iter()
                        .map(|reading| reading.alternative)
                        .collect(),
                });
                continue;
            }
            pending.extend(remaining[0].children.iter().rev());
        }
        result
    }
}

/// The value of a selected tree in the shape of the `@mapping` types: type name, fields in `params`
/// order, one value or a list. Values are kept in an arena; `root` indexes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedValue {
    pub root: usize,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `rule` is the rule that was read, when several rules share the type.
    Mapped {
        type_name: String,
        rule: String,
        start: usize,
        end: usize,
        fields: Vec<Field>,
    },
    /// Source from the first token to the last; start and end are code points.
    Text {
        text: String,
        start: usize,
        end: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field {
    /// At most one value, an index into the arena.
    One(String, Option<usize>),
    Many(String, Vec<usize>),
}

fn children(nodes: &[Node], pick: Pick) -> &[crate::forest::Child] {
    &nodes[pick.node].alternatives[pick.alternative].children
}

/// Builds the typed value of `Selection::Selected` bottom-up, without recursion.
/// See `docs/forest-selection.md`.
pub fn value(rules: &Rules, forest: &Forest, picks: &[Pick], input: &str) -> TypedValue {
    let nodes = &forest.nodes;
    let count = picks.len();
    let mut below: Vec<Vec<Option<usize>>> = vec![vec![]; count];
    below[0] = vec![None; children(nodes, picks[0]).len()];
    let mut open = vec![(0usize, 0usize)];
    let mut next = 1;
    while let Some((pick, at)) = open.last_mut() {
        let list = children(nodes, picks[*pick]);
        if *at == list.len() {
            open.pop();
            continue;
        }
        let (parent, index) = (*pick, *at);
        *at += 1;
        if let ChildValue::Node(_) = list[index].value {
            below[parent][index] = Some(next);
            below[next] = vec![None; children(nodes, picks[next]).len()];
            open.push((next, 0));
            next += 1;
        }
    }
    let mut offsets = vec![0];
    offsets.extend(input.char_indices().skip(1).map(|(index, _)| index));
    offsets.push(input.len());
    offsets.truncate(input.chars().count() + 1);
    let text = |values: &mut Vec<Value>, start: usize, end: usize| {
        values.push(Value::Text {
            text: input[offsets[start]..offsets[end]].to_owned(),
            start,
            end,
        });
        values.len() - 1
    };
    let mut spans = vec![(0usize, 0usize); count];
    let mut empty = vec![false; count];
    let mut value = vec![None; count];
    let mut mapped: Vec<Option<usize>> = vec![None; count];
    let mut values = vec![];
    for pick in (0..count).rev() {
        let node = &nodes[picks[pick].node];
        let list = children(nodes, picks[pick]);
        let mut span: Option<(usize, usize)> = None;
        for (at, child) in list.iter().enumerate() {
            let found = match &child.value {
                ChildValue::Literal { start, end, .. } | ChildValue::Token { start, end, .. } => {
                    Some((*start, *end))
                }
                ChildValue::Node(_) => {
                    let inner = below[pick][at].expect("node child pick");
                    (!empty[inner]).then_some(spans[inner])
                }
            };
            if let Some((start, end)) = found {
                span = Some((span.map_or(start, |(first, _)| first), end));
            }
        }
        empty[pick] = span.is_none();
        spans[pick] = span.unwrap_or((node.end, node.end));
        mapped[pick] = below[pick]
            .iter()
            .flatten()
            .find_map(|&inner| mapped[inner]);
        if node.kind != "rule" {
            continue;
        }
        let mapping = node
            .type_name
            .as_ref()
            .and_then(|_| rules.mappings.get(&node.rule));
        let Some((params, many)) = mapping else {
            value[pick] = Some(match mapped[pick] {
                Some(id) => id,
                None => text(&mut values, spans[pick].0, spans[pick].1),
            });
            continue;
        };
        let mut captured: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut walk = vec![(pick, 0usize)];
        while let Some((owner, at)) = walk.last_mut() {
            let list = children(nodes, picks[*owner]);
            if *at == list.len() {
                walk.pop();
                continue;
            }
            let (owner, index) = (*owner, *at);
            *at += 1;
            let child = &list[index];
            let inner = below[owner][index];
            let anonymous = inner.is_some_and(|inner| nodes[picks[inner].node].kind != "rule");
            if let Some(name) = child
                .capture
                .as_deref()
                .filter(|name| params.iter().any(|p| p == name))
            {
                let id = match (&child.value, inner) {
                    (
                        ChildValue::Literal { start, end, .. }
                        | ChildValue::Token { start, end, .. },
                        _,
                    ) => text(&mut values, *start, *end),
                    (_, Some(inner)) if anonymous => {
                        text(&mut values, spans[inner].0, spans[inner].1)
                    }
                    (_, inner) => value[inner.expect("node child pick")].expect("rule value"),
                };
                captured.entry(name).or_default().push(id);
            }
            if anonymous {
                walk.push((inner.expect("anonymous pick"), 0));
            }
        }
        let fields = params
            .iter()
            .map(|param| {
                let ids = captured.remove(param.as_str()).unwrap_or_default();
                if many.contains(param) {
                    Field::Many(param.clone(), ids)
                } else {
                    Field::One(param.clone(), ids.first().copied())
                }
            })
            .collect();
        values.push(Value::Mapped {
            type_name: node.type_name.clone().expect("mapped type"),
            rule: node.rule.clone(),
            start: spans[pick].0,
            end: spans[pick].1,
            fields,
        });
        value[pick] = Some(values.len() - 1);
        mapped[pick] = value[pick];
    }
    TypedValue {
        root: value[0].expect("root value"),
        values,
    }
}

impl TypedValue {
    /// Nested values, written with an explicit stack of pending values and raw text.
    pub fn to_json(&self) -> String {
        enum Task {
            Raw(String),
            Value(usize),
        }
        let mut json = String::new();
        let mut pending = vec![Task::Value(self.root)];
        while let Some(task) = pending.pop() {
            let id = match task {
                Task::Raw(raw) => {
                    json.push_str(&raw);
                    continue;
                }
                Task::Value(id) => id,
            };
            match &self.values[id] {
                Value::Text { text, start, end } => {
                    let _ = write!(
                        json,
                        "{{\"text\":{},\"start\":{start},\"end\":{end}}}",
                        quote(text)
                    );
                }
                Value::Mapped {
                    type_name,
                    rule,
                    start,
                    end,
                    fields,
                } => {
                    let _ = write!(
                        json,
                        "{{\"type\":{},\"rule\":{},\"start\":{start},\"end\":{end},\"fields\":{{",
                        quote(type_name),
                        quote(rule)
                    );
                    let mut tasks = vec![];
                    for (at, field) in fields.iter().enumerate() {
                        let comma = if at == 0 { "" } else { "," };
                        match field {
                            Field::One(name, value) => {
                                tasks.push(Task::Raw(format!("{comma}{}:", quote(name))));
                                tasks.push(match value {
                                    Some(id) => Task::Value(*id),
                                    None => Task::Raw("null".into()),
                                });
                            }
                            Field::Many(name, ids) => {
                                tasks.push(Task::Raw(format!("{comma}{}:[", quote(name))));
                                for (index, id) in ids.iter().enumerate() {
                                    if index > 0 {
                                        tasks.push(Task::Raw(",".into()));
                                    }
                                    tasks.push(Task::Value(*id));
                                }
                                tasks.push(Task::Raw("]".into()));
                            }
                        }
                    }
                    tasks.push(Task::Raw("}}".into()));
                    pending.extend(tasks.into_iter().rev());
                }
            }
        }
        json
    }
}

impl Selection {
    /// The `selection` member. Trees are written with an explicit stack, without deep recursion.
    pub fn to_json(&self, forest: &Forest) -> String {
        let mut json = String::from("{\"status\":");
        match self {
            Self::Selected(picks) => {
                json.push_str("\"selected\",\"tree\":");
                write_tree(&mut json, &forest.nodes, picks);
            }
            Self::Ambiguous {
                derivations,
                ambiguities,
            } => {
                json.push_str("\"ambiguous\",\"derivations\":");
                match derivations {
                    Some(count) => {
                        let _ = write!(json, "{count}");
                    }
                    None => json.push_str("\"infinite\""),
                }
                json.push_str(",\"ambiguities\":[");
                for (at, ambiguity) in ambiguities.iter().enumerate() {
                    let node = ambiguity
                        .node
                        .map_or_else(|| "null".to_owned(), |node| node.to_string());
                    let alternatives: Vec<String> = ambiguity
                        .alternatives
                        .iter()
                        .map(ToString::to_string)
                        .collect();
                    let _ = write!(
                        json,
                        "{}{{\"node\":{node},\"rule\":{},\"start\":{},\"end\":{},\"candidates\":{},\"alternatives\":[{}]}}",
                        if at == 0 { "" } else { "," },
                        quote(&ambiguity.rule),
                        ambiguity.start,
                        ambiguity.end,
                        ambiguity.alternatives.len(),
                        alternatives.join(",")
                    );
                }
                json.push(']');
            }
            Self::Excluded => json.push_str("\"excluded\""),
            Self::Limit(limit) => {
                let _ = write!(json, "\"limit\",\"limit\":\"{limit}\"");
            }
        }
        json.push('}');
        json
    }
}

fn write_tree(json: &mut String, nodes: &[Node], picks: &[Pick]) {
    let start = |json: &mut String, pick: Pick| {
        let node = &nodes[pick.node];
        let _ = write!(
            json,
            "{{\"node\":{},\"kind\":\"{}\",\"rule\":{},\"type\":{},\"start\":{},\"end\":{},\"alternative\":{},\"choice\":{},\"children\":[",
            pick.node,
            node.kind,
            quote(&node.rule),
            node.type_name.as_deref().map_or("null".into(), quote),
            node.start,
            node.end,
            pick.alternative,
            node.alternatives[pick.alternative].choice
        );
        (pick, 0usize)
    };
    let mut next = 0;
    let mut open = vec![start(json, picks[next])];
    next += 1;
    while let Some((pick, at)) = open.last_mut() {
        let children = &nodes[pick.node].alternatives[pick.alternative].children;
        if *at == children.len() {
            json.push_str("]}");
            open.pop();
            if !open.is_empty() {
                json.push('}');
            }
            continue;
        }
        let child = &children[*at];
        let _ = write!(
            json,
            "{}{{\"capture\":{},",
            if *at == 0 { "" } else { "," },
            child.capture.as_deref().map_or("null".into(), quote)
        );
        *at += 1;
        match &child.value {
            ChildValue::Node(_) => {
                json.push_str("\"tree\":");
                let frame = start(json, picks[next]);
                next += 1;
                open.push(frame);
            }
            ChildValue::Literal { text, start, end } => {
                let _ = write!(
                    json,
                    "\"literal\":{},\"start\":{start},\"end\":{end}}}",
                    quote(text)
                );
            }
            ChildValue::Token { name, start, end } => {
                let _ = write!(
                    json,
                    "\"token\":{},\"start\":{start},\"end\":{end}}}",
                    quote(name)
                );
            }
        }
    }
}
