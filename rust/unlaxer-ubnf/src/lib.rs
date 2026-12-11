//! Java-free UBNF syntax frontend. No imports are opened and no code is executed.
pub mod ast;
pub mod auto_commit;
mod codepoint_escapes;
mod lexer;
pub mod lexical;
mod params;
mod parser;
pub mod recovery;
pub mod source;
pub use ast::*;
pub use params::{MAX_EXPANDED_ELEMENTS, MAX_EXPANDED_NESTING};
pub use recovery::parse_with_recovery;
pub use source::SourceText;

/// A finite recursion budget also bounds recursive AST destruction.
pub const MAX_NESTING: usize = 128;

/// The editor's budget for rule bodies (#893). Java has no such count: it drops a buffer at
/// 1024 parser frames, which is below this depth, and reports what is wrong with the rest.
/// The caller provides the stack.
const AUTHORING_NESTING: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticKind {
    Syntax,
    UnsupportedSyntax,
    InvalidValue,
    NestingLimit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub message: String,
    pub span: Span,
    /// One-based line and CP column (including unpaired units). CRLF is one line break.
    pub line: usize,
    pub column: usize,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}
impl std::error::Error for Diagnostic {}

pub(crate) fn diagnostic(
    source: source::SourceRef<'_>,
    span: Span,
    kind: DiagnosticKind,
    message: impl Into<String>,
) -> Diagnostic {
    let (mut line, mut column, mut cr) = (1, 1, false);
    for point in source.points().take(span.codepoint_start) {
        let c = point.value();
        match c {
            13 => {
                line += 1;
                column = 1;
            }
            10 if cr => {}
            10 => {
                line += 1;
                column = 1;
            }
            _ => column += 1,
        }
        cr = c == 13;
    }
    Diagnostic {
        kind,
        message: message.into(),
        span,
        line,
        column,
    }
}

/// Parse the entire UTF-8 input. The first syntax error is returned; no partial AST
/// is presented as success. Backend validation is a separate operation.
/// Parameterized rules are expanded and then `@autoCommit` rules are rewritten
/// ([`auto_commit`], #702), as in the Java frontend.
pub fn parse(source: &str) -> Result<UbnfFile, Diagnostic> {
    parser::parse(source::SourceRef::Scalar(source), lexer::lex(source)?)
        .map(auto_commit::apply_file)
}

/// Source and AST owned by one parse, independent of subsequent parser activity.
/// Imports are recorded but never opened. Offsets are those of this single input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSnapshot {
    source: String,
    ast: UbnfFile,
}

impl SourceSnapshot {
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn ast(&self) -> &UbnfFile {
        &self.ast
    }
    /// Slice using a span's UTF-8 byte bounds, rejecting invalid character boundaries.
    /// Use codepoint_start/end to compare positions with the Java frontend.
    pub fn slice(&self, span: Span) -> Option<&str> {
        self.source.get(span.byte_start..span.byte_end)
    }
}

/// Parse once while retaining the input, without changing the ordinary parse API.
pub fn parse_with_source(source: impl Into<String>) -> Result<SourceSnapshot, Diagnostic> {
    let source = source.into();
    let ast = parse(&source)?;
    Ok(SourceSnapshot { source, ast })
}

/// Like [`parse_with_source`], and an identifier also ends at each code point in
/// `breaks`, as in [`parse_source_with_breaks`]. The nesting limit stays [`MAX_NESTING`].
pub fn parse_with_source_breaks(
    source: impl Into<String>,
    breaks: &[usize],
) -> Result<SourceSnapshot, Diagnostic> {
    let source = source.into();
    let tokens = lexer::break_identifiers(lexer::lex(&source)?, breaks);
    let ast =
        parser::parse(source::SourceRef::Scalar(&source), tokens).map(auto_commit::apply_file)?;
    Ok(SourceSnapshot { source, ast })
}

/// Parse original UTF-8 or UTF-16 source and retain it in a snapshot.
/// Text values such as import specifiers, literals and documentation retain
/// unpaired units in the AST.
/// On a non-scalar source, spans have CP coordinates and unavailable byte bounds
/// (`usize::MAX`); use the snapshot's CP slice to retrieve original units.
pub fn parse_source(source: source::SourceText) -> Result<LosslessSourceSnapshot, Diagnostic> {
    parse_source_within(source, &[], MAX_NESTING)
}

/// Like [`parse_source`] for an editor: more rule-body nesting, and an identifier also ends at each code point in `breaks`.
/// The Java bootstrap keywords need no boundary (`tokenA` is `token A`); the editor
/// passes the boundaries its recognizer established. Positions stay those of the input.
pub fn parse_source_with_breaks(
    source: source::SourceText,
    breaks: &[usize],
) -> Result<LosslessSourceSnapshot, Diagnostic> {
    parse_source_within(source, breaks, AUTHORING_NESTING)
}

fn parse_source_within(
    source: source::SourceText,
    breaks: &[usize],
    nesting: usize,
) -> Result<LosslessSourceSnapshot, Diagnostic> {
    let mut tokens = match &source {
        source::SourceText::Scalar(text) => lexer::lex(text)?,
        source::SourceText::Units(units) => lexer::lex_units(units)?,
    };
    if !breaks.is_empty() {
        tokens = lexer::break_identifiers(tokens, breaks);
    }
    let ast =
        parser::parse_within(source.as_ref(), tokens, nesting).map(auto_commit::apply_file)?;
    Ok(LosslessSourceSnapshot { source, ast })
}

/// The two ASTs of one editor buffer, with the breaks of [`parse_source_with_breaks`].
/// Lint reads `written`, the source before the `@autoCommit` rewrite.
pub struct AuthoringParse {
    pub written: UbnfFile,
    pub file: UbnfFile,
}

pub fn parse_authoring(source: &str, breaks: &[usize]) -> Result<AuthoringParse, Diagnostic> {
    let tokens = lexer::break_identifiers(lexer::lex(source)?, breaks);
    let written =
        parser::parse_within(source::SourceRef::Scalar(source), tokens, AUTHORING_NESTING)?;
    let file = auto_commit::apply_file(written.clone());
    Ok(AuthoringParse { written, file })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LosslessSourceSnapshot {
    source: source::SourceText,
    ast: UbnfFile,
}
impl LosslessSourceSnapshot {
    pub fn source(&self) -> &source::SourceText {
        &self.source
    }
    pub fn ast(&self) -> &UbnfFile {
        &self.ast
    }
    pub fn into_ast(self) -> UbnfFile {
        self.ast
    }
    pub fn slice(&self, span: Span) -> Option<source::SourceText> {
        self.source.slice(span.codepoint_start..span.codepoint_end)
    }
}
