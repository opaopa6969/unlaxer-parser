
fn serve() {
    panic!("probe only")
}

fn evaluate(tree: unlaxer_runtime::Tree, scopes: &ScopeTree, result: &mut Value) {
    let recovered = generated::mapper::map_recovered(&tree).unwrap();
    result["recovered"] = json!(!recovered.diagnostics.is_empty());
    if recovered.diagnostics.is_empty() {
        let scoped = generated::mapper::map_scoped(&tree).unwrap();
        assert_eq!(&scoped.scopes, scopes);
        result["ast"] = serde_json::from_str(&scoped.ast.canonical_json()).unwrap();
    } else {
        assert!(generated::mapper::map_scoped(&tree).is_err());
    }
}
