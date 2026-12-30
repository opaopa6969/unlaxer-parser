//! Structured lexical expressions, shared in meaning with Java's LexicalExpression.
#[allow(clippy::upper_case_acronyms, non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    LITERAL,
    ANY,
    XID_IDENTIFIER,
    XID_START,
    XID_CONTINUE,
    EOF,
    BOF,
    BOL,
    EOL,
    RANGE,
    EXCEPT,
    SEQUENCE,
    CHOICE,
    REPEAT,
    LOOK,
    NOT,
    CAPTURE,
    BACKREF,
    REF,
    SCOPE,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexicalExpression {
    pub op: Op,
    pub text: crate::source::SourceText,
    pub min: i32,
    pub max: i32,
    pub children: Vec<LexicalExpression>,
}
impl LexicalExpression {
    pub fn leaf(op: Op, text: impl Into<crate::source::SourceText>) -> Self {
        Self {
            op,
            text: text.into(),
            min: 0,
            max: 0,
            children: vec![],
        }
    }
    pub fn node(op: Op, children: Vec<Self>) -> Self {
        Self {
            children,
            ..Self::leaf(op, String::new())
        }
    }
    pub fn repeat(child: Self, min: i32, max: i32) -> Self {
        Self {
            min,
            max,
            ..Self::node(Op::REPEAT, vec![child])
        }
    }
    pub fn nullable(&self) -> bool {
        match self.op {
            Op::LITERAL => self.text.is_empty(),
            Op::ANY
            | Op::XID_IDENTIFIER
            | Op::XID_START
            | Op::XID_CONTINUE
            | Op::RANGE
            | Op::EXCEPT => false,
            Op::SEQUENCE => self.children.iter().all(Self::nullable),
            Op::CHOICE => self.children.iter().any(Self::nullable),
            Op::REPEAT => self.min == 0 || self.children[0].nullable(),
            Op::CAPTURE | Op::SCOPE => self.children[0].nullable(),
            _ => true,
        }
    }
}

/// 新しい単純名だけを、宣言がないときに組込み字句へ解決する。
pub fn resolve_scalar_builtins(grammar: &mut crate::GrammarDecl) {
    let declared: std::collections::HashSet<String> = grammar
        .tokens
        .iter()
        .map(|t| t.name.clone())
        .chain(grammar.rules.iter().map(|r| r.name.clone()))
        .collect();
    fn resolve(e: &mut LexicalExpression, declared: &std::collections::HashSet<String>) {
        if e.op == Op::REF {
            if let Some(name) = e.text.as_str() {
                if !declared.contains(name) {
                    let op = match name {
                        "XID_START" => Some(Op::XID_START),
                        "XID_CONTINUE" => Some(Op::XID_CONTINUE),
                        _ => None,
                    };
                    if let Some(op) = op {
                        *e = LexicalExpression::leaf(op, "");
                    }
                }
            }
        }
        for child in &mut e.children {
            resolve(child, declared);
        }
    }
    for token in &mut grammar.tokens {
        if let crate::TokenKind::Declarative { expression } = &mut token.kind {
            resolve(expression, &declared);
        }
    }
}
