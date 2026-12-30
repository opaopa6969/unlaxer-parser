//! Bounded validation and per-call work accounting for generated CST mappers.
//! These limits cover graph traversal and requested text, not the input or returned AST allocation.
#[path = "mapping_recovered.rs"]
pub mod recovered;

use crate::{Span, Tree};
use std::cell::{Cell, RefCell};
use std::ops::Deref;

pub const MAX_NODES: usize = 1_048_576;
pub const MAX_EDGES: usize = 8_388_608;
pub const MAX_DEPTH: usize = 256;
pub const MAX_WORK: usize = 8_388_608;
pub const MAX_TEXT_BYTES: usize = 268_435_456;

/// Private state of one generated mapping operation; never shared between calls or threads.
pub struct Context<'a> {
    tree: &'a Tree,
    costs: Vec<usize>,
    work: Cell<usize>,
    work_limit: usize,
    recovered: Vec<bool>,
    text_bytes: Cell<usize>,
    /// `Some` only for `map_with_source_map`; ordinary mapping never records.
    text_spans: Option<RefCell<Vec<TextSpan>>>,
    paused: Cell<usize>,
}

/// One owned text of the AST: its heap buffer (stable across moves) and original span.
#[derive(Debug, Clone, Copy)]
struct TextSpan {
    address: usize,
    len: usize,
    span: Span,
}

impl<'a> Context<'a> {
    pub fn new(tree: &'a Tree, rule_count: usize) -> Result<Self, String> {
        Self::with_work_limit(tree, rule_count, MAX_WORK)
    }
    pub fn with_work_limit(
        tree: &'a Tree,
        rule_count: usize,
        work_limit: usize,
    ) -> Result<Self, String> {
        if tree.nodes.len() > MAX_NODES {
            return Err("E-MAPPING-LIMIT: arena nodes".into());
        }
        // Check sizes before allocating validation tables or walking attacker-controlled edges.
        let mut edges = 0usize;
        for node in &tree.nodes {
            edges = edges
                .saturating_add(node.children.len())
                .saturating_add(node.captures.len());
            if edges > MAX_EDGES {
                return Err("E-MAPPING-LIMIT: arena edges".into());
            }
            for capture in &node.captures {
                edges = edges.saturating_add(capture.nodes.len());
                if edges > MAX_EDGES {
                    return Err("E-MAPPING-LIMIT: arena edges".into());
                }
            }
        }
        tree.validate_structure()
            .map_err(|error| format!("E-MAPPING-CST: {error}"))?;
        let mut heights = vec![0usize; tree.nodes.len()];
        let mut costs = Vec::with_capacity(tree.nodes.len());
        let mut recovered = vec![false; tree.nodes.len()];
        let forest = original_forest_intervals(tree);
        let mut seen = if forest.is_none() {
            vec![0usize; tree.nodes.len()]
        } else {
            Vec::new()
        };
        let mut search = Vec::new();
        let mut search_epoch = 0usize;
        let mut validation_work = 0usize;
        for (id, node) in tree.nodes.iter().enumerate() {
            if node.rule >= rule_count
                && !matches!(
                    node.rule,
                    crate::TEXT_VALUE_RULE
                        | crate::VALUE_BOUNDARY_RULE
                        | crate::RECOVERY_ERROR_RULE
                        | crate::TOKEN_LEAF_RULE
                        | crate::TOKEN_META_RULE
                )
                && crate::capture_tree::Kind::of_rule(node.rule).is_none()
            {
                return Err("E-MAPPING-CST: unknown rule".into());
            }
            let mut height = 1usize;
            let mut cost = 1 + node.children.len() + node.captures.len();
            for &child in &node.children {
                height = height.max(heights[child] + 1);
            }
            let mut direct = if node.captures.is_empty() || forest.is_some() {
                Vec::new()
            } else {
                node.children.clone()
            };
            direct.sort_unstable();
            direct.dedup();
            for capture in &node.captures {
                cost += capture.nodes.len();
                for &target in &capture.nodes {
                    height = height.max(heights[target] + 1);
                    if let Some(intervals) = &forest {
                        let (start, end) = intervals[id];
                        let target_start = intervals[target].0;
                        if !(start < target_start && target_start < end) {
                            return Err(
                                "E-MAPPING-CST: capture is outside its original subtree".into()
                            );
                        }
                        continue;
                    }
                    if direct.binary_search(&target).is_ok() {
                        continue;
                    }
                    search_epoch += 1;
                    search.clear();
                    for &child in &direct {
                        if child >= target {
                            seen[child] = search_epoch;
                            search.push(child);
                        }
                    }
                    let mut found = false;
                    while let Some(child) = search.pop() {
                        validation_work += 1;
                        if validation_work > MAX_WORK {
                            return Err("E-MAPPING-LIMIT: capture reachability".into());
                        }
                        if child == target {
                            found = true;
                            break;
                        }
                        for &next in &tree.nodes[child].children {
                            validation_work += 1;
                            if validation_work > MAX_WORK {
                                return Err("E-MAPPING-LIMIT: capture reachability".into());
                            }
                            if next >= target && seen[next] != search_epoch {
                                seen[next] = search_epoch;
                                search.push(next);
                            }
                        }
                    }
                    if !found {
                        return Err("E-MAPPING-CST: capture is outside its original subtree".into());
                    }
                }
            }
            if height > MAX_DEPTH {
                return Err("E-MAPPING-LIMIT: projection depth".into());
            }
            recovered[id] = node.rule == crate::RECOVERY_ERROR_RULE
                || node
                    .children
                    .iter()
                    .chain(node.captures.iter().flat_map(|capture| &capture.nodes))
                    .any(|&child| recovered[child]);
            heights[id] = height;
            costs.push(cost);
        }
        Ok(Self {
            tree,
            costs,
            work: Cell::new(0),
            work_limit: work_limit.min(MAX_WORK),
            recovered,
            text_bytes: Cell::new(0),
            text_spans: None,
            paused: Cell::new(0),
        })
    }

