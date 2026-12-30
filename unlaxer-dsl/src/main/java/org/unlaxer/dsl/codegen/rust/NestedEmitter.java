package org.unlaxer.dsl.codegen.rust;

import org.unlaxer.dsl.codegen.rust.GrammarIR.*;

final class NestedEmitter {
    private NestedEmitter() {}
    /** Each op/right occurrence of an associative rule is one item of the field's outer list (#695). */
    static boolean repeated(Rule rule, Field field) {
        return rule.operator()!=null && rule.operator().associativity()!=Associativity.NONE && (field.name().equals("op") || field.name().equals("right"))
            && field.kind()==Kind.NESTED && !field.nested().containers().isEmpty() && field.nested().containers().get(0)==Cardinality.MANY;
    }
    static NestedShape item(NestedShape shape) {
        return new NestedShape(shape.leaf(),shape.enumName(),shape.containers().subList(1,shape.containers().size()),shape.javaLeafType());
    }
    static String type(NestedShape shape) {
        String type=switch(shape.leaf()) { case INTEGER -> "i32"; case NODE -> "Box<Ast>"; case ENUM -> shape.enumName(); case VALUE -> "NestedValue"; default -> "String"; };
        for(int i=shape.containers().size()-1;i>=0;i--) type=(shape.containers().get(i)==Cardinality.OPTIONAL?"Option":"Vec")+"<"+type+">";
        return type;
    }
    static String json(NestedShape shape,String value,int depth) {
        if(depth==shape.containers().size()) return shape.leaf()==Kind.INTEGER?value+".to_string()":shape.leaf()==Kind.NODE || shape.leaf()==Kind.ENUM || shape.leaf()==Kind.VALUE?value+".canonical_json()":"json_string("+value+")";
        String child="nested_"+depth, inner=json(shape,child,depth+1);
        return shape.containers().get(depth)==Cardinality.OPTIONAL
            ?value+".as_ref().map_or_else(|| \"null\".to_owned(), |"+child+"| "+inner+")"
            :"format!(\"[{}]\", "+value+".iter().map(|"+child+"| "+inner+").collect::<Vec<_>>().join(\",\"))";
    }
    static String mapped(NestedShape shape,String value,int depth,String projection) {
        if(depth==shape.containers().size() && projection!=null) return "nested_project(tree, "+value+", &mut nested_sources, "+projection+")"+(shape.leaf()==Kind.NODE?".map(Box::new)":"");
        if(depth==shape.containers().size()) return shape.leaf()==Kind.INTEGER?"nested_integer("+value+")":"nested_text(tree, "+value+")";
        String child="nested_"+depth;
        return "nested_"+(shape.containers().get(depth)==Cardinality.OPTIONAL?"optional":"list")+"("+value+", |"+child+"| "+mapped(shape,child,depth+1,projection)+")";
    }
    /** Whether a mixed sum has an Optional/List alternative: a container boundary within a value boundary (#693). */
    static boolean hasContainers(GrammarIR ir) { return ir.rules().stream().anyMatch(rule -> containers(rule.body(), false)); }
    private static boolean containers(Expression expression, boolean inValue) {
        if (expression instanceof CaptureBoundary b) {
            if (inValue && (b.kind() == BoundaryKind.OPTIONAL || b.kind() == BoundaryKind.LIST)) return true;
            inValue = b.kind() == BoundaryKind.VALUE;
        }
        for (Expression child : RustBackend.children(expression)) if (containers(child, inValue)) return true;
        return false;
    }
    static String astValues(GrammarIR ir, String values) {
        String result=values.replace("AstValue","NestedValue")
            .replace("    Node(Box<Ast>),\n","    Integer { value: i32, span: Span },\n    Node(Box<Ast>),\n")
            .replace("            Self::Node(node) => node.span(),\n","            Self::Integer { span, .. } => *span,\n            Self::Node(node) => node.span(),\n")
            .replace("            Self::Node(node) => node.canonical_json(),\n","            Self::Integer { value, .. } => value.to_string(),\n            Self::Node(node) => node.canonical_json(),\n");
        if(!hasContainers(ir)) return result;
        return result.replace("    Node(Box<Ast>),\n","    Node(Box<Ast>),\n    Optional { value: Option<Box<NestedValue>>, span: Span },\n    List { value: Vec<NestedValue>, span: Span },\n")
            .replace("            Self::Node(node) => node.span(),\n","            Self::Node(node) => node.span(),\n            Self::Optional { span, .. } | Self::List { span, .. } => *span,\n")
            .replace("            Self::Node(node) => node.canonical_json(),\n","            Self::Node(node) => node.canonical_json(),\n            Self::Optional { value, .. } => value.as_ref().map_or_else(|| \"null\".to_owned(), |value| value.canonical_json()),\n            Self::List { value, .. } => format!(\"[{}]\", value.iter().map(Self::canonical_json).collect::<Vec<_>>().join(\",\")),\n");
    }
    static boolean dapNode(Field field) { return field.kind()==Kind.NESTED && (field.nested().leaf()==Kind.NODE || field.nested().leaf()==Kind.VALUE); }
    static String dapWalk(NestedShape shape,String value,int depth,boolean containers) {
        if(depth==shape.containers().size())return shape.leaf()==Kind.NODE?"collect("+value+", out);":containers?"collect_nested("+value+", out);":"if let super::ast::NestedValue::Node(child) = "+value+" { collect(child, out); }";
        String child="nested_"+depth;
        return (shape.containers().get(depth)==Cardinality.OPTIONAL?"if let Some("+child+") = ":"for "+child+" in ")+value+" { "+dapWalk(shape,child,depth+1,containers)+" }";
    }
    static final String DAP_CONTAINERS = "\n#[allow(dead_code)]\nfn collect_nested(value: &super::ast::NestedValue, out: &mut Vec<unlaxer_dap::Step>) {\n    match value {\n        super::ast::NestedValue::Node(child) => collect(child, out),\n        super::ast::NestedValue::Optional { value, .. } => { if let Some(child) = value { collect_nested(child, out); } }\n        super::ast::NestedValue::List { value, .. } => { for child in value { collect_nested(child, out); } }\n        _ => {}\n    }\n}\n";
    static String mixedMapper(GrammarIR ir) {
        var out=new StringBuilder("\nfn map_nested_values(tree: &Tree, ids: &[usize]) -> Result<Vec<NestedValue>, String> {\n    let mut found = Vec::new();\n    for &id in ids {\n        tree.visit(id)?;\n        let node = &tree.nodes[id];\n        match node.rule {\n            unlaxer_runtime::TEXT_VALUE_RULE => found.push(NestedValue::Text { text: tree.owned_text(tree.text(node.span)?, node.span), span: node.span }),\n            unlaxer_runtime::VALUE_BOUNDARY_RULE => found.push(NestedValue::Integer { value: tree.text(node.span)?.trim_matches(|ch: char| ch <= '\\u{20}').parse().map_err(|_| format!(\"invalid i32 nested mixed capture at {}..{}\", node.span.start, node.span.end))?, span: node.span }),\n");
        for(int id=0;id<ir.rules().size();id++) {
            var rule=ir.rules().get(id);
            if(!rule.enumLiterals().isEmpty())out.append("            ").append(id).append(" => found.push(NestedValue::Enum").append(rule.name()).append(" { value: ").append(rule.name()).append("::from_text(tree.text(node.span)?)?, span: node.span }),\n");
        }
        var ids=new java.util.ArrayList<String>();
        for(int id=0;id<ir.rules().size();id++) {
            var rule=ir.rules().get(id);
            if((rule.mapping()!=null||!rule.typeConstraints().isEmpty())&&rule.enumLiterals().isEmpty())ids.add(Integer.toString(id));
        }
        out.append("            ").append(String.join(" | ",ids)).append(" => found.extend(map_node(tree, id)?.into_iter().map(|node| NestedValue::Node(Box::new(node)))),\n");
        boolean containers=hasContainers(ir);
        if(containers)out.append(CONTAINER_ARMS);
        out.append("            _ => found.extend(map_nested_values(tree, &node.children)?),\n        }\n    }\n    Ok(found)\n}\n");
        if(containers)out.append(CONTAINER_ITEMS);
        return out.toString();
    }
    private static final String CONTAINER_ARMS = "            rule if unlaxer_runtime::capture_tree::Kind::of_rule(rule) == Some(unlaxer_runtime::capture_tree::Kind::Optional) => {\n                let mut items = map_nested_items(tree, &node.children)?;\n                if items.len() > 1 { return Err(\"expected nested optional boundary\".into()); }\n                found.push(NestedValue::Optional { value: items.pop().map(Box::new), span: node.span });\n            }\n            rule if unlaxer_runtime::capture_tree::Kind::of_rule(rule) == Some(unlaxer_runtime::capture_tree::Kind::List) => found.push(NestedValue::List { value: map_nested_items(tree, &node.children)?, span: node.span }),\n";
    private static final String CONTAINER_ITEMS = "\n// Items of a container alternative: each direct boundary is one value; separators are opaque.\nfn map_nested_items(tree: &Tree, ids: &[usize]) -> Result<Vec<NestedValue>, String> {\n    let mut found = Vec::new();\n    let mut pending: Vec<usize> = ids.iter().rev().copied().collect();\n    while let Some(id) = pending.pop() {\n        tree.visit(id)?;\n        let node = &tree.nodes[id];\n        match unlaxer_runtime::capture_tree::Kind::of_rule(node.rule) {\n            None => pending.extend(node.children.iter().rev()),\n            Some(unlaxer_runtime::capture_tree::Kind::Separator) => {}\n            Some(unlaxer_runtime::capture_tree::Kind::Value) => {\n                let mut values = map_nested_values(tree, &node.children)?;\n                if values.len() != 1 { return Err(format!(\"expected one nested mixed value at {}..{}, got {}\", node.span.start, node.span.end, values.len())); }\n                found.append(&mut values);\n            }\n            Some(_) => found.append(&mut map_nested_values(tree, &[id])?),\n        }\n    }\n    Ok(found)\n}\n";
    static final String HELPERS = "\nfn nested_capture(tree: &Tree, capture: &unlaxer_runtime::Capture) -> Result<unlaxer_runtime::capture_tree::Element, String> {\n    if capture.nodes.len() != 1 { return Err(format!(\"invalid nested capture {} at {}..{}\", capture.name, capture.span.start, capture.span.end)); }\n    let snapshot = unlaxer_runtime::capture_tree::snapshot(tree, capture.nodes[0]).map_err(|error| format!(\"invalid nested capture {} at {}..{}: {error:?}\", capture.name, capture.span.start, capture.span.end))?;\n    let mut pending = vec![&snapshot];\n    while let Some(value) = pending.pop() {\n        tree.charge_work(1 + value.children().len())?;\n        tree.charge_text_bytes(value.text().len())?;\n        pending.extend(value.children());\n    }\n    Ok(snapshot)\n}\nfn nested_str(value: &unlaxer_runtime::capture_tree::Element) -> Result<&str, String> {\n    if value.kind() != unlaxer_runtime::capture_tree::Kind::Value { return Err(\"expected nested value boundary\".into()); }\n    Ok(value.text())\n}\n#[allow(dead_code)]\nfn nested_text(tree: &Tree, value: &unlaxer_runtime::capture_tree::Element) -> Result<String, String> {\n    Ok(tree.owned_text(nested_str(value)?, value.span()))\n}\nfn nested_integer(value: &unlaxer_runtime::capture_tree::Element) -> Result<i32, String> {\n    nested_str(value)?.trim_matches(|ch: char| ch <= '\\u{20}').parse().map_err(|_| format!(\"invalid i32 nested capture at {}..{}\", value.span().start, value.span().end))\n}\nfn nested_optional<T>(value: &unlaxer_runtime::capture_tree::Element, map: impl FnMut(&unlaxer_runtime::capture_tree::Element) -> Result<T, String>) -> Result<Option<T>, String> {\n    if value.kind() != unlaxer_runtime::capture_tree::Kind::Optional || value.children().len() > 1 { return Err(\"expected nested optional boundary\".into()); }\n    value.children().first().map(map).transpose()\n}\nfn nested_list<T>(value: &unlaxer_runtime::capture_tree::Element, map: impl FnMut(&unlaxer_runtime::capture_tree::Element) -> Result<T, String>) -> Result<Vec<T>, String> {\n    if value.kind() != unlaxer_runtime::capture_tree::Kind::List { return Err(\"expected nested list boundary\".into()); }\n    value.children().iter().map(map).collect()\n}\n";
    static final String PROJECT_HELPERS = "\n// A leaf is identified by its original CST node, never by text or source position.\nfn nested_source_nodes(tree: &Tree, root: usize) -> Result<Vec<usize>, String> {\n    let mut pending = vec![(root, 0usize)];\n    let mut values = Vec::new();\n    let mut visits = 0usize;\n    while let Some((id, depth)) = pending.pop() {\n        tree.visit(id)?;\n        visits += 1;\n        if visits > 65536 || depth >= 256 { return Err(\"nested projection traversal limit\".into()); }\n        let node = tree.nodes.get(id).ok_or(\"invalid nested projection node\")?;\n        if unlaxer_runtime::capture_tree::Kind::of_rule(node.rule) == Some(unlaxer_runtime::capture_tree::Kind::Separator) { continue; }\n        if unlaxer_runtime::capture_tree::Kind::of_rule(node.rule) == Some(unlaxer_runtime::capture_tree::Kind::Value) {\n            values.push(id);\n        } else {\n            for &child in node.children.iter().rev() {\n                if visits + pending.len() >= 65536 { return Err(\"nested projection traversal limit\".into()); }\n                pending.push((child, depth + 1));\n            }\n        }\n    }\n    Ok(values)\n}\nfn nested_project<T>(tree: &Tree, value: &unlaxer_runtime::capture_tree::Element, sources: &mut impl Iterator<Item=usize>, map: fn(&Tree, &[usize]) -> Result<Vec<T>, String>) -> Result<T, String> {\n    if value.kind() != unlaxer_runtime::capture_tree::Kind::Value { return Err(\"expected nested mapped value boundary\".into()); }\n    let id = sources.next().ok_or(\"missing original nested leaf\")?;\n    let node = tree.nodes.get(id).ok_or(\"invalid original nested leaf\")?;\n    let mut values = map(tree, &node.children)?;\n    if values.len() != 1 { return Err(format!(\"expected one nested mapped value at {}..{}, got {}\", value.span().start, value.span().end, values.len())); }\n    Ok(values.remove(0))\n}\n";
}
