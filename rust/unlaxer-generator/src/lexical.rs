//! Resolve declarative tokens without executing host parser code.
use std::collections::{HashMap, HashSet};
use unlaxer_codegen::lexical::{LexicalExpression as Program, Op as ProgramOp};
use unlaxer_ubnf::lexical::{LexicalExpression as Syntax, Op};
use unlaxer_ubnf::{GrammarDecl, SettingValue, TokenKind};

pub fn compile(grammar: &GrammarDecl) -> Result<HashMap<String, Program>, String> {
    Ok(compile_syntax(grammar)?
        .into_iter()
        .map(|(name, value)| (name, convert(&value)))
        .collect())
}

pub(crate) fn compile_syntax(grammar: &GrammarDecl) -> Result<HashMap<String, Syntax>, String> {
    let mut definitions = HashMap::new();
    for token in &grammar.tokens {
        if let TokenKind::Declarative { expression } = &token.kind {
            if definitions.insert(token.name.clone(), expression).is_some() {
                return Err(format!("duplicate token {}", token.name));
            }
        }
    }
    if !definitions.is_empty()
        && !grammar
            .settings
            .iter()
            .any(|s| s.key == "ubnf" && matches!(&s.value, SettingValue::String(v) if v == "v2"))
    {
        return Err("declarative tokens require @ubnf: v2".into());
    }
    let mut compiled = HashMap::new();
    for token in &grammar.tokens {
        // Another kind of token may reuse the name; only declarations are compiled, in order.
        if !matches!(token.kind, TokenKind::Declarative { .. }) {
            continue;
        }
        let name = &token.name;
        let expression = expand(
            &Syntax::leaf(Op::REF, name.clone()),
            &definitions,
            &mut HashSet::new(),
            0,
            &mut 0,
        )?;
        validate(&expression, &mut HashSet::new())?;
        compiled.insert(name.clone(), expression);
    }
    Ok(compiled)
}
fn expand(
    e: &Syntax,
    definitions: &HashMap<String, &Syntax>,
    visiting: &mut HashSet<String>,
    depth: usize,
    nodes: &mut usize,
) -> Result<Syntax, String> {
    if depth > 128 {
        return Err("lexical expansion exceeds 128".into());
    }
    *nodes += 1;
    if *nodes > 4096 {
        return Err("lexical expansion exceeds 4096 nodes".into());
    }
    if e.op == Op::REF {
        let name = scalar_name(e)?;
        let target = definitions
            .get(name)
            .ok_or_else(|| format!("undefined declarative token {name}"))?;
        if !visiting.insert(name.to_owned()) {
            return Err(format!("cyclic lexical reference {name}"));
        }
        let result = Syntax::node(
            Op::SCOPE,
            vec![expand(target, definitions, visiting, depth + 1, nodes)?],
        );
        visiting.remove(name);
        return Ok(result);
    }
    Ok(Syntax {
        children: e
            .children
            .iter()
            .map(|c| expand(c, definitions, visiting, depth + 1, nodes))
            .collect::<Result<_, _>>()?,
        ..e.clone()
    })
}
fn validate(e: &Syntax, bound: &mut HashSet<String>) -> Result<(), String> {
    match e.op {
        Op::BACKREF => {
            let name = scalar_name(e)?;
            if !bound.contains(name) {
                return Err(format!("unbound SAME_AS({name})"));
            }
        }
        Op::SCOPE => validate(&e.children[0], &mut HashSet::new())?,
        Op::LOOK | Op::NOT => validate(&e.children[0], &mut bound.clone())?,
        Op::CAPTURE => {
            validate(&e.children[0], bound)?;
            bound.insert(scalar_name(e)?.to_owned());
        }
        Op::CHOICE => {
            let mut definite: Option<HashSet<String>> = None;
            for child in &e.children {
                let mut branch = bound.clone();
                validate(child, &mut branch)?;
                if let Some(ref mut definite) = definite {
                    definite.retain(|n| branch.contains(n));
                } else {
                    definite = Some(branch);
                }
            }
            if let Some(definite) = definite {
                bound.extend(definite);
            }
        }
        Op::REPEAT => {
            let child = &e.children[0];
            if e.max < 0 && child.nullable() {
                return Err("nullable unbounded lexical repeat".into());
            }
            let mut iteration = bound.clone();
            validate(child, &mut iteration)?;
            if e.min > 0 {
                bound.extend(iteration);
            }
        }
        _ => {
            for child in &e.children {
                validate(child, bound)?;
            }
        }
    }
    Ok(())
}
fn scalar_name(e: &Syntax) -> Result<&str, String> {
    e.text
        .as_str()
        .ok_or_else(|| "lexical name must be scalar".to_owned())
}
fn convert(e: &Syntax) -> Program {
    let op = match e.op {
        Op::LITERAL => ProgramOp::LITERAL,
        Op::ANY => ProgramOp::ANY,
        Op::XID_IDENTIFIER => ProgramOp::XID_IDENTIFIER,
        Op::XID_START => ProgramOp::XID_START,
        Op::XID_CONTINUE => ProgramOp::XID_CONTINUE,
        Op::EOF => ProgramOp::EOF,
        Op::BOF => ProgramOp::BOF,
        Op::BOL => ProgramOp::BOL,
        Op::EOL => ProgramOp::EOL,
        Op::RANGE => ProgramOp::RANGE,
        Op::EXCEPT => ProgramOp::EXCEPT,
        Op::SEQUENCE => ProgramOp::SEQUENCE,
        Op::CHOICE => ProgramOp::CHOICE,
        Op::REPEAT => ProgramOp::REPEAT,
        Op::LOOK => ProgramOp::LOOK,
        Op::NOT => ProgramOp::NOT,
        Op::CAPTURE => ProgramOp::CAPTURE,
        Op::BACKREF => ProgramOp::BACKREF,
        Op::REF => ProgramOp::REF,
        Op::SCOPE => ProgramOp::SCOPE,
    };
    Program {
        op,
        text: lower_text(&e.text),
        min: e.min,
        max: e.max,
        children: e.children.iter().map(convert).collect(),
    }
}

pub(crate) fn lower_text(value: &unlaxer_ubnf::SourceText) -> unlaxer_codegen::lexical::Text {
    match value {
        unlaxer_ubnf::SourceText::Units(units) => {
            unlaxer_codegen::lexical::Text::Utf16(units.clone())
        }
        unlaxer_ubnf::SourceText::Scalar(text) => {
            unlaxer_codegen::lexical::Text::Scalar(text.to_string())
        }
    }
}

#[cfg(test)]
mod xid_compatibility {
    #[test]
    fn rule_declaration_keeps_the_lexical_reference_rejection() {
        let source =
            include_str!("../../unlaxer-ubnf/tests/fixtures/positive/xid-scalars-rule-shadow.ubnf");
        let file = unlaxer_ubnf::parse(source).unwrap();
        assert_eq!(
            super::compile(&file.grammars[0]).unwrap_err(),
            "undefined declarative token XID_START"
        );
    }
}