    /// Record the original code-point span of each plain text capture the mapper owns.
    pub fn with_text_spans(mut self) -> Self {
        self.text_spans = Some(RefCell::new(Vec::new()));
        self
    }

    /// Own one plain text capture. While recording, each text gets its own allocation, even
    /// an empty one, so the AST string itself identifies its occurrence (#1216).
    #[inline]
    pub fn owned_text(&self, text: &str, span: Span) -> String {
        match &self.text_spans {
            None => text.to_owned(),
            Some(spans) => self.record_text(spans, text, span),
        }
    }

    #[inline(never)]
    fn record_text(&self, spans: &RefCell<Vec<TextSpan>>, text: &str, span: Span) -> String {
        if self.paused.get() != 0 {
            return text.to_owned();
        }
        let mut owned = String::with_capacity(text.len().max(1));
        owned.push_str(text);
        spans.borrow_mut().push(TextSpan {
            address: owned.as_ptr() as usize,
            len: owned.len(),
            span,
        });
        owned
    }

    /// Stop recording while the generated mapper computes values it later drops; a dropped
    /// buffer must not stay in the table, since a later allocation may reuse its address.
    pub fn pause_text_spans(&self) -> PausedTextSpans<'_> {
        self.paused.set(self.paused.get() + 1);
        PausedTextSpans(&self.paused)
    }

    /// Attach the recorded spans to the AST built by this context.
    pub fn source_mapped<T>(&self, ast: T) -> SourceMapped<T> {
        let mut spans = self
            .text_spans
            .as_ref()
            .map(RefCell::take)
            .unwrap_or_default();
        // The latest registration of an address wins; ordinary mapping drops none of them.
        spans.reverse();
        spans.sort_by_key(|entry| entry.address);
        spans.dedup_by_key(|entry| entry.address);
        SourceMapped { ast, spans }
    }

    pub fn ensure_mappable(&self, root: usize) -> Result<(), String> {
        if *self
            .recovered
            .get(root)
            .ok_or("E-MAPPING-CST: invalid root")?
        {
            Err("cannot map recovered syntax".into())
        } else {
            Ok(())
        }
    }

    /// Charge actual projection visits, including repeated expansion of a valid DAG.
    pub fn visit(&self, id: usize) -> Result<(), String> {
        let cost = self.costs.get(id).ok_or("E-MAPPING-CST: invalid node")?;
        self.charge_work(*cost)
    }

    pub fn charge_work(&self, amount: usize) -> Result<(), String> {
        let work = self.work.get().saturating_add(amount);
        self.work.set(work);
        if work > self.work_limit {
            Err("E-MAPPING-LIMIT: projection work".into())
        } else {
            Ok(())
        }
    }

    /// Bounds aggregate requested UTF-8 text before generated code copies it.
    pub fn text(&self, span: Span) -> Result<&str, String> {
        if span.start > span.end {
            return Err("E-MAPPING-CST: invalid text span".into());
        }
        let start = *self
            .tree
            .byte_offsets
            .get(span.start)
            .ok_or("E-MAPPING-CST: invalid text span")?;
        let end = *self
            .tree
            .byte_offsets
            .get(span.end)
            .ok_or("E-MAPPING-CST: invalid text span")?;
        let text = self
            .tree
            .source
            .get(start..end)
            .ok_or("E-MAPPING-CST: invalid text span")?;
        self.charge_text_bytes(text.len())?;
        Ok(text)
    }

    pub fn charge_text_bytes(&self, amount: usize) -> Result<(), String> {
        let bytes = self.text_bytes.get().saturating_add(amount);
        self.text_bytes.set(bytes);
        if bytes > MAX_TEXT_BYTES {
            Err("E-MAPPING-LIMIT: requested text".into())
        } else {
            Ok(())
        }
    }
}

