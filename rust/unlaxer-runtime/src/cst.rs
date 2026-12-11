//! Rule tags, reduced CSTs and conditions on a parsed CST (#851): the Rust counterpart of
//! Java's `Tag` / `TagWrapper`, `TagBasedReducer` / `MetaFunctionTokenReducer` and
//! `PredicateAnyMatchForParsedParser`.
//!
//! Java tags parser instances, which a grammar shares between its parses. Rust keeps the tags
//! apart from the grammar, in a [`RuleTags`] keyed by rule, and reads them after the parse.
//! A reduced CST is a new [`Tree`]: the original one keeps every node, and the node indexes
//! are the same in both.
use super::{
    any_expression, token, Expr, Node, ParseContext, ParseResult, Parser, Rule, Tree,
    TOKEN_META_RULE,
};
use std::collections::{BTreeMap, BTreeSet};

/// Java `NodeKind.notNode`: the rule's nodes are left out of the AST view.
pub const NOT_NODE: &str = "notNode";
/// Java `NodeKind.node`.
pub const NODE: &str = "node";

type Tags = BTreeMap<usize, BTreeSet<String>>;

/// Names attached to the rules of one grammar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleTags {
    rules: Tags,
    /// On the combinators and the words in a rule's body rather than on the rule.
    bodies: Tags,
}

fn remove(tags: &mut Tags, rule: usize, tag: &str) {
    if let Some(names) = tags.get_mut(&rule) {
        names.remove(tag);
        if names.is_empty() {
            tags.remove(&rule);
        }
    }
}

impl RuleTags {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(&mut self, rule: usize, tag: impl Into<String>) -> &mut Self {
        self.rules.entry(rule).or_default().insert(tag.into());
        self
    }
    pub fn remove(&mut self, rule: usize, tag: &str) -> &mut Self {
        remove(&mut self.rules, rule, tag);
        self
    }
    pub fn has(&self, rule: usize, tag: &str) -> bool {
        self.rules.get(&rule).is_some_and(|tags| tags.contains(tag))
    }
    pub fn tags(&self, rule: usize) -> impl Iterator<Item = &str> {
        self.rules
            .get(&rule)
            .into_iter()
            .flatten()
            .map(String::as_str)
    }
    /// Java `addTagRecurciveChildrenOnly`: every rule that `rule` reaches, and the parsers in
    /// the bodies of `rule` and of those. For Java's `addTagRecurcive`, [`Self::add`] the tag
    /// to `rule` as well.
    pub fn add_below(&mut self, rules: &[Rule], rule: usize, tag: &str) -> &mut Self {
        for below in rules_below(rules, rule) {
            if below != rule {
                self.add(below, tag);
            }
            self.bodies.entry(below).or_default().insert(tag.to_owned());
        }
        self
    }
    /// Java `removeTagRecurciveChildrenOnly`.
    pub fn remove_below(&mut self, rules: &[Rule], rule: usize, tag: &str) -> &mut Self {
        for below in rules_below(rules, rule) {
            if below != rule {
                self.remove(below, tag);
            }
            remove(&mut self.bodies, below, tag);
        }
        self
    }
    /// The nodes whose parser has the tag.
    fn tagged(&self, tree: &Tree, tag: &str) -> BTreeSet<usize> {
        let has = |tags: &Tags, rule| tags.get(&rule).is_some_and(|names| names.contains(tag));
        let mut found = BTreeSet::new();
        let mut pending = vec![(tree.root, None)];
        while let Some((index, body)) = pending.pop() {
            let node = &tree.nodes[index];
            let in_body = node.rule >= TOKEN_META_RULE;
            let body = if in_body { body } else { Some(node.rule) };
            if body.is_some_and(|rule| has(if in_body { &self.bodies } else { &self.rules }, rule))
            {
                found.insert(index);
            }
            pending.extend(node.children.iter().map(|&child| (child, body)));
        }
        found
    }
}

