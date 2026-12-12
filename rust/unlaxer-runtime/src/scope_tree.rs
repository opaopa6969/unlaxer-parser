//! Immutable scope snapshot of one committed parse: what the parse-time [`ScopeStore`] knew, kept
//! with the regions it applied to. It reads only the committed CST, so a branch the parser rolled
//! back never contributes and the snapshot outlives the parse.
//!
//! [`ScopeStore`]: crate::ScopeStore
use crate::{Expr, Rule, RuleEffects, ScopeMode, Span, Tree, RECOVERY_ERROR_RULE};
use std::collections::BTreeMap;

/// The grammar rule occurrence which produced an event. Its span is the span of the AST node the
/// rule maps to, so evaluators correlate typed nodes by rule name and span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    pub rule: &'static str,
    pub span: Span,
}

/// One `@scopeTree` occurrence. Scope 0 is the global scope, without a parent or an owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub parent: Option<usize>,
    pub mode: Option<ScopeMode>,
    pub owner: Option<Owner>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    /// The trimmed capture in Unicode scalars of the original source.
    pub span: Span,
    pub scope: usize,
    pub owner: Owner,
    /// First offset at which the completed declaration is in force.
    pub visible_from: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub name: String,
    pub span: Span,
    pub scope: usize,
    /// Index into [`ScopeTree::bindings`]; `None` is an unbound name.
    pub binding: Option<usize>,
    pub owner: Owner,
}

/// Scopes in entry order, bindings and references in parse-event order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeTree {
    scopes: Vec<Scope>,
    /// Visible extent of each scope: the owner without surrounding U+0000..U+0020.
    extents: Vec<Span>,
    bindings: Vec<Binding>,
    references: Vec<Reference>,
}

/// A typed AST with the scope snapshot of the same parse.
#[derive(Debug, Clone, PartialEq)]
pub struct Scoped<T> {
    pub ast: T,
    pub scopes: ScopeTree,
}

impl ScopeTree {
    /// Rebuilds the parse-time events from the committed tree of `grammar`.
    pub fn of(grammar: &[Rule], tree: &Tree) -> Result<Self, String> {
        tree.validate_structure().map_err(str::to_owned)?;
        Builder::new(grammar, tree).build()
    }

    pub fn scopes(&self) -> &[Scope] {
        &self.scopes
    }
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }
    pub fn references(&self) -> &[Reference] {
        &self.references
    }

    /// References which no declaration in force at that point binds.
    pub fn unbound(&self) -> impl Iterator<Item = &Reference> {
        self.references.iter().filter(|r| r.binding.is_none())
    }

    /// The innermost scope containing a source offset.
    pub fn scope_at(&self, offset: usize) -> usize {
        // Scopes are numbered in entry order, so a nested scope follows the scopes around it.
        (0..self.scopes.len())
            .rev()
            .find(|&id| self.contains(id, offset))
            .unwrap_or(0)
    }

    /// Bindings in force at a source offset, ordered by name: a nested scope shadows the scopes
    /// around it, and a later declaration replaces an earlier one of the same scope.
    pub fn visible_at(&self, offset: usize) -> Vec<&Binding> {
        let mut found = BTreeMap::<&str, &Binding>::new();
        let mut scope = Some(self.scope_at(offset));
        while let Some(id) = scope {
            let mut own = BTreeMap::<&str, &Binding>::new();
            for binding in &self.bindings {
                if binding.scope == id && binding.visible_from <= offset {
                    own.insert(&binding.name, binding);
                }
            }
            for (name, binding) in own {
                found.entry(name).or_insert(binding);
            }
            scope = self.scopes[id].parent;
        }
        found.into_values().collect()
    }

    /// The reference whose name covers a source offset, including the offset just after it.
    pub fn reference_at(&self, offset: usize) -> Option<&Reference> {
        self.references
            .iter()
            .find(|r| r.span.start <= offset && offset <= r.span.end)
    }

    /// The binding a name at this offset denotes: a reference's target, or the declaration itself.
    pub fn binding_at(&self, offset: usize) -> Option<&Binding> {
        if let Some(reference) = self.reference_at(offset) {
            return reference.binding.map(|id| &self.bindings[id]);
        }
        self.bindings
            .iter()
            .find(|b| b.span.start <= offset && offset <= b.span.end)
    }

    /// The scope opened by the rule occurrence a typed node came from.
    pub fn opened_by(&self, rule: &str, span: Span) -> Option<usize> {
        self.scopes.iter().position(|scope| {
            scope
                .owner
                .is_some_and(|owner| owner.rule == rule && owner.span == span)
        })
    }

    /// Bindings declared by the rule occurrence a typed node came from.
    pub fn declared_by<'a>(
        &'a self,
        rule: &'a str,
        span: Span,
    ) -> impl Iterator<Item = &'a Binding> {
        self.bindings
            .iter()
            .filter(move |b| b.owner.rule == rule && b.owner.span == span)
    }

    /// References made by the rule occurrence a typed node came from.
    pub fn referenced_by<'a>(
        &'a self,
        rule: &'a str,
        span: Span,
    ) -> impl Iterator<Item = &'a Reference> {
        self.references
            .iter()
            .filter(move |r| r.owner.rule == rule && r.owner.span == span)
    }

    fn contains(&self, scope: usize, offset: usize) -> bool {
        let whole = self.extents[0];
        let extent = self.extents[scope];
        // A scope covering the whole text also owns the trivia around it.
        scope == 0 || extent == whole || (extent.start <= offset && offset < extent.end)
    }
}

