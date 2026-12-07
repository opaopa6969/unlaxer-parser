use crate::{diagnostic, Diagnostic, DiagnosticKind, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Identifier(String),
    Number(String),
    Quoted(String),
    Symbol(char),
    Define,
    Eof,
}

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    pub span: Span,
}

pub(crate) fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    let mut chars = source.char_indices().peekable();
    let mut cp = 0;
    let mut tokens = Vec::new();
    while let Some((start, c)) = chars.next() {
        let cp_start = cp;
        cp += 1;
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}') {
            continue;
        }
        if c == '/' && chars.peek().is_some_and(|(_, c)| *c == '/') {
            chars.next();
            cp += 1;
            while chars.peek().is_some_and(|(_, c)| !matches!(c, '\r' | '\n')) {
                chars.next();
                cp += 1;
            }
            continue;
        }
        let kind = if c.is_ascii_alphabetic() || c == '_' {
            while chars
                .peek()
                .is_some_and(|(_, c)| c.is_ascii_alphanumeric() || *c == '_')
            {
                chars.next();
                cp += 1;
            }
            Kind::Identifier(
                source[start..chars.peek().map_or(source.len(), |(i, _)| *i)].to_owned(),
            )
        } else if c.is_ascii_digit() {
            while chars.peek().is_some_and(|(_, c)| c.is_ascii_digit()) {
                chars.next();
                cp += 1;
            }
            Kind::Number(source[start..chars.peek().map_or(source.len(), |(i, _)| *i)].to_owned())
        } else if c == '\'' {
            let mut value = String::new();
            let mut closed = false;
            while let Some((_, c)) = chars.next() {
                cp += 1;
                if c == '\'' {
                    closed = true;
                    break;
                }
                if c == '\\' {
                    let Some((_, next)) = chars.next() else {
                        break;
                    };
                    cp += 1;
                    match next {
                        'n' => value.push('\n'),
                        'r' => value.push('\r'),
                        't' => value.push('\t'),
                        '\\' => value.push('\\'),
                        '\'' => value.push('\''),
                        _ => {
                            value.push('\\');
                            value.push(next);
                        }
                    }
                } else {
                    value.push(c);
                }
            }
            if !closed {
                return Err(diagnostic(
                    crate::source::SourceRef::Scalar(source),
                    Span {
                        byte_start: start,
                        byte_end: source.len(),
                        codepoint_start: cp_start,
                        codepoint_end: cp,
                    },
                    DiagnosticKind::Syntax,
                    "unterminated single-quoted literal",
                ));
            }
            Kind::Quoted(value)
        } else if c == ':' && source[start..].starts_with("::=") {
            chars.next();
            chars.next();
            cp += 2;
            Kind::Define
        } else if "@{}[]():;,=.|+?*%".contains(c) {
            Kind::Symbol(c)
        } else {
            return Err(diagnostic(
                crate::source::SourceRef::Scalar(source),
                Span {
                    byte_start: start,
                    byte_end: start + c.len_utf8(),
                    codepoint_start: cp_start,
                    codepoint_end: cp,
                },
                DiagnosticKind::UnsupportedSyntax,
                if source[start..].starts_with("/*") {
                    "UBNF block comments are unsupported; use // comments".to_owned()
                } else {
                    format!("unexpected character {c:?}")
                },
            ));
        };
        tokens.push(Token {
            kind,
            span: Span {
                byte_start: start,
                byte_end: chars.peek().map_or(source.len(), |(i, _)| *i),
                codepoint_start: cp_start,
                codepoint_end: cp,
            },
        });
    }
    tokens.push(Token {
        kind: Kind::Eof,
        span: Span {
            byte_start: source.len(),
            byte_end: source.len(),
            codepoint_start: cp,
            codepoint_end: cp,
        },
    });
    Ok(tokens)
}

