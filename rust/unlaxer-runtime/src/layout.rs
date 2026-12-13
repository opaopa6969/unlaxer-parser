//! Indentation-sensitive layout of `@indentation: enabled` grammars (#1113, docs/indentation.md).
//!
//! Pure functions over the raw source, shared by [`crate::Expr::Indentation`]. Horizontal
//! whitespace is space and tab, a line break is CR or LF, and an indentation level is the exact
//! leading whitespace of a line. Positions are byte offsets; every examined byte is ASCII.

/// Skips spaces, tabs and line breaks.
pub(crate) fn skip(input: &str, mut position: usize) -> usize {
    let bytes = input.as_bytes();
    while position < bytes.len() && matches!(bytes[position], b' ' | b'\t' | b'\r' | b'\n') {
        position += 1;
    }
    position
}

/// The leading whitespace of the line when `at` is the first non-blank column of a line.
pub(crate) fn indentation(input: &str, at: usize) -> Option<&str> {
    let bytes = input.as_bytes();
    let mut start = at;
    while start > 0 && matches!(bytes[start - 1], b' ' | b'\t') {
        start -= 1;
    }
    if start > 0 && !matches!(bytes[start - 1], b'\r' | b'\n') {
        return None;
    }
    Some(&input[start..at])
}

fn current(levels: &[Box<str>]) -> &str {
    levels.last().map_or("", |level| level)
}

fn deeper(outer: &str, inner: &str) -> bool {
    inner.len() > outer.len() && inner.starts_with(outer)
}

/// INDENT: the next line is strictly deeper than the current level, which it extends.
/// Returns the end and the new level.
pub(crate) fn indent<'i>(
    levels: &[Box<str>],
    input: &'i str,
    start: usize,
) -> Option<(usize, &'i str)> {
    let end = skip(input, start);
    if end >= input.len() {
        return None;
    }
    let level = indentation(input, end)?;
    deeper(current(levels), level).then_some((end, level))
}

/// NEWLINE: the next line continues the current level; at the end of input only at the base level.
pub(crate) fn newline(levels: &[Box<str>], input: &str, start: usize) -> Option<usize> {
    let end = skip(input, start);
    if end >= input.len() {
        return levels.is_empty().then_some(end);
    }
    (indentation(input, end)? == current(levels)).then_some(end)
}

/// DEDENT: zero width; the next line (or the end of input) returns exactly to an enclosing level.
pub(crate) fn dedent(levels: &[Box<str>], input: &str, start: usize) -> Option<usize> {
    let (innermost, outer) = levels.split_last()?;
    let end = skip(input, start);
    let level = if end >= input.len() {
        ""
    } else {
        indentation(input, end)?
    };
    if !deeper(level, innermost) {
        return None;
    }
    (level.is_empty() || outer.iter().any(|candidate| &**candidate == level)).then_some(start)
}

/// ASI: the statement ends here when the next token starts a later line, is `}` or is the end of
/// input. Consumes the spaces, tabs and line breaks up to that token; reads no parse state.
pub(crate) fn automatic_semicolon(input: &str, start: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    let end = skip(input, start);
    if end >= bytes.len() || bytes[end] == b'}' {
        return Some(end);
    }
    bytes[..end]
        .iter()
        .rev()
        .take_while(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
        .any(|byte| matches!(byte, b'\r' | b'\n'))
        .then_some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(values: &[&str]) -> Vec<Box<str>> {
        values.iter().map(|value| (*value).into()).collect()
    }

    #[test]
    fn indentation_is_the_exact_leading_whitespace_of_a_line() {
        assert_eq!(indentation("a\n \tb", 4), Some(" \t"));
        assert_eq!(indentation("a\r\n  b", 5), Some("  "));
        assert_eq!(indentation("  b", 2), Some("  "));
        assert_eq!(indentation("a b", 2), None);
    }

    #[test]
    fn indent_requires_a_strictly_deeper_extension_of_the_current_level() {
        assert_eq!(indent(&[], ":\n  b", 1), Some((4, "  ")));
        assert_eq!(
            indent(&levels(&["\t"]), "\n  b", 0),
            None,
            "tab then spaces"
        );
        assert_eq!(indent(&levels(&["  "]), "\n  b", 0), None, "same level");
        assert_eq!(indent(&[], ": b", 1), None, "no line break");
        assert_eq!(indent(&[], ":\n  ", 1), None, "end of input");
    }

    #[test]
    fn newline_continues_the_current_level_or_ends_the_input_at_the_base() {
        assert_eq!(newline(&[], "a\n\n  \nb", 1), Some(6));
        assert_eq!(newline(&levels(&["  "]), "a\nb", 1), None);
        assert_eq!(newline(&[], "a\n", 1), Some(2));
        assert_eq!(newline(&levels(&["  "]), "a\n", 1), None);
        assert_eq!(newline(&[], "a b", 1), None);
    }

    #[test]
    fn automatic_semicolon_ends_before_a_line_break_a_brace_or_the_end() {
        assert_eq!(automatic_semicolon("a\n  b", 1), Some(4));
        assert_eq!(
            automatic_semicolon("a\n  b", 4),
            Some(4),
            "break before the cursor"
        );
        assert_eq!(automatic_semicolon("a\r\nb", 1), Some(3));
        assert_eq!(automatic_semicolon("a }", 1), Some(2));
        assert_eq!(automatic_semicolon("a  ", 1), Some(3));
        assert_eq!(automatic_semicolon("a b", 1), None);
        assert_eq!(
            automatic_semicolon("a /*\n*/ b", 8),
            None,
            "comment hides the break"
        );
    }

    #[test]
    fn dedent_returns_to_an_enclosing_level_without_consuming() {
        assert_eq!(dedent(&levels(&["  ", "    "]), "c\n  d", 1), Some(1));
        assert_eq!(dedent(&levels(&["    "]), "c\n  d", 1), None, "unmatched");
        assert_eq!(dedent(&levels(&["  "]), "c\n  d", 1), None, "same level");
        assert_eq!(dedent(&levels(&["  "]), "c\n", 1), Some(1), "end of input");
        assert_eq!(dedent(&[], "c\n", 1), None, "outside a block");
    }
}
