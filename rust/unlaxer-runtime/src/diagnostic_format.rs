//! Java `DiagnosticFormatter` (#856): a source line with a caret under a position.
//!
//! The output is byte-for-byte that of the Java formatter for the same text, which
//! `conformance/diagnostic-format/cases.tsv` checks: positions are code points; CRLF, CR and LF
//! end a line for the line/column of an offset; the displayed line is the text split at LF
//! (a CR stays in it) with the line number clamped to the available lines; and, as in Java,
//! the caret is indented by one space per column, copying a tab where the UTF-16 unit at that
//! index of the line is a tab. Java's negative offsets and lines clamp to zero, which the
//! unsigned Rust arguments cannot express.

/// Zero-based line and column (code points) of a code-point `offset`, clamped to the source.
pub fn line_column(source: &str, offset: usize) -> (usize, usize) {
    let chars: Vec<char> = source.chars().collect();
    let (mut line, mut column) = (0, 0);
    for index in 0..offset.min(chars.len()) {
        match chars[index] {
            // The CR of a CRLF stays on its line; the LF ends it.
            '\r' if chars.get(index + 1) == Some(&'\n') => column += 1,
            '\r' | '\n' => {
                line += 1;
                column = 0;
            }
            _ => column += 1,
        }
    }
    (line, column)
}

/// Java `DiagnosticFormatter.format(source, offset, message)`.
pub fn format(source: &str, offset: usize, message: &str) -> String {
    if source.is_empty() {
        return format_empty(message);
    }
    let (line, column) = line_column(source, offset.min(source.chars().count()));
    format_internal(source, line + 1, column + 1, message)
}

/// Java `DiagnosticFormatter.format(source, line, column, message)` with 1-based numbers.
pub fn format_line_column(source: &str, line: usize, column: usize, message: &str) -> String {
    if source.is_empty() {
        return format_empty(message);
    }
    format_internal(source, line, column, message)
}

fn format_empty(message: &str) -> String {
    format!("error: {message}\n  --> source:0:0\n   |\n   | (empty source)\n   |")
}

fn format_internal(source: &str, line: usize, column: usize, message: &str) -> String {
    let lines: Vec<&str> = source.split('\n').collect();
    let index = line.saturating_sub(1).min(lines.len() - 1);
    let text = lines[index];
    let display_line = index + 1;
    let display_column = column.max(1);
    let number = display_line.to_string();
    let gutter = " ".repeat(number.len());
    let units: Vec<u16> = text.encode_utf16().collect();
    let pointer = (display_column - 1).min(units.len());
    let indent: String = (0..pointer)
        .map(|index| {
            if units[index] == u16::from(b'\t') {
                '\t'
            } else {
                ' '
            }
        })
        .collect();
    format!(
        "error: {message}\n  --> source:{display_line}:{display_column}\n{gutter} |\n{number} | {text}\n{gutter} | {indent}^ {message}"
    )
}