/// Scan original UTF-16 code points. In particular, comments are skipped in the
/// original input, not in a string with substituted surrogate characters.
pub(crate) fn lex_units(units: &[u16]) -> Result<Vec<Token>, Diagnostic> {
    use crate::source::{SourcePoint, SourceRef};
    let source = SourceRef::Units(units);
    let points: Vec<_> = source.points().collect();
    let span = |start, end| Span {
        byte_start: usize::MAX,
        byte_end: usize::MAX,
        codepoint_start: start,
        codepoint_end: end,
    };
    let scalar = |i: usize| match points.get(i) {
        Some(SourcePoint::Scalar(c)) => Some(*c),
        _ => None,
    };
    let mut at = 0;
    let mut tokens = Vec::new();
    while at < points.len() {
        let start = at;
        at += 1;
        let c = scalar(start);
        if c.is_some_and(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}')) {
            continue;
        }
        if c == Some('/') && scalar(at) == Some('/') {
            at += 1;
            while at < points.len() && !matches!(scalar(at), Some('\r' | '\n')) {
                at += 1;
            }
            continue;
        }
        let kind = if c.is_some_and(|c| c.is_ascii_alphabetic() || c == '_') {
            while scalar(at).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                at += 1;
            }
            Kind::Identifier((start..at).map(|i| scalar(i).unwrap()).collect())
        } else if c.is_some_and(|c| c.is_ascii_digit()) {
            while scalar(at).is_some_and(|c| c.is_ascii_digit()) {
                at += 1;
            }
            Kind::Number((start..at).map(|i| scalar(i).unwrap()).collect())
        } else if c == Some('\'') {
            let mut value = String::new();
            let mut closed = false;
            while at < points.len() {
                let Some(c) = scalar(at) else {
                    return Err(diagnostic(
                        source,
                        span(at, at + 1),
                        DiagnosticKind::UnsupportedSyntax,
                        "non-scalar UTF-16 literal requires lossless AST support",
                    ));
                };
                at += 1;
                if c == '\'' {
                    closed = true;
                    break;
                }
                if c == '\\' {
                    if at == points.len() {
                        break;
                    }
                    let Some(next) = scalar(at) else {
                        return Err(diagnostic(
                            source,
                            span(at, at + 1),
                            DiagnosticKind::UnsupportedSyntax,
                            "non-scalar UTF-16 literal requires lossless AST support",
                        ));
                    };
                    at += 1;
                    match next {
                        'n' => value.push('\n'),
                        'r' => value.push('\r'),
                        't' => value.push('\t'),
                        '\\' => value.push('\\'),
                        '\'' => value.push('\''),
                        _ => {
                            value.push('\\');
                            value.push(next);
                        }
                    }
                } else {
                    value.push(c);
                }
            }
            if !closed {
                return Err(diagnostic(
                    source,
                    span(start, at),
                    DiagnosticKind::Syntax,
                    "unterminated single-quoted literal",
                ));
            }
            Kind::Quoted(value)
        } else if c == Some(':') && scalar(at) == Some(':') && scalar(at + 1) == Some('=') {
            at += 2;
            Kind::Define
        } else if c.is_some_and(|c| "@{}[]():;,=.|+?*%".contains(c)) {
            Kind::Symbol(c.unwrap())
        } else {
            return Err(diagnostic(
                source,
                span(start, at),
                DiagnosticKind::UnsupportedSyntax,
                if c == Some('/') && scalar(at) == Some('*') {
                    "UBNF block comments are unsupported; use // comments".to_owned()
                } else if let Some(c) = c {
                    format!("unexpected character {c:?}")
                } else {
                    format!(
                        "unexpected UTF-16 surrogate U+{:04X}",
                        points[start].value()
                    )
                },
            ));
        };
        tokens.push(Token {
            kind,
            span: span(start, at),
        });
    }
    tokens.push(Token {
        kind: Kind::Eof,
        span: span(at, at),
    });
    Ok(tokens)
}
