// Generated-module probe of ScopeEvaluationConformanceTest; the grammar's own half follows.
#[allow(dead_code)]
mod generated;
use serde_json::{json, Value};
use std::io::BufRead;
use unlaxer_runtime::scope_tree::ScopeTree;
use unlaxer_runtime::{ScopeMode, Span};

fn main() {
    if std::env::args().nth(1).as_deref() != Some("probe") {
        return serve();
    }
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let bytes = (0..line.len()).step_by(2).map(|i| u8::from_str_radix(&line[i..i + 2], 16).unwrap()).collect();
        println!("{}", probe(&String::from_utf8(bytes).unwrap()));
    }
}

fn probe(source: &str) -> Value {
    let chars: Vec<char> = source.chars().collect();
    let tree = generated::parser::parse_tree_detailed(source).ok();
    let scopes = tree.as_ref().map(|tree| generated::parser::scope_tree(tree).unwrap());
    let mut result = json!({"accepted":tree.is_some(),"ast":null});
    if let Some(scopes) = &scopes {
        describe(scopes, &chars, &mut result);
    }
    let offsets = 0..=chars.len();
    result["visible"] = offsets.clone().map(|at| {
        let found: Vec<usize> = scopes.iter().flat_map(|scopes| scopes.visible_at(at).into_iter().map(|binding| {
            scopes.bindings().iter().position(|other| std::ptr::eq(binding, other)).unwrap()
        })).collect();
        json!({"at":at,"bindings":found})
    }).collect();
    result["definitions"] = offsets.map(|at| {
        let found = scopes.as_ref().and_then(|scopes| scopes.binding_at(at)
            .map(|binding| scopes.bindings().iter().position(|other| std::ptr::eq(binding, other)).unwrap()));
        json!({"at":at,"binding":found})
    }).collect();
    if let (Some(tree), Some(scopes)) = (tree, scopes) {
        evaluate(tree, &scopes, &mut result);
    }
    result
}

fn describe(scopes: &ScopeTree, chars: &[char], result: &mut Value) {
    let range = |span: Span| json!([span.start, span.end]);
    result["scopes"] = scopes.scopes()[1..].iter().map(|scope| {
        let owner = scope.owner.unwrap();
        let text: String = chars[owner.span.start..owner.span.end].iter().collect();
        json!({"parent":scope.parent.unwrap(),"mode":match scope.mode.unwrap() {
            ScopeMode::Lexical => "lexical", ScopeMode::Dynamic => "dynamic"},
            "rule":owner.rule,"text":text.trim_matches(|c| c <= ' ')})
    }).collect();
    result["bindings"] = scopes.bindings().iter().map(|binding| {
        assert!(scopes.declared_by(binding.owner.rule, binding.owner.span).any(|other| other == binding));
        json!({"name":binding.name,"span":range(binding.span),"scope":binding.scope,"rule":binding.owner.rule})
    }).collect();
    result["references"] = scopes.references().iter().map(|reference| {
        assert!(scopes.referenced_by(reference.owner.rule, reference.owner.span).any(|other| other == reference));
        json!({"name":reference.name,"span":range(reference.span),"scope":reference.scope,
            "binding":reference.binding,"rule":reference.owner.rule})
    }).collect();
    result["unbound"] = scopes.unbound().map(|reference| reference.name.clone()).collect();
}
