//! #211: prints the retained trees of the shared cases. Included by the generated probe of
//! `RetainedCstConformanceTest`.
use unlaxer_runtime::*;

const CASES: &str = include_str!("../../../../conformance/retained-cst/cases.tsv");
/// Rule order of `conformance/retained-cst/grammar.ubnf`.
const RULES: [&str; 5] = ["Root", "Group", "Body", "Mark", "Atom"];

fn render(tree: &Tree, index: usize) -> String {
    let node = &tree.nodes[index];
    let children = node
        .children
        .iter()
        .map(|&child| render(tree, child))
        .collect::<Vec<_>>()
        .join(" ");
    let Some(name) = RULES.get(node.rule) else {
        return children;
    };
    let Span { start, end } = node.span;
    let body = if children.is_empty() {
        children
    } else {
        format!("({children})")
    };
    format!("{name}[{start},{end}]{body}")
}

pub fn report(parse: impl Fn(&str, ParseOptions) -> Result<Tree, ParseError>) {
    let inputs: Vec<_> = CASES
        .lines()
        .filter(|row| !row.starts_with('#') && !row.is_empty())
        .map(|row| row.split_once('\t').unwrap().0)
        .collect();
    let mut reports = vec![];
    for diagnostics in [Diagnostics::Detailed, Diagnostics::DetailedOnFailure] {
        for memoization in [Memoization::Off, Memoization::SafeFailures] {
            let options = ParseOptions::with_memoization(memoization).with_diagnostics(diagnostics);
            // Every context is gone before the first tree is read.
            let trees: Vec<_> = inputs
                .iter()
                .map(|input| parse(input, options).ok())
                .collect();
            for node in trees.iter().flatten().flat_map(|tree| &tree.nodes) {
                let lists = node.captures.iter().map(|capture| &capture.nodes);
                for list in lists.chain([&node.children]) {
                    assert!(list.len() != 1 || list.capacity() == 1, "{node:?}");
                }
                assert!(node.captures.len() != 1 || node.captures.capacity() == 1);
            }
            let read = || -> Vec<String> {
                inputs
                    .iter()
                    .zip(&trees)
                    .map(|(input, tree)| {
                        let tree = tree.as_ref().map(|tree| render(tree, tree.root));
                        format!("{input}\t{}", tree.as_deref().unwrap_or("-"))
                    })
                    .collect()
            };
            std::thread::scope(|scope| {
                let readers: Vec<_> = (0..4).map(|_| scope.spawn(read)).collect();
                reports.extend(readers.into_iter().map(|reader| reader.join().unwrap()));
            });
        }
    }
    assert!(reports.windows(2).all(|pair| pair[0] == pair[1]));
    println!("{}", reports[0].join("\n"));
}
