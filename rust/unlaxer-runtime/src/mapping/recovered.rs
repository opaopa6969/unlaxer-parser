//! Typed view of a recovered CST: the strict AST for intact rules, explicit nodes for the rest.
//! Nothing here invents a value for skipped input, and the strict mapper keeps rejecting it.
use super::Context;
use crate::{capture_tree, Span, RECOVERY_ERROR_RULE};
use std::collections::{BTreeMap, BTreeSet};

/// How one grammar rule appears in a recovered view. Generated code owns the table.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    name: &'static str,
    shape: Shape,
}

#[derive(Debug, Clone, Copy)]
enum Shape {
    Transparent,
    Skipped,
    Mapped {
        type_name: &'static str,
        fields: &'static [&'static str],
    },
}

impl Rule {
    pub const fn transparent(name: &'static str) -> Self {
        Self {
            name,
            shape: Shape::Transparent,
        }
    }
    pub const fn skipped(name: &'static str) -> Self {
        Self {
            name,
            shape: Shape::Skipped,
        }
    }
    pub const fn mapped(
        name: &'static str,
        type_name: &'static str,
        fields: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            shape: Shape::Mapped { type_name, fields },
        }
    }
    const fn type_name(self) -> Option<&'static str> {
        match self.shape {
            Shape::Mapped { type_name, .. } => Some(type_name),
            _ => None,
        }
    }
}

/// A recovered region. `type_name` is the AST type the region replaced, if a mapped rule recovered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorNode {
    /// Index into [`RecoveredAst::diagnostics`].
    pub diagnostic: usize,
    /// The nearest enclosing grammar rule, or the rule the region replaced.
    pub rule: &'static str,
    pub type_name: Option<&'static str>,
    pub span: Span,
}

/// Every declared field in parameter order; an empty `values` was not captured.
#[derive(Debug, Clone, PartialEq)]
pub struct Field<T> {
    pub name: &'static str,
    pub values: Vec<Value<T>>,
}

