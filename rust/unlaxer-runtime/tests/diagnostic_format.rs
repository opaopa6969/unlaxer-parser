//! #856: `unlaxer_runtime::diagnostic_format` against `conformance/diagnostic-format/cases.tsv`,
//! which Java's `DiagnosticFormatterParityTest` measures with `DiagnosticFormatter`.
use unlaxer_runtime::diagnostic_format::{format, format_line_column};

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next().unwrap() {
            't' => '\t',
            'n' => '\n',
            'r' => '\r',
            '\\' => '\\',
            other => panic!("escape {other}"),
        });
    }
    out
}

#[test]
fn rust_formatter_matches_the_java_table() {
    let mut rows = 0;
    for row in include_str!("../../../conformance/diagnostic-format/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let source = unescape(columns[1]);
        // Java clamps a negative offset or line to zero.
        let number = |text: &str| text.parse::<i64>().unwrap().max(0) as usize;
        let output = match columns[0] {
            "offset" => format(&source, number(columns[2]), "m"),
            "line" => format_line_column(&source, number(columns[2]), number(columns[3]), "m"),
            other => panic!("unknown form {other}"),
        };
        assert_eq!(output, unescape(columns[4]), "{row}");
        rows += 1;
    }
    assert_eq!(rows, 192);
}

use unlaxer_runtime::{
    diagnostic_format::line_column, grammar_allows_deferred_diagnostics,
    parse_detailed_shared_with_options, recipes::posix, share_grammar, Diagnostics, Expr,
    ParseContext, ParseMatch, ParseOptions, ParseResult, Rule, Span,
};

fn custom(context: &mut ParseContext<'_>) -> ParseResult {
    let at = context.position();
    Ok(ParseMatch::empty(Span { start: at, end: at }))
}

fn declared(reads_diagnostics: bool, replayable: bool) -> Expr {
    Expr::CustomWith {
        parser: custom,
        reads_diagnostics,
        replayable,
    }
}

fn safety_shape(shape: &str) -> Expr {
    match shape {
        "library" => Expr::sequence([Expr::literal("a"), Expr::choice([Expr::literal("b")])]),
        "undeclared-custom" => Expr::Custom(custom),
        "declared-agnostic" => declared(false, true),
        "declared-reads-diagnostics" => declared(true, true),
        "declared-not-replayable" => declared(false, false),
        "agnostic-with-undeclared-sibling" => {
            Expr::sequence([declared(false, true), Expr::Custom(custom)])
        }
        // An opaque `fn(char) -> bool` predicate, as every Expr::character, is not proven
        // replayable; Java trusts its library class. Only the Auto resolution differs.
        "library-character-class" => posix::alphabet(),
        other => panic!("unknown shape {other}"),
    }
}

#[test]
fn deferred_diagnostics_safety_follows_the_shared_table() {
    let mut rows = 0;
    for row in include_str!("../../../conformance/diagnostic-format/safety.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let rules = vec![Rule {
            name: "Root",
            expression: safety_shape(columns[0]),
        }];
        assert_eq!(
            grammar_allows_deferred_diagnostics(&rules).to_string(),
            columns[2],
            "{row}"
        );
        rows += 1;
    }
    assert_eq!(rows, 7);
}

#[test]
fn farthest_failure_line_and_column_follow_the_shared_table() {
    let grammar = share_grammar(vec![Rule {
        name: "Root",
        expression: Expr::sequence([
            Expr::literal("ab"),
            Expr::choice([Expr::literal("\r\n"), Expr::literal("\n")]),
            Expr::literal("cd"),
        ]),
    }]);
    let options = ParseOptions::default().with_diagnostics(Diagnostics::Detailed);
    let mut rows = 0;
    for row in include_str!("../../../conformance/diagnostic-format/failure.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let input = unescape(columns[0]);
        let diagnostic =
            parse_detailed_shared_with_options(&grammar, 0, false, &input, options).expect_err(row);
        let offset = diagnostic.farthest.offset;
        let (line, column) = line_column(&input, offset);
        assert_eq!(
            [offset, line, column].map(|value| value.to_string()),
            [columns[1], columns[2], columns[3]],
            "{row}"
        );
        rows += 1;
    }
    assert_eq!(rows, 7);
}