struct Builder<'a> {
    tree: &'a Tree,
    chars: Vec<char>,
    rules: Vec<(&'static str, Option<&'a RuleEffects>)>,
    snapshot: ScopeTree,
    /// Innermost-last names of the open scopes; the first entry is the global scope.
    open: Vec<(usize, BTreeMap<String, usize>)>,
}

impl<'a> Builder<'a> {
    fn new(grammar: &'a [Rule], tree: &'a Tree) -> Self {
        let mut builder = Self {
            tree,
            chars: tree.source.chars().collect(),
            rules: grammar
                .iter()
                .map(|rule| (rule.name, effects(&rule.expression)))
                .collect(),
            snapshot: ScopeTree {
                scopes: vec![Scope {
                    parent: None,
                    mode: None,
                    owner: None,
                }],
                extents: Vec::new(),
                bindings: Vec::new(),
                references: Vec::new(),
            },
            open: vec![(0, BTreeMap::new())],
        };
        let whole = builder.trim(tree.nodes[tree.root].span);
        builder.snapshot.extents.push(whole);
        builder
    }

    fn build(mut self) -> Result<ScopeTree, String> {
        let mut visited = vec![false; self.tree.nodes.len()];
        let mut pending = vec![(self.tree.root, false)];
        while let Some((id, leaving)) = pending.pop() {
            let effects = self.effects(id);
            if leaving {
                if let Some((rule, effects)) = effects {
                    self.leave(id, rule, effects);
                }
                continue;
            }
            if std::mem::replace(&mut visited[id], true) {
                return Err("E-SCOPE-CST: a CST node occurs twice".into());
            }
            if let Some((rule, effects)) = effects {
                self.enter(id, rule, effects);
            }
            pending.push((id, true));
            pending.extend(
                self.tree.nodes[id]
                    .children
                    .iter()
                    .rev()
                    .map(|&child| (child, false)),
            );
        }
        Ok(self.snapshot)
    }

    /// The effects of a rule occurrence, unless recovery replaced the rule.
    fn effects(&self, id: usize) -> Option<(&'static str, &'a RuleEffects)> {
        let node = &self.tree.nodes[id];
        let &(rule, effects) = self.rules.get(node.rule)?;
        let effects = effects?;
        if let [only] = node.children[..] {
            let only = &self.tree.nodes[only];
            if only.rule == RECOVERY_ERROR_RULE
                && only.span == node.span
                && node.captures.is_empty()
            {
                return None;
            }
        }
        Some((rule, effects))
    }