/// Resumes recording when dropped.
pub struct PausedTextSpans<'a>(&'a Cell<usize>);

impl Drop for PausedTextSpans<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

/// A mapped AST with the original code-point span of each plain text capture it owns
/// (`String` fields, including optional, list and nested container elements). Lookup is by
/// identity, like Java `SourceMappedAst.sourceSpanOf`: equal or empty texts at different
/// fields stay distinct, and a copy (`clone`) is not found. Mixed values (`AstValue::Text`,
/// `NestedValue::Text`) and mapped nodes carry their own `span`. Not `Clone`, since a copy
/// of the AST owns other buffers.
#[derive(Debug)]
pub struct SourceMapped<T> {
    ast: T,
    spans: Vec<TextSpan>,
}

impl<T> SourceMapped<T> {
    pub fn ast(&self) -> &T {
        &self.ast
    }

    pub fn into_ast(self) -> T {
        self.ast
    }

    /// Original code-point span (end exclusive) of a text borrowed from [`Self::ast`].
    pub fn source_span_of(&self, text: &str) -> Option<Span> {
        let address = text.as_ptr() as usize;
        let index = self
            .spans
            .binary_search_by_key(&address, |entry| entry.address)
            .ok()?;
        let entry = self.spans[index];
        (entry.len == text.len()).then_some(entry.span)
    }
}

impl Deref for Context<'_> {
    type Target = Tree;
    fn deref(&self) -> &Tree {
        self.tree
    }
}

/// Index a forest of original edges once. Capture shortcuts do not introduce parents here.
/// Distinct original parents require the existing bounded DAG search instead.
fn original_forest_intervals(tree: &Tree) -> Option<Vec<(usize, usize)>> {
    let mut parents = vec![usize::MAX; tree.nodes.len()];
    for (id, node) in tree.nodes.iter().enumerate() {
        for &child in &node.children {
            if parents[child] != usize::MAX && parents[child] != id {
                return None;
            }
            parents[child] = id;
        }
    }
    let mut intervals = vec![(usize::MAX, usize::MAX); tree.nodes.len()];
    let mut stack = Vec::new();
    let mut next = 0;
    for (root, &parent) in parents.iter().enumerate() {
        if parent != usize::MAX {
            continue;
        }
        intervals[root].0 = next;
        next += 1;
        stack.push((root, 0));
        while let Some((id, child_index)) = stack.last_mut() {
            if let Some(&child) = tree.nodes[*id].children.get(*child_index) {
                *child_index += 1;
                // Repeated edges from the same parent remain legal. Actual mapping visits
                // are still charged separately, including repeated DAG expansion.
                if intervals[child].0 == usize::MAX {
                    intervals[child].0 = next;
                    next += 1;
                    stack.push((child, 0));
                }
            } else {
                intervals[*id].1 = next;
                stack.pop();
            }
        }
    }
    Some(intervals)
}
