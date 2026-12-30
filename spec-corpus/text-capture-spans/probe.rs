// Probe for spec-corpus/text-capture-spans (#1216). The walk placeholder below is replaced by a fixture's
// `rustWalk`, which calls `emit(path, text)` for each text field in declaration order.
// Prints one JSON array of [path, text, start, end] per input given as the first argument.
mod generated;
#[allow(unused_imports)]
use generated::ast::Ast;

fn json(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn main() {
    let input = std::env::args().nth(1).expect("input");
    let tree = generated::parser::parse_tree(&input).expect("parse");
    let plain = generated::mapper::map(&tree).expect("map");
    let mapped = generated::mapper::map_with_source_map(&tree).expect("map_with_source_map");
    assert_eq!(plain, *mapped.ast(), "the source map leaves the AST as it is");
    // The spans outlive the CST, like the owned AST.
    drop(tree);
    let mut rows = Vec::new();
    {
        let ast = mapped.ast();
        let mut emit = |path: &str, text: &String| {
            // Identity, not equality: a copy of the text is not the occurrence.
            assert_eq!(None, mapped.source_span_of(&text.clone()), "{path}: copy");
            let span = mapped.source_span_of(text);
            let (start, end) = match span {
                Some(span) => (span.start.to_string(), span.end.to_string()),
                None => ("null".to_owned(), "null".to_owned()),
            };
            rows.push(format!("[{},{},{start},{end}]", json(path), json(text)));
        };
        __WALK__
    }
    println!("[{}]", rows.join(","));
}