/// A mapped rule containing recovered input. Associative folding and container shapes are not
/// applied: each field lists its captured values in completion order.
#[derive(Debug, Clone, PartialEq)]
pub struct PartialNode<T> {
    pub rule: &'static str,
    pub type_name: &'static str,
    pub span: Span,
    pub fields: Vec<Field<T>>,
    /// Recovered regions which no field contains.
    pub errors: Vec<ErrorNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value<T> {
    /// An intact mapped rule, exactly as the strict mapper produces it.
    Complete {
        rule: &'static str,
        type_name: &'static str,
        span: Span,
        ast: T,
    },
    Partial(PartialNode<T>),
    Error(ErrorNode),
    /// Captured source without a mapped node, with surrounding U+0000..U+0020 trimmed.
    /// The typed conversion (numbers, enums, quotes) happens only inside `Complete`.
    Text {
        text: String,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub span: Span,
    pub message: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecoveredAst<T> {
    /// One value for a mapped root; a transparent root may yield several.
    pub roots: Vec<Value<T>>,
    /// Every recovered region in source order.
    pub diagnostics: Vec<Diagnostic>,
}

impl<T> RecoveredAst<T> {
    /// The strict AST, only when nothing was recovered and the root yields exactly one node.
    pub fn complete(&self) -> Option<&T> {
        match &self.roots[..] {
            [Value::Complete { ast, .. }] if self.diagnostics.is_empty() => Some(ast),
            _ => None,
        }
    }
}

/// Project the selected root. `map` maps one intact mapped rule node strictly.
pub fn project<T>(
    tree: &Context,
    rules: &[Rule],
    map: impl FnMut(usize) -> Result<T, String>,
) -> Result<RecoveredAst<T>, String> {
    let mut regions: Vec<_> = tree.recoveries().iter().collect();
    regions.sort_by_key(|region| (region.span.start, region.span.end));
    let mut projection = Projection {
        tree,
        rules,
        map,
        nodes: (regions.iter().enumerate())
            .map(|(index, region)| (region.node, index))
            .collect(),
    };
    let roots = projection.values(tree.root, "")?;
    if roots.is_empty() && regions.is_empty() {
        return Err("No mapped node found in token tree".into());
    }
    Ok(RecoveredAst {
        roots,
        diagnostics: regions
            .iter()
            .map(|region| Diagnostic {
                span: region.span,
                message: region.message,
            })
            .collect(),
    })
}

struct Projection<'a, 't, F> {
    tree: &'a Context<'t>,
    rules: &'a [Rule],
    map: F,
    /// Diagnostic index of each marker node.
    nodes: BTreeMap<usize, usize>,
}

impl<T, F: FnMut(usize) -> Result<T, String>> Projection<'_, '_, F> {
    fn values(&mut self, id: usize, owner: &'static str) -> Result<Vec<Value<T>>, String> {
        let node = &self.tree.nodes[id];
        if node.rule == RECOVERY_ERROR_RULE || self.separator(id) {
            let errors = self.errors(id, owner)?;
            return Ok(errors.into_iter().map(Value::Error).collect());
        }
        self.tree.visit(id)?;
        let Some(&rule) = self.rules.get(node.rule) else {
            return self.children(&node.children, owner);
        };
        let recovered = self.tree.recovered[id];
        match rule.shape {
            Shape::Mapped { type_name, .. } if !recovered => Ok(vec![Value::Complete {
                rule: rule.name,
                type_name,
                span: node.span,
                ast: (self.map)(id)?,
            }]),
            Shape::Mapped { type_name, fields } if self.replaced(id).is_none() => {
                Ok(vec![Value::Partial(
                    self.partial(id, rule.name, type_name, fields)?,
                )])
            }
            Shape::Transparent if self.replaced(id).is_none() => {
                self.children(&node.children, rule.name)
            }
            _ => Ok(self
                .errors(id, owner)?
                .into_iter()
                .map(Value::Error)
                .collect()),
        }
    }

    fn children(&mut self, ids: &[usize], owner: &'static str) -> Result<Vec<Value<T>>, String> {
        let mut found = Vec::new();
        for &id in ids {
            found.extend(self.values(id, owner)?);
        }
        Ok(found)
    }

    fn partial(
        &mut self,
        id: usize,
        rule: &'static str,
        type_name: &'static str,
        fields: &[&'static str],
    ) -> Result<PartialNode<T>, String> {
        let node = &self.tree.nodes[id];
        let mut projected = Vec::with_capacity(fields.len());
        let mut reported = BTreeSet::new();
        for &name in fields {
            let mut values = Vec::new();
            for capture in node.captures.iter().filter(|c| c.name == name) {
                let nodes = self.children(&capture.nodes, rule)?;
                if nodes.is_empty() {
                    values.push(self.text(capture.span)?);
                } else {
                    values.extend(nodes);
                }
            }
            values
                .iter()
                .for_each(|value| diagnostics(value, &mut reported));
            projected.push(Field { name, values });
        }
        let mut errors = Vec::new();
        for &child in &node.children {
            errors.extend(self.errors(child, rule)?);
        }
        errors.retain(|error| !reported.contains(&error.diagnostic));
        Ok(PartialNode {
            rule,
            type_name,
            span: node.span,
            fields: projected,
            errors,
        })
    }

    /// Recovered regions below `id`, in CST order.
    fn errors(&self, id: usize, owner: &'static str) -> Result<Vec<ErrorNode>, String> {
        self.tree.visit(id)?;
        let node = &self.tree.nodes[id];
        let rule = self.rules.get(node.rule);
        let (marker, owner, type_name) = if node.rule == RECOVERY_ERROR_RULE {
            (Some(id), owner, None)
        } else if let Some(rule) = rule {
            (self.replaced(id), rule.name, rule.type_name())
        } else {
            (None, owner, None)
        };
        let Some(marker) = marker else {
            let mut found = Vec::new();
            for &child in &node.children {
                if self.tree.recovered[child] {
                    found.extend(self.errors(child, owner)?);
                }
            }
            return Ok(found);
        };
        let diagnostic = *self
            .nodes
            .get(&marker)
            .ok_or("E-MAPPING-CST: recovery without a diagnostic")?;
        Ok(vec![ErrorNode {
            diagnostic,
            rule: owner,
            type_name,
            span: self.tree.nodes[marker].span,
        }])
    }

    /// The marker which replaced this whole rule.
    fn replaced(&self, id: usize) -> Option<usize> {
        let node = &self.tree.nodes[id];
        let [marker] = node.children[..] else {
            return None;
        };
        let target = &self.tree.nodes[marker];
        (target.rule == RECOVERY_ERROR_RULE && target.span == node.span && node.captures.is_empty())
            .then_some(marker)
    }

    fn separator(&self, id: usize) -> bool {
        capture_tree::Kind::of_rule(self.tree.nodes[id].rule) == Some(capture_tree::Kind::Separator)
    }

    fn text(&self, span: Span) -> Result<Value<T>, String> {
        let text = self.tree.text(span)?;
        let trimmed = text.trim_start_matches(|c| c <= ' ');
        let start = span.start + text[..text.len() - trimmed.len()].chars().count();
        let trimmed = trimmed.trim_end_matches(|c| c <= ' ');
        Ok(Value::Text {
            text: trimmed.to_owned(),
            span: Span {
                start,
                end: start + trimmed.chars().count(),
            },
        })
    }
}

fn diagnostics<T>(value: &Value<T>, found: &mut BTreeSet<usize>) {
    match value {
        Value::Complete { .. } | Value::Text { .. } => {}
        Value::Error(error) => {
            found.insert(error.diagnostic);
        }
        Value::Partial(partial) => {
            found.extend(partial.errors.iter().map(|error| error.diagnostic));
            for field in &partial.fields {
                field
                    .values
                    .iter()
                    .for_each(|value| diagnostics(value, found));
            }
        }
    }
}
