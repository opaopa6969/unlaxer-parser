use super::{SemanticTokensLegend, Snapshot};
use unlaxer_runtime::token::{TokenKind, TokenSource};
use unlaxer_runtime::{token_trace::Limits, ParseOptions, SharedGrammar};

/// The generated legend. The first two entries keep the indices of the legend before
/// grammar coloring.
pub(crate) const TYPES: [&str; 7] = [
    "valid", "invalid", "keyword", "operator", "number", "string", "variable",
];

/// Default coloring of generated servers: the terminals a full successful parse
/// committed, classified by the grammar's own literals and built-in token parsers.
/// Other terminals stay uncolored, and a failed or oversized parse has no tokens.
pub fn grammar_semantic_tokens(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    snapshot: &Snapshot,
    legend: &SemanticTokensLegend,
) -> Vec<u32> {
    let options = ParseOptions::default().with_editor_token_trace(Limits::default());
    let Ok(tree) = unlaxer_runtime::parse_detailed_shared_with_options(
        grammar,
        root,
        whitespace,
        &snapshot.text,
        options,
    ) else {
        return vec![];
    };
    let Some(Ok(leaves)) = tree.token_trace() else {
        return vec![];
    };
    let points: Vec<char> = snapshot.text.chars().collect();
    let mut colored: Vec<(&str, usize, usize)> = vec![];
    let mut end = 0;
    for leaf in leaves {
        let (TokenKind::Consumed, TokenSource::Input(span)) = (leaf.kind, &leaf.source) else {
            continue;
        };
        if span.start == span.end || span.start < end || span.end > points.len() {
            continue;
        }
        let kind = match leaf.label {
            "DigitParser" | "PointParser" | "SignParser" | "EParser" => "number",
            "AlphabetUnderScoreParser" | "AlphabetNumericUnderScoreParser" => "variable",
            "SingleQuoteParser"
            | "DoubleQuoteParser"
            | "BackSlashParser"
            | "WildCardStringParser" => "string",
            "WordParser" | "UnicodeIgnoreCaseWordParser" | "LiteralParser" => {
                let text = &points[span.start..span.end];
                if text.iter().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')) {
                    continue;
                }
                if !text[0].is_ascii() || text[0] == '_' || text[0].is_ascii_alphabetic() {
                    "keyword"
                } else {
                    "operator"
                }
            }
            _ => continue,
        };
        match colored.last_mut() {
            Some((previous, _, previous_end))
                if *previous == kind
                    && *previous_end == span.start
                    && matches!(kind, "number" | "string" | "variable") =>
            {
                *previous_end = span.end
            }
            _ => colored.push((kind, span.start, span.end)),
        }
        end = span.end;
    }
    encode(&points, &colored, legend)
}

/// One entry per line of each span: clients need not support multiline tokens.
fn encode(
    points: &[char],
    colored: &[(&str, usize, usize)],
    legend: &SemanticTokensLegend,
) -> Vec<u32> {
    let mut data = vec![];
    let (mut point, mut line, mut column) = (0, 0, 0);
    let (mut previous_line, mut previous_start) = (0, 0);
    for (kind, span_start, span_end) in colored {
        let kind = legend.token_types.iter().position(|name| name == kind);
        while point < *span_end {
            let inside = point >= *span_start;
            let start = column;
            // Scan to the span boundary or the next line terminator, whichever comes first.
            let limit = if inside { *span_end } else { *span_start };
            while point < limit && !matches!(points[point], '\r' | '\n') {
                column += points[point].len_utf16();
                point += 1;
            }
            if let (true, Some(kind)) = (inside && column > start, kind) {
                let delta = if line == previous_line {
                    start - previous_start
                } else {
                    start
                };
                // Positions fit: a request body, hence the document, is at most 4 MiB.
                data.extend(
                    [line - previous_line, delta, column - start, kind, 0].map(|n| n as u32),
                );
                (previous_line, previous_start) = (line, start);
            }
            if point < limit {
                let crlf = points[point] == '\r' && points.get(point + 1) == Some(&'\n');
                point += if crlf { 2 } else { 1 };
                line += 1;
                column = 0;
            }
        }
    }
    data
}