/// The rule and those it refers to, directly or not.
fn rules_below(rules: &[Rule], rule: usize) -> BTreeSet<usize> {
    let mut found = BTreeSet::from([rule]);
    let mut pending = vec![rule];
    while let Some(body) = pending.pop().and_then(|rule| rules.get(rule)) {
        any_expression(&body.expression, |expression| {
            if let Expr::Rule(id) = expression {
                if found.insert(*id) {
                    pending.push(*id);
                }
            }
            false
        });
    }
    found
}

/// A node of a CST and the way down from it.
#[derive(Clone, Copy)]
pub struct CstNode<'t> {
    nodes: &'t [Node],
    tokens: &'t token::Store,
    index: usize,
}

impl<'t> CstNode<'t> {
    /// The index in [`Tree::nodes`], or of [`ParseContext::node`].
    pub fn index(self) -> usize {
        self.index
    }
    pub fn node(self) -> &'t Node {
        &self.nodes[self.index]
    }
    /// The Classic parser that made the node; none for a rule or a native node.
    pub fn parser_label(self) -> Option<&'static str> {
        self.tokens.values.get(&self.index)?.parser_label()
    }
    /// Java `MetaFunctionParser`: a node of a combinator rather than of a rule or a word.
    pub fn is_meta_function(self) -> bool {
        self.node().rule == TOKEN_META_RULE
            && self.parser_label().is_some_and(|label| {
                matches!(
                    label,
                    "Chain"
                        | "Choice"
                        | "LongestChoice"
                        | "UniqueLongestChoice"
                        | "NonOrdered"
                        | "Optional"
                        | "ZeroOrMore"
                        | "OneOrMore"
                        | "MatchOnly"
                        | "NotPropagatableSource"
                )
            })
    }
    pub fn children(self) -> impl Iterator<Item = CstNode<'t>> {
        let children = self.node().children.iter();
        children.map(move |&index| CstNode { index, ..self })
    }
    /// This node and every node below it, parents first.
    pub fn flatten(self) -> impl Iterator<Item = CstNode<'t>> {
        let mut pending = vec![self];
        std::iter::from_fn(move || {
            let node = pending.pop()?;
            let below = pending.len();
            pending.extend(node.children());
            pending[below..].reverse();
            Some(node)
        })
    }
}

/// What a reduced CST does with a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduction {
    Keep,
    /// The node's children take its place.
    Promote,
    /// The node and everything below it are left out.
    Drop,
}