    fn enter(&mut self, id: usize, rule: &'static str, effects: &RuleEffects) {
        let Some(mode) = effects.scope_mode else {
            return;
        };
        let span = self.tree.nodes[id].span;
        let scope = self.snapshot.scopes.len();
        self.snapshot.scopes.push(Scope {
            parent: Some(self.scope()),
            mode: Some(mode),
            owner: Some(Owner { rule, span }),
        });
        let extent = self.trim(span);
        self.snapshot.extents.push(extent);
        self.open.push((scope, BTreeMap::new()));
    }

    fn leave(&mut self, id: usize, rule: &'static str, effects: &RuleEffects) {
        if effects.scope_mode.is_some() {
            self.open.pop();
        }
        let tree = self.tree;
        let node = &tree.nodes[id];
        let owner = Owner {
            rule,
            span: node.span,
        };
        if let Some(declaration) = &effects.declares {
            for (name, span) in self.names(id, declaration.symbol_capture) {
                let binding = Binding {
                    name: name.clone(),
                    span,
                    scope: self.scope(),
                    owner,
                    visible_from: self.trim(node.span).end,
                };
                let index = self.snapshot.bindings.len();
                self.snapshot.bindings.push(binding);
                self.open.last_mut().unwrap().1.insert(name, index);
            }
        }
        if let Some(target) = effects.backref {
            for (name, span) in self.names(id, target) {
                let binding = (self.open.iter().rev())
                    .find_map(|(_, names)| names.get(&name))
                    .copied();
                self.snapshot.references.push(Reference {
                    name,
                    span,
                    scope: self.scope(),
                    binding,
                    owner,
                });
            }
        }
    }

    fn scope(&self) -> usize {
        self.open.last().unwrap().0
    }

    fn names(&self, id: usize, capture: &str) -> Vec<(String, Span)> {
        (self.tree.nodes[id].captures.iter())
            .filter(|found| found.name == capture)
            .map(|found| self.trim(found.span))
            .filter(|span| span.start < span.end)
            .map(|span| (self.chars[span.start..span.end].iter().collect(), span))
            .collect()
    }

    /// Java String.trim: surrounding U+0000..U+0020. A blank span trims to its end.
    fn trim(&self, span: Span) -> Span {
        let (mut start, mut end) = (span.start, span.end);
        while start < end && self.chars[start] <= ' ' {
            start += 1;
        }
        while end > start && self.chars[end - 1] <= ' ' {
            end -= 1;
        }
        Span { start, end }
    }
}

/// Whether any rule of this grammar declares symbols, the source of every binding.
pub fn declares_symbols(grammar: &[Rule]) -> bool {
    grammar
        .iter()
        .any(|rule| effects(&rule.expression).is_some_and(|effects| effects.declares.is_some()))
}

/// The effects of a rule body, below the rule-wide wrappers generators add around it.
fn effects(expression: &Expr) -> Option<&RuleEffects> {
    let mut current = expression;
    loop {
        current = match current {
            Expr::RuleEffects { effects, .. } => return Some(effects),
            Expr::CaptureEquality { child, .. }
            | Expr::NamePredicate { child, .. }
            | Expr::SemanticPredicate { child, .. }
            | Expr::NameResolutionScope { child, .. }
            | Expr::SemanticPredicateScope { child, .. }
            | Expr::Recovery { child, .. }
            | Expr::TriviaScope { child, .. }
            | Expr::LexicalTriviaScope { child, .. }
            | Expr::LexicalContextScope { child, .. }
            | Expr::IndentationScope(child)
            | Expr::CaptureScope(child)
            | Expr::MetadataCapture(_, child) => child,
            _ => return None,
        };
    }
}
