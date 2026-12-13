use crate::source::{SourcePoint, SourceRef, SourceText};
use crate::{diagnostic, Diagnostic, DiagnosticKind, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Identifier(String),
    Number(String),
    Quoted(SourceText),
    Symbol(char),
    Define,
    Eof,
}

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    pub span: Span,
    pub storage: std::ops::Range<usize>,
}

pub(crate) fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    lex_points(
        SourceRef::Scalar(source),
        source
            .char_indices()
            .map(|(offset, point)| (offset, Ok(point))),
    )
}

/// End ASCII identifiers at the given code points. Only an editor asks for this.
pub(crate) fn break_identifiers(tokens: Vec<Token>, breaks: &[usize]) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len() + breaks.len());
    for mut token in tokens {
        for &at in breaks {
            let Kind::Identifier(text) = &mut token.kind else {
                break;
            };
            let from = token.span.codepoint_start;
            if at <= from || at >= token.span.codepoint_end {
                continue;
            }
            // An identifier is ASCII: code points, bytes and units advance alike.
            let width = at - from;
            let rest = text.split_off(width);
            let mut head = token.clone();
            head.span.codepoint_end = at;
            head.storage.end = head.storage.start + width;
            token.span.codepoint_start = at;
            token.storage.start = head.storage.end;
            if head.span.byte_start != usize::MAX {
                head.span.byte_end = head.span.byte_start + width;
                token.span.byte_start = head.span.byte_end;
            }
            token.kind = Kind::Identifier(rest);
            out.push(head);
        }
        out.push(token);
    }
    out
}

pub(crate) fn lex_units(units: &[u16]) -> Result<Vec<Token>, Diagnostic> {
    let source = SourceRef::Units(units);
    let mut offset = 0;
    let points = source.points().map(|point| {
        let start = offset;
        offset += point.utf16_len();
        let point = match point {
            SourcePoint::Scalar(c) => Ok(c),
            SourcePoint::Surrogate(unit) => Err(unit),
        };
        (start, point)
    });
    lex_points(source, points)
}