impl Tree {
    /// A node of this tree's arena; none when `index` or a node below it is not in the arena.
    pub fn cst_node(&self, index: usize) -> Option<CstNode<'_>> {
        (index < self.nodes.len() && self.validate_structure().is_ok()).then_some(CstNode {
            nodes: &self.nodes,
            tokens: &self.tokens,
            index,
        })
    }

    /// A tree over the same source and node indexes whose children follow `reduce`. Unless
    /// the root is kept, a [`TOKEN_META_RULE`] node takes its place, as Java's pseudo root.
    pub fn reduced(&self, reduce: impl Fn(CstNode<'_>) -> Reduction) -> Result<Tree, &'static str> {
        self.validate_structure()?;
        let mut reachable = vec![false; self.root + 1];
        reachable[self.root] = true;
        let mut tree = self.clone();
        let mut decisions = vec![Reduction::Drop; self.root + 1];
        for index in (0..=self.root).rev() {
            if reachable[index] {
                let node = CstNode {
                    nodes: &self.nodes,
                    tokens: &self.tokens,
                    index,
                };
                decisions[index] = reduce(node);
                node.children()
                    .for_each(|child| reachable[child.index] = true);
            }
        }
        // Children come before their parent in the arena, so their own lists are final here.
        for index in (0..=self.root).filter(|&index| reachable[index]) {
            tree.nodes[index].children = self.nodes[index]
                .children
                .iter()
                .flat_map(|&child| tree.placed(child, decisions[child]))
                .collect();
        }
        if decisions[self.root] != Reduction::Keep {
            tree.root = tree.nodes.len();
            tree.nodes.push(Node {
                rule: TOKEN_META_RULE,
                span: self.nodes[self.root].span,
                children: tree.placed(self.root, decisions[self.root]),
                captures: Vec::new(),
            });
        }
        Ok(tree)
    }

    fn placed(&self, index: usize, reduction: Reduction) -> Vec<usize> {
        match reduction {
            Reduction::Keep => vec![index],
            Reduction::Promote => self.nodes[index].children.clone(),
            Reduction::Drop => Vec::new(),
        }
    }

    /// Java's AST view, `Token.getAstNodeChildren`: the [`NOT_NODE`] nodes below the root are
    /// left out with everything below them.
    pub fn ast_view(&self, tags: &RuleTags) -> Result<Tree, &'static str> {
        self.validate_structure()?;
        let hidden = tags.tagged(self, NOT_NODE);
        self.reduced(|node| {
            if hidden.contains(&node.index()) && node.index() != self.root {
                Reduction::Drop
            } else {
                Reduction::Keep
            }
        })
    }

    /// Java's `TagBasedReducer`, or `MetaFunctionTokenReducer` with `meta_functions`: the AST
    /// view without the empty nodes that the root collected and, with `meta_functions`,
    /// without the nodes of combinators, whose children take their place.
    pub fn reduced_ast(&self, tags: &RuleTags, meta_functions: bool) -> Result<Tree, &'static str> {
        let mut root = self.cst_node(self.root).ok_or("invalid CST")?;
        let mut children: Vec<_> = root.children().collect();
        // The collector of a rule's body: one node with the rule in Java.
        if let ([body], false) = (&children[..], root.is_meta_function()) {
            if body.is_meta_function() {
                root = *body;
                children = root.children().collect();
            }
        }
        let pseudo_root = meta_functions && root.index() == self.root && root.is_meta_function();
        children.retain(|child| !pseudo_root && child.node().span.start == child.node().span.end);
        let empty: BTreeSet<_> = children.into_iter().map(CstNode::index).collect();
        let hidden = tags.tagged(self, NOT_NODE);
        self.reduced(|node| {
            if hidden.contains(&node.index()) || empty.contains(&node.index()) {
                Reduction::Drop
            } else if meta_functions && node.is_meta_function() {
                Reduction::Promote
            } else {
                Reduction::Keep
            }
        })
    }
}

impl ParseContext<'_> {
    /// Java `PredicateAnyMatchForParsedParser`: parse, then keep the match only if `accept`
    /// agrees with the CST roots it returned. A rejected match is rolled back, and fails where
    /// it had ended. Java's `TokenPredicators` are ordinary conditions on a [`CstNode`]:
    ///
    /// ```
    /// # use unlaxer_runtime::{ParseContext, ParseResult, Expr};
    /// fn contains_rule_1(context: &mut ParseContext<'_>) -> ParseResult {
    ///     context.parse_where(&Expr::Rule(0), |roots| {
    ///         roots.iter().flat_map(|root| root.flatten()).any(|node| node.node().rule == 1)
    ///     })
    /// }
    /// ```
    pub fn parse_where<P: Parser + ?Sized>(
        &mut self,
        parser: &P,
        accept: impl FnOnce(&[CstNode<'_>]) -> bool,
    ) -> ParseResult {
        self.transaction(|context| {
            let found = context.parse(parser)?;
            let nodes = &context.nodes;
            let roots: Vec<CstNode<'_>> = found
                .nodes
                .iter()
                .filter(|&&index| index < nodes.len())
                .map(|&index| CstNode {
                    nodes,
                    tokens: &context.tokens,
                    index,
                })
                .collect();
            if accept(&roots) {
                return Ok(found);
            }
            context.fail_at(context.mode_cursor(), "parsed predicate");
            Err(context.failure())
        })
    }
}
