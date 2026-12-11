//! #851: rule tags, reduced CSTs and conditions on a parsed CST against the shared corpora
//! `conformance/cst-tags`, which Java's `CstTagCorpusTest` runs with `TagWrapper`,
//! `TagBasedReducer`, `MetaFunctionTokenReducer` and `PredicateAnyMatchForParsedParser`.
use std::collections::BTreeSet;
use unlaxer_runtime::{
    cst::{CstNode, Reduction, RuleTags, NODE, NOT_NODE},
    share_grammar,
    token::TokenKind,
    Diagnostics, Expr, Memoization, ParseContext, ParseOptions, ParseResult, Parser, Rule,
    SharedGrammar, Tree,
};

const NAMES: [&str; 7] = ["Root", "Item", "Num", "Text", "Group", "Comma", "End"];
const ROOT: usize = 0;
const TAGGED: &str = "tagged";

fn rule(name: &str) -> usize {
    NAMES.iter().position(|known| *known == name).unwrap()
}

fn rules() -> Vec<Rule> {
    let of = |name| Expr::Rule(rule(name));
    let word = Expr::Literal;
    let choice = |words: &[&'static str]| Expr::choice(words.iter().copied().map(Expr::Literal));
    let several = |words| Expr::sequence([choice(words).repeat_java(1, None)]);
    let rule = |name, expression| Rule { name, expression };
    vec![
        rule(
            "Root",
            Expr::sequence([
                of("Item"),
                Expr::sequence([of("Comma"), of("Item")]).repeat_java(0, None),
                of("End").optional_java(),
            ]),
        ),
        rule("Item", Expr::choice([of("Num"), of("Text"), of("Group")])),
        rule("Num", several(&["1", "2"])),
        rule("Text", several(&["a", "😀", "\r\n"])),
        rule(
            "Group",
            Expr::sequence([word("("), of("Root").optional_java(), word(")")]),
        ),
        rule("Comma", Expr::sequence([word(",")])),
        rule("End", Expr::sequence([word(";")])),
    ]
}

struct Grammar(SharedGrammar);
impl Parser for Grammar {
    fn parse(&self, context: &mut ParseContext<'_>) -> ParseResult {
        context.parse_shared_grammar(&self.0, ROOT, false)
    }
}

/// The tags of a corpus row, written one by one as Java's wrappers add them.
fn tags(specification: &str) -> RuleTags {
    let rules = rules();
    let mut tags = RuleTags::new();
    for tag in specification.split(' ').filter(|tag| *tag != "-") {
        let (action, name) = tag.split_once(':').unwrap_or(("", tag));
        let id = rule(name);
        match action {
            "" => tags.add(id, NOT_NODE),
            "node" => tags.add(id, NODE),
            "node-in-not" => tags.add(id, NOT_NODE).add(id, NODE),
            "show" => tags.remove(id, NOT_NODE),
            "below" => tags.add_below(&rules, id, NOT_NODE),
            "all" => tags.add(id, NOT_NODE).add_below(&rules, id, NOT_NODE),
            "show-below" => tags.remove_below(&rules, id, NOT_NODE),
            other => panic!("unknown tag {other}"),
        };
    }
    tags
}

/// Java's rules are parsers of their own (`LazyChain`); a Rust rule has its body's collector
/// below it, which is written as one node with the rule.
fn show(tree: &Tree, node: CstNode<'_>) -> String {
    let mut children: Vec<_> = node.children().collect();
    let label = match node.parser_label() {
        Some("WordParser") => {
            let text = tree.text(node.node().span);
            format!("'{}'", text.replace('\r', "\\r").replace('\n', "\\n"))
        }
        Some(label) => label.to_owned(),
        None if node.node().rule < NAMES.len() => {
            if let [body] = children[..] {
                if body.is_meta_function() {
                    children = body.children().collect();
                }
            }
            NAMES[node.node().rule].to_owned()
        }
        None => "*".to_owned(),
    };
    if children.is_empty() {
        return label;
    }
    let children: Vec<_> = children
        .into_iter()
        .map(|child| show(tree, child))
        .collect();
    format!("{label}({})", children.join(" "))
}

fn view(name: &str, tags: &RuleTags, tree: &Tree) -> String {
    let tree = match name {
        "original" => tree.clone(),
        "meta-off" => tree.reduced_ast(&RuleTags::new(), true).unwrap(),
        "ast" => tree.ast_view(tags).unwrap(),
        "tag" => tree.reduced_ast(tags, false).unwrap(),
        "meta" => tree.reduced_ast(tags, true).unwrap(),
        other => panic!("unknown view {other}"),
    };
    tree.validate_structure().unwrap();
    show(&tree, tree.cst_node(tree.root).unwrap())
}

fn unescape(text: &str) -> String {
    text.replace("\\r", "\r").replace("\\n", "\n")
}

fn rows(corpus: &str) -> impl Iterator<Item = Vec<&str>> {
    let rows = corpus.split('\n');
    rows.filter(|row| !row.starts_with('#') && !row.is_empty())
        .map(|row| row.split('\t').collect())
}

fn every_option() -> impl Iterator<Item = ParseOptions> {
    [Memoization::Off, Memoization::SafeFailures]
        .into_iter()
        .flat_map(|memoization| {
            [Diagnostics::Detailed, Diagnostics::DetailedOnFailure].map(|diagnostics| {
                ParseOptions::with_memoization(memoization).with_diagnostics(diagnostics)
            })
        })
}

#[test]
fn reduced_trees_follow_the_shared_corpus() {
    let grammar = Grammar(share_grammar(rules()));
    let mut wrong = vec![];
    let mut count = 0;
    for columns in rows(include_str!("../../../conformance/cst-tags/trees.tsv")) {
        for options in every_option() {
            let input = unescape(columns[2]);
            let mut context = ParseContext::with_options(&input, options);
            let actual = match context.parse_with_token_mode(&grammar, TokenKind::Consumed, false) {
                Err(_) => "fail".to_owned(),
                Ok(found) => {
                    let tree = context.tree(found.nodes[0]).unwrap();
                    let shown = view(columns[0], &tags(columns[1]), &tree);
                    format!("{} {shown}", context.position())
                }
            };
            if actual != columns[3] {
                wrong.push(format!("{columns:?}: {actual}"));
            }
            count += 1;
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(count, 155 * 4);
}

fn letter() -> Expr {
    Expr::choice(["a", "b", "😀", "\r\n"].map(Expr::Literal))
}

fn letters() -> Expr {
    letter().repeat_java(1, None)
}

/// Java's `new PredicateAnyMatchForParsedParser(child, token -> word "b")`.
fn contains(context: &mut ParseContext<'_>, child: &Expr) -> ParseResult {
    let source = context.source();
    // An inverted choice matches "a" with its second alternative, the word "b".
    let b = if context.token_mode().invert {
        "a"
    } else {
        "b"
    };
    context.parse_where(child, |roots| {
        roots.iter().flat_map(|root| root.flatten()).any(|node| {
            let span = node.node().span;
            let mut text = source.chars().skip(span.start).take(span.end - span.start);
            node.parser_label() == Some("WordParser") && text.by_ref().collect::<String>() == b
        })
    })
}

fn where_letter(context: &mut ParseContext<'_>) -> ParseResult {
    contains(context, &letter())
}
fn where_letters(context: &mut ParseContext<'_>) -> ParseResult {
    contains(context, &letters())
}
fn where_captured(context: &mut ParseContext<'_>) -> ParseResult {
    contains(context, &letters().capture_owned("w"))
}
fn where_nested(context: &mut ParseContext<'_>) -> ParseResult {
    let part = || Expr::Custom(where_letters);
    contains(
        context,
        &Expr::sequence([part(), Expr::Literal(","), part()]),
    )
}

fn shape(name: &str) -> Vec<Expr> {
    let filtered = || Expr::Custom(where_letters);
    let comma = || Expr::Literal(",");
    vec![match name {
        "plain" => filtered(),
        "chain" => Expr::sequence([filtered(), comma()]),
        "nested" => Expr::Custom(where_nested),
        "choice" => Expr::choice([filtered(), letters()]),
        "optional" => Expr::sequence([filtered().optional_java(), letters()]),
        "many" => Expr::sequence([Expr::Custom(where_letter).repeat_java(0, None), letters()]),
        "not" => Expr::sequence([filtered().java_not(), letters()]),
        "ahead" => Expr::sequence([filtered().ahead(), letters()]),
        "inverted" => Expr::Custom(where_letter).invert_match(),
        "retry" => return vec![filtered(), letters()],
        "capture" => Expr::choice([
            Expr::Custom(where_captured),
            Expr::sequence([letters(), Expr::Replay("w")]),
        ]),
        "kept" => Expr::sequence([Expr::Custom(where_captured), comma(), Expr::Replay("w")]),
        other => panic!("unknown shape {other}"),
    }]
}

#[test]
fn parsed_predicates_follow_the_shared_corpus() {
    let mut wrong = vec![];
    let mut count = 0;
    for columns in rows(include_str!("../../../conformance/cst-tags/where.tsv")) {
        let input = unescape(columns[1]);
        for (kind, expected) in [
            (TokenKind::Consumed, columns[2]),
            (TokenKind::MatchOnly, columns[3]),
        ] {
            for options in every_option() {
                let mut context = ParseContext::with_options(&input, options);
                let mut last = None;
                let mut published = 0;
                for parser in shape(columns[0]) {
                    let result = context.parse_with_token_mode(&parser, kind, false);
                    published += result.as_ref().map_or(0, |found| found.nodes.len());
                    last = Some(result);
                }
                let cursors = format!("{}/{}", context.position(), context.matched_position());
                let mut expected = expected.to_owned();
                let actual = match last.unwrap() {
                    Ok(_) => format!("ok {cursors} {published}"),
                    Err(_) if options.diagnostics == Diagnostics::Detailed => {
                        format!("fail {cursors} {published} @{}", context.failure().offset)
                    }
                    // The first pass of DetailedOnFailure records no position.
                    Err(_) => {
                        expected = expected.split(" @").next().unwrap().to_owned();
                        format!("fail {cursors} {published}")
                    }
                };
                if actual != expected {
                    wrong.push(format!("{columns:?} {kind:?} {options:?}: {actual}"));
                }
                count += 1;
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(count, 120 * 2 * 4);
}

fn parsed(input: &str) -> Tree {
    let mut context = ParseContext::new(input);
    let grammar = Grammar(share_grammar(rules()));
    let found = context.parse_with_token_mode(&grammar, TokenKind::Consumed, false);
    context.tree(found.unwrap().nodes[0]).unwrap()
}

/// Java's `TokenPredicators`, as Java's `tokenPredicators` test selects with them.
#[test]
fn conditions_on_nodes() {
    let tree = parsed("1,a,2");
    let mut tags = RuleTags::new();
    tags.add(rule("Num"), TAGGED);
    let root = tree.cst_node(tree.root).unwrap();
    let select = |condition: &dyn Fn(CstNode<'_>) -> bool| {
        let texts: Vec<_> = root
            .flatten()
            .filter(|node| condition(*node))
            .map(|node| tree.text(node.node().span))
            .collect();
        texts.join(" ")
    };
    let comma = root
        .flatten()
        .find(|node| node.node().rule == rule("Comma"));
    let comma = comma.unwrap().node().span;
    let word = |node: CstNode<'_>| node.parser_label() == Some("WordParser");
    // hasTag, parsers, afterToken, beforeToken and relation.
    assert_eq!(select(&|node| tags.has(node.node().rule, TAGGED)), "1 2");
    assert_eq!(
        select(&|node| word(node) && node.node().span.start >= comma.end),
        "a , 2"
    );
    assert_eq!(
        select(&|node| word(node) && node.node().span.end <= comma.start),
        "1"
    );
    assert_eq!(select(&|node| word(node) && node.node().span == comma), ",");
    // hasTagInParent.
    let tagged: BTreeSet<_> = root
        .flatten()
        .filter(|node| tags.has(node.node().rule, TAGGED))
        .flat_map(|node| node.children())
        .map(CstNode::index)
        .collect();
    assert_eq!(select(&|node| tagged.contains(&node.index())), "1 2");
}

#[test]
fn tags_reach_the_rules_below_once() {
    let rules = rules();
    let mut tags = RuleTags::new();
    tags.add_below(&rules, rule("Group"), NOT_NODE);
    let tagged = |tags: &RuleTags| {
        let tagged = (0..NAMES.len()).filter(|id| tags.has(*id, NOT_NODE));
        tagged.map(|id| NAMES[id]).collect::<Vec<_>>()
    };
    assert_eq!(
        tagged(&tags),
        ["Root", "Item", "Num", "Text", "Comma", "End"]
    );
    tags.add(rule("Num"), NODE);
    assert_eq!(tags.tags(rule("Num")).collect::<Vec<_>>(), [NODE, NOT_NODE]);
    tags.remove_below(&rules, rule("Item"), NOT_NODE)
        .remove(rule("Item"), NOT_NODE)
        .remove(rule("Num"), NODE);
    assert_eq!(tags, RuleTags::new());
}

#[test]
fn a_reduced_tree_leaves_the_original_alone() {
    let tree = parsed("(1),a");
    let before = format!("{tree:?}");
    let count = tree.nodes.len();
    let words = tree
        .reduced(|node| match node.parser_label() {
            Some("WordParser") => Reduction::Keep,
            _ => Reduction::Promote,
        })
        .unwrap();
    assert_eq!(format!("{tree:?}"), before);
    let root = words.cst_node(words.root).unwrap();
    let texts: Vec<_> = root
        .children()
        .map(|node| (node.index() < count, words.text(node.node().span)))
        .collect();
    assert_eq!(
        texts,
        [
            (true, "("),
            (true, "1"),
            (true, ")"),
            (true, ","),
            (true, "a")
        ]
    );
    assert!(words.cst_node(words.nodes.len()).is_none());
    let nothing = tree.reduced(|_| Reduction::Drop).unwrap();
    assert!(nothing.nodes[nothing.root].children.is_empty());
    let mut broken = tree.clone();
    broken.root = broken.nodes.len();
    assert!(broken.reduced(|_| Reduction::Keep).is_err());
    assert!(broken.cst_node(0).is_none());
}