fn lex_points(
    source: SourceRef<'_>,
    points: impl Iterator<Item = (usize, Result<char, u16>)>,
) -> Result<Vec<Token>, Diagnostic> {
    let mut chars = points.peekable();
    let span = |start, end, codepoint_start, codepoint_end| {
        let (byte_start, byte_end) = match source {
            SourceRef::Scalar(_) => (start, end),
            SourceRef::Units(_) => (usize::MAX, usize::MAX),
        };
        Span {
            byte_start,
            byte_end,
            codepoint_start,
            codepoint_end,
        }
    };
    let mut cp = 0;
    let mut tokens = Vec::new();
    // `/` is a symbol only before a number, after optional trivia (`f/2`, #1114). Any other
    // `/` is still the first unexpected character, so later input cannot report earlier.
    let mut slash: Option<(usize, usize)> = None;
    let slash_error = |(start, cp_start): (usize, usize)| {
        diagnostic(
            source,
            span(start, start + 1, cp_start, cp_start + 1),
            DiagnosticKind::UnsupportedSyntax,
            "unexpected character '/'",
        )
    };
    while let Some((start, c)) = chars.next() {
        let cp_start = cp;
        cp += 1;
        if let (Some(at), Err(_)) = (slash, c) {
            return Err(slash_error(at));
        }
        let c = c.map_err(|unit| {
            diagnostic(
                source,
                span(start, start + 1, cp_start, cp),
                DiagnosticKind::UnsupportedSyntax,
                format!("unexpected UTF-16 unit U+{unit:04X}"),
            )
        })?;
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}') {
            continue;
        }
        if c == '/' && chars.peek().is_some_and(|(_, c)| *c == Ok('/')) {
            chars.next();
            cp += 1;
            while chars
                .peek()
                .is_some_and(|(_, c)| !matches!(c, Ok('\r' | '\n')))
            {
                chars.next();
                cp += 1;
            }
            continue;
        }
        if c == '/' && chars.peek().is_some_and(|(_, c)| *c == Ok('*')) {
            chars.next();
            cp += 1;
            let mut closed = false;
            let mut star = false;
            for (_, point) in chars.by_ref() {
                cp += 1;
                if star && point == Ok('/') {
                    closed = true;
                    break;
                }
                star = point == Ok('*');
            }
            if !closed {
                if let Some(at) = slash {
                    return Err(slash_error(at));
                }
                return Err(diagnostic(
                    source,
                    span(start, start + 2, cp_start, cp_start + 2),
                    DiagnosticKind::Syntax,
                    "unterminated block comment",
                ));
            }
            continue;
        }
        if let Some(at) = slash.take() {
            if !c.is_ascii_digit() {
                return Err(slash_error(at));
            }
        }
        let kind = if c.is_ascii_alphabetic() || c == '_' {
            while chars
                .peek()
                .is_some_and(|(_, c)| c.is_ok_and(|c| c.is_ascii_alphanumeric() || c == '_'))
            {
                chars.next();
                cp += 1;
            }
            Kind::Identifier(ascii_slice(
                source,
                start,
                chars.peek().map_or(source.len(), |(i, _)| *i),
            ))
        } else if c.is_ascii_digit() {
            while chars
                .peek()
                .is_some_and(|(_, c)| c.is_ok_and(|c| c.is_ascii_digit()))
            {
                chars.next();
                cp += 1;
            }
            Kind::Number(ascii_slice(
                source,
                start,
                chars.peek().map_or(source.len(), |(i, _)| *i),
            ))
        } else if c == '\'' {
            let mut value = QuotedValue::default();
            let mut closed = false;
            while let Some((_, point)) = chars.next() {
                cp += 1;
                if point == Ok('\'') {
                    closed = true;
                    break;
                }
                if point != Ok('\\') {
                    value.push(point);
                    continue;
                }
                let Some((_, next)) = chars.next() else {
                    break;
                };
                cp += 1;
                let escaped = match next {
                    Ok('n') => '\n',
                    Ok('r') => '\r',
                    Ok('t') => '\t',
                    Ok('\\') => '\\',
                    Ok('\'') => '\'',
                    _ => {
                        value.push(Ok('\\'));
                        value.push(next);
                        continue;
                    }
                };
                value.push(Ok(escaped));
            }
            if !closed {
                return Err(diagnostic(
                    source,
                    span(start, source.len(), cp_start, cp),
                    DiagnosticKind::Syntax,
                    "unterminated single-quoted literal",
                ));
            }
            Kind::Quoted(value.finish())
        } else if c == ':' && source.starts_with_ascii(start, "::=") {
            chars.next();
            chars.next();
            cp += 2;
            Kind::Define
        } else if c == '/' {
            slash = Some((start, cp_start));
            Kind::Symbol(c)
        } else if "@{}[]():;,=.|+?*%".contains(c) {
            Kind::Symbol(c)
        } else {
            return Err(diagnostic(
                source,
                span(start, start + source.width(c), cp_start, cp),
                DiagnosticKind::UnsupportedSyntax,
                format!("unexpected character {c:?}"),
            ));
        };
        let end = chars.peek().map_or(source.len(), |(i, _)| *i);
        tokens.push(Token {
            kind,
            span: span(start, end, cp_start, cp),
            storage: start..end,
        });
    }
    if let Some(at) = slash {
        return Err(slash_error(at));
    }
    tokens.push(Token {
        kind: Kind::Eof,
        span: span(source.len(), source.len(), cp, cp),
        storage: source.len()..source.len(),
    });
    Ok(tokens)
}

fn ascii_slice(source: SourceRef<'_>, start: usize, end: usize) -> String {
    source
        .scalar_slice(start, end)
        .expect("ASCII tokens")
        .into_owned()
}

#[derive(Default)]
struct QuotedValue {
    scalar: String,
    units: Option<Vec<u16>>,
}

impl QuotedValue {
    fn push(&mut self, point: Result<char, u16>) {
        match point {
            Ok(point) => match &mut self.units {
                Some(units) => units.extend_from_slice(point.encode_utf16(&mut [0; 2])),
                None => self.scalar.push(point),
            },
            Err(unit) => self
                .units
                .get_or_insert_with(|| self.scalar.encode_utf16().collect())
                .push(unit),
        }
    }

    fn finish(self) -> SourceText {
        match self.units {
            Some(units) => SourceText::Units(units.into_boxed_slice()),
            None => self.scalar.into(),
        }
    }
}
