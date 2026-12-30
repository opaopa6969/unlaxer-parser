//! Java `UBNFMapper.parseWithSource` as an import sees it: the same acceptance and
//! the same exception text. The ordinary frontend still builds every AST (#1049).
use super::graph::{self, Recognition};
use super::text;
use std::collections::BTreeSet;
use std::path::Path;
use unlaxer_ubnf::{
    parse_authoring, parse_source_with_breaks, source::SourcePoint, AuthoringParse, Diagnostic,
    DiagnosticKind, LosslessSourceSnapshot, SourceText, Span,
};

/// A `grammar Name { ... }` block and its `Name(params) ::=` rules, in bytes.
pub(super) struct Region {
    start: usize,
    end: usize,
    names: BTreeSet<String>,
    /// Bodies of definitions with rule parameters `f/k` (#1114), from after `::=` to `;`:
    /// there an adjacent `f(` is a call.
    locals: Vec<(usize, usize, BTreeSet<String>)>,
}

/// Parse one imported module; the error is Java's `getMessage()`.
pub fn parse_module(source: SourceText, path: &Path) -> Result<LosslessSourceSnapshot, String> {
    let scalar = scalar(&source);
    // ParseContext raises its frame limit before any ordinary failure.
    let recognize = || {
        graph::recognize(&scalar, &prescan(&scalar)).map_err(|at| {
            format!(
                "ULX-PARSE-DEPTH-LIMIT: active parser frames exceed {} at code-point offset {}",
                graph::MAX_FRAMES,
                scalar[..at].chars().count()
            )
        })
    };
    let point = |at: &usize| scalar[..*at].chars().count();
    let breaks = |found: &Recognition| found.breaks.iter().map(point).collect::<Vec<_>>();
    if !needs_recognition(&text::scan(&scalar)) {
        if let Ok(parsed) = parse_source_with_breaks(source.clone(), &[]) {
            return Ok(parsed);
        }
    }
    let found = recognize()?;
    // The frontend may read the run as one name where Java cannot continue.
    if let Some(message) = syntax_message(&source, &scalar, &found) {
        return Err(message);
    }
    parse_source_with_breaks(source.clone(), &breaks(&found))
        .map_err(|error| message(&source, &scalar, &found, &error, path))
}

/// One editor buffer as Java sees it: the base LSP parse and the editor's mapper
/// parse are separate, and only the mapper parse authorizes an AST.
pub struct Document {
    /// The base parse, or `None` when it certainly consumes the whole source.
    pub base: Option<super::Replay>,
    pub parsed: Result<AuthoringParse, Diagnostic>,
}

/// Call only when [`exceeds_frames`] is false: Java drops any other buffer.
/// `lexemes` is the caller's scan of `source`.
pub fn document(source: &str, lexemes: &[text::Lexeme]) -> Document {
    let regions = prescan(source);
    let parameterized = regions.iter().any(|region| !region.names.is_empty());
    let suspicious = needs_recognition(lexemes);
    let mut parsed = parse_authoring(source, &[]);
    if suspicious || parsed.is_err() {
        // `None` when Java's mapper does not accept the syntax.
        let accepted = graph::recognize(source, &regions)
            .ok()
            .filter(|found| found.success && found.consumed == source.len());
        parsed = match accepted {
            Some(found) if found.breaks.is_empty() => parsed,
            Some(found) => {
                let point = |at: &usize| source[..*at].chars().count();
                parse_authoring(source, &found.breaks.iter().map(point).collect::<Vec<_>>())
            }
            // The frontend may accept a spelling that Java's keywords cut short.
            None => parsed.and(Err(Diagnostic {
                kind: DiagnosticKind::Syntax,
                message: String::new(),
                span: Span::default(),
                line: 1,
                column: 1,
            })),
        };
    }
    // The base parse has no PARAMETERIZED_SYNTAX, so a call can fail there alone.
    let base = (suspicious || parameterized || parsed.is_err())
        .then(|| graph::replay(source).ok())
        .flatten();
    Document { base, parsed }
}

/// How `unlaxer check` reads a file: as Java's `UBNFMapper` does (#1146).
pub enum Reading {
    /// Java reads the frontend's tokens, or raises before it reports (parser frames).
    Frontend,
    /// Java ends a keyword inside a name at each of these code points.
    Breaks(Vec<usize>),
    /// Java's syntax rejects the source.
    Rejected,
}

/// Recognizes only what [`document`] would: a frontend failure or a keyword that may run into a name.
pub fn reading(source: &str, frontend_failed: bool) -> Reading {
    if !frontend_failed && !needs_recognition(&text::scan(source)) {
        return Reading::Frontend;
    }
    match graph::recognize(source, &prescan(source)) {
        Err(_) => Reading::Frontend,
        Ok(found) if !found.success || found.consumed != source.len() => Reading::Rejected,
        Ok(found) if found.breaks.is_empty() => Reading::Frontend,
        Ok(found) => Reading::Breaks(
            found
                .breaks
                .iter()
                .map(|at| source[..*at].chars().count())
                .collect(),
        ),
    }
}

/// Java raises for this buffer before it stores the document or publishes anything.
pub fn exceeds_frames(source: &str) -> bool {
    deep(&text::scan(source)) && graph::replay(source).is_err()
}

/// Nesting that could reach Java's parser-frame limit. Even a whole rule body
/// directly inside a bracket takes far fewer frames per level.
fn deep(lexemes: &[text::Lexeme]) -> bool {
    let mut depth = 0usize;
    lexemes.iter().any(|lexeme| {
        match lexeme.text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth > graph::MAX_FRAMES / 32
    })
}

/// Same code points and units, for a recognizer that only tests ASCII syntax.
fn scalar(source: &SourceText) -> String {
    source
        .points()
        .map(|point| match point {
            SourcePoint::Scalar(c) => c,
            SourcePoint::Surrogate(_) => '\u{fffd}',
        })
        .collect()
}

/// Successes of the frontend that Java may still reject or read differently: nesting
/// that could reach Java's parser-frame limit, and a keyword running into a name.
/// Java requires no boundary, so `tokenA = B` is `token A = B` and `= ANYthing` ends
/// at `ANY`. Every other keyword is followed by punctuation, has its own boundary
/// check, or is one that the frontend rejects unless it is cut.
fn needs_recognition(lexemes: &[text::Lexeme]) -> bool {
    let runs = |text: &str, words: &[&str]| {
        words
            .iter()
            .any(|word| text.len() > word.len() && text.starts_with(word))
    };
    deep(lexemes)
        || lexemes.windows(2).any(|pair| {
            let (text, next) = (pair[0].text, pair[1].text);
            match text {
                "=" => runs(next, &["ANY", "EOF", "EMPTY"]),
                "@" => runs(next, &["predicate", "namePredicate"]),
                _ => runs(text, &["token"]) && matches!(next, "=" | "::="),
            }
        })
}

/// `parseInternal`: the root must succeed and consume every unit.
fn syntax_message(source: &SourceText, scalar: &str, found: &Recognition) -> Option<String> {
    if found.success && found.consumed == scalar.len() {
        return None;
    }
    let before = &scalar[..found.consumed];
    let consumed = before.encode_utf16().count();
    let tail: Vec<u16> = source.utf16().into_iter().skip(consumed).take(80).collect();
    let tail = SourceText::from_utf16(tail);
    let tail = tail.java_utf8_stream();
    if !found.success {
        return Some(format!("UBNF パース失敗: {tail}"));
    }
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next()?.encode_utf16().count() + 1;
    Some(format!(
        "UBNF パース失敗: line {line}, column {column} に未消費の入力があります: {tail}"
    ))
}

fn message(
    source: &SourceText,
    scalar: &str,
    found: &Recognition,
    error: &Diagnostic,
    path: &Path,
) -> String {
    if let Some(message) = syntax_message(source, scalar, found) {
        return message;
    }
    // Syntax succeeded, so the mapper rejected a value of the complete file.
    let value = &error.message;
    // Only a rule body can exceed the native AST limit; Java builds it and then
    // rejects the module for having rules.
    if error.kind == DiagnosticKind::NestingLimit {
        let reason = if found.grammars == 1 {
            "only declarative token modules can be imported"
        } else {
            "import requires exactly one grammar"
        };
        return format!("E-MODULE: {reason}: {}", path.display());
    }
    if value.starts_with("E-PARAM-") {
        return format!("{value} (line {}, column {})", error.line, error.column);
    }
    if value.starts_with("duplicate @eval argument ") {
        return value.clone();
    }
    if value.starts_with("E-REGEX-RETIRED: ") {
        return retired(scalar, error);
    }
    if value.starts_with("CHAR_RANGE ") {
        return char_range(scalar, error);
    }
    if error.kind == DiagnosticKind::InvalidValue && value.starts_with("E-TOKEN-") {
        return format!(
            "{value}{}",
            code_points(scalar, error.span.codepoint_start, error.span.codepoint_end)
        );
    }
    error.to_string()
}

fn code_points(source: &str, start: usize, end: usize) -> String {
    let (mut line, mut column, mut previous) = (1, 1, '\0');
    for c in source.chars().take(start) {
        match c {
            '\n' if previous == '\r' => {}
            '\r' | '\n' => (line, column) = (line + 1, 1),
            _ => column += 1,
        }
        previous = c;
    }
    format!(" at code points [{start},{end}), line {line}, column {column}")
}

/// Byte offset of a code point.
fn byte(source: &str, point: usize) -> usize {
    source
        .char_indices()
        .nth(point)
        .map_or(source.len(), |(at, _)| at)
}

fn retired(scalar: &str, error: &Diagnostic) -> String {
    let start = error.span.codepoint_start;
    format!(
        "{}{}",
        error.message,
        code_points(scalar, start, retired_end(scalar, error.span))
    )
}

/// The code point where Java ends `E-REGEX-RETIRED`: the start of the frontend's span
/// plus the spelling without trivia, so a comment or space inside a class name shortens it.
pub fn retired_end(scalar: &str, span: Span) -> usize {
    let start = span.codepoint_start;
    let spelled = &scalar[byte(scalar, start)..byte(scalar, span.codepoint_end)];
    start
        + text::scan(spelled)
            .iter()
            .map(|l| l.text.len())
            .sum::<usize>()
}

/// A CHAR_RANGE outside `@ubnf: v2` names its token and side instead of a position.
fn char_range(scalar: &str, error: &Diagnostic) -> String {
    let before = text::scan(&scalar[..byte(scalar, error.span.codepoint_start)]);
    let Some(equals) = before.iter().rposition(|l| l.text == "=") else {
        return error.to_string();
    };
    let name = &before[equals - 1].text;
    // `tokenA` is one native word when Java ends the keyword inside it.
    let name = match equals.checked_sub(2).map(|i| before[i].text) {
        Some("token") => name,
        _ => name.strip_prefix("token").unwrap_or(name),
    };
    if error.message.contains("minimum exceeds maximum") {
        return format!("CHAR_RANGE token {name} requires minimum <= maximum");
    }
    let side = if before[equals..].iter().any(|l| l.text == ",") {
        "maximum"
    } else {
        "minimum"
    };
    format!("CHAR_RANGE token {name} {side} must be one non-surrogate BMP character")
}

/// `ParameterizedRules.prescan`: names that make an adjacent `Name(` a call.
fn prescan(source: &str) -> Vec<Region> {
    struct Word<'a> {
        text: &'a str,
        start: usize,
        end: usize,
    }
    // The reference scans strings as a token and skips comments, like text::scan;
    // a string is visible only as something that is neither a name nor a symbol.
    let mut words: Vec<Word> = vec![];
    let mut at = 0;
    let b = source.as_bytes();
    while at < b.len() {
        let start = at;
        match b[at] {
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => {
                at += 1;
                continue;
            }
            b'/' if b[at..].starts_with(b"//") => {
                at += source[at..].find(['\n', '\r']).unwrap_or(b.len() - at);
                continue;
            }
            b'/' if b[at..].starts_with(b"/*") => {
                at += source[at + 2..]
                    .find("*/")
                    .map_or(b.len() - at, |end| end + 4);
                continue;
            }
            quote @ (b'\'' | b'"') => {
                at += 1;
                while at < b.len() && b[at] != quote {
                    if b[at] == b'\\' {
                        at += 1;
                    }
                    at += source[at.min(b.len())..]
                        .chars()
                        .next()
                        .map_or(1, char::len_utf8);
                }
                at = (at + 1).min(b.len());
                words.push(Word {
                    text: "'",
                    start: 0,
                    end: 0,
                });
                continue;
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                at += source[at..]
                    .bytes()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                    .count();
            }
            b':' if b[at..].starts_with(b"::=") => at += 3,
            _ => at += source[at..].chars().next().unwrap().len_utf8(),
        }
        words.push(Word {
            text: &source[start..at],
            start,
            end: at,
        });
    }
    let name = |i: usize| words.get(i).is_some_and(|w| text::identifier(w.text));
    let is = |i: usize, t: &str| words.get(i).is_some_and(|w| w.text == t);
    let mut regions = vec![];
    let mut t = 0;
    while t < words.len() {
        if !(is(t, "grammar") && name(t + 1) && is(t + 2, "{")) {
            t += 1;
            continue;
        }
        let (mut end, mut depth) = (t + 2, 0usize);
        while end < words.len() {
            if is(end, "{") {
                depth += 1;
            } else if is(end, "}") {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            end += 1;
        }
        let last = end.min(words.len());
        let inside = |i: usize, t: &str| i < last && is(i, t);
        let digit = |i: usize| {
            i < last && words[i].text.len() == 1 && words[i].text.as_bytes()[0].is_ascii_digit()
        };
        let mut names = BTreeSet::new();
        let mut locals = vec![];
        for i in t + 3..last {
            if !(name(i) && inside(i + 1, "(") && words[i + 1].start == words[i].end) {
                continue;
            }
            let mut j = i + 2;
            let mut rule_parameters = BTreeSet::new();
            let closed = loop {
                j += usize::from(inside(j, "="));
                if !(j < last && name(j)) {
                    break false;
                }
                let parameter = j;
                j += 1;
                // `f/k`: a rule parameter (#1114).
                if inside(j, "/") && digit(j + 1) {
                    j += 2;
                    while digit(j) && words[j].start == words[j - 1].end {
                        j += 1;
                    }
                    rule_parameters.insert(words[parameter].text.to_owned());
                }
                if !inside(j, ",") {
                    break true;
                }
                j += 1;
            };
            if closed && inside(j, ")") && inside(j + 1, "::=") {
                names.insert(words[i].text.to_owned());
                if !rule_parameters.is_empty() {
                    let mut body = j + 2;
                    while body < last && !is(body, ";") {
                        body += 1;
                    }
                    let to = if body < last {
                        words[body].start
                    } else {
                        source.len()
                    };
                    locals.push((words[j + 1].end, to, rule_parameters));
                }
            }
        }
        regions.push(Region {
            start: words[t].start,
            end: words.get(end).map_or(source.len(), |w| w.end),
            names,
            locals,
        });
        t = end + 1;
    }
    regions
}

/// `ParameterizedRuleNameParser`: the end of a call's name at `start`, if it is one.
pub(super) fn call_name(source: &str, start: usize, regions: &[Region]) -> Option<usize> {
    let region = regions
        .iter()
        .rfind(|r| r.start <= start && start < r.end)?;
    let names = &region.names;
    // Rule parameters inside the body of their definition (#1114); the last one wins, as in Java.
    let locals = region
        .locals
        .iter()
        .rfind(|(from, to, _)| *from <= start && start < *to)
        .map(|(_, _, names)| names);
    let rest = &source[start..];
    let name = &rest[..rest.find(|c| !text::word(c)).unwrap_or(rest.len())];
    let builtin = matches!(
        name,
        "CAPTURE" | "SAME_AS" | "CAPTURE_SCOPE" | "COMMIT" | "LABEL" | "CATCH" | "ERROR"
    );
    let call = text::identifier(name)
        && rest[name.len()..].starts_with('(')
        && (names.contains(name) || locals.is_some_and(|l| l.contains(name)))
        && !builtin;
    call.then_some(start + name.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_oracles() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../spec-corpus/ubnf-authoring-lsp/syntax-status.json"
        ))
        .unwrap();
        let mut checked = 0;
        for case in fixture["moduleParses"].as_array().unwrap() {
            let Some(source) = case["files"]["t.ubnf"].as_str() else {
                continue;
            };
            let id = case["id"].as_str().unwrap();
            let parsed = parse_module(source.into(), Path::new("$DIR/t.ubnf"));
            let expected = case["errors"][0].as_str();
            let expected = expected.map(|error| error.strip_prefix("import m: ").unwrap());
            if matches!(id, "parse-two-grammars" | "value-native-depth") {
                // A complete parse; the module loader rejects it.
                assert!(parsed.is_ok());
            } else {
                assert_eq!(parsed.as_ref().err().map(String::as_str), expected, "{id}");
            }
            checked += 1;
        }
        assert_eq!(checked, 30);
    }

    #[test]
    fn keyword_run_keeps_input_positions() {
        let parsed = parse_module("// 😀\ngrammarT{tokenA ::= 'a';}".into(), Path::new("t"));
        let parsed = parsed.unwrap();
        let grammar = &parsed.ast().grammars[0];
        assert_eq!(grammar.name, "T");
        assert_eq!(grammar.tokens[0].name, "A");
        let span = grammar.tokens[0].name_span;
        assert_eq!((span.codepoint_start, span.codepoint_end), (19, 20));
        assert_eq!((span.byte_start, span.byte_end), (22, 23));

        // #1215: 最初の規則以降では tokenA は従来どおり規則名になる。
        let parsed = parse_module(
            "grammar T { R ::= 'r'; tokenA ::= 'a'; }".into(),
            Path::new("t"),
        )
        .unwrap();
        let grammar = &parsed.ast().grammars[0];
        assert!(grammar.tokens.is_empty());
        assert_eq!(grammar.rules[1].name, "tokenA");
        assert_eq!(
            parsed.slice(grammar.rules[1].span).unwrap(),
            "tokenA ::= 'a';"
        );
    }

    #[test]
    fn native_successes_do_not_pay_for_the_recognizer() {
        let needs = |source| needs_recognition(&text::scan(source));
        assert!(!needs(
            "grammar T { @root R ::= ( 'tokenA' ) ; // grammarX\n}"
        ));
        assert!(!needs("grammar T { @predicate('a') R ::= 'a'; }"));
        assert!(!needs("grammar tokens { @root R ::= tokens @kindB; }"));
        assert!(needs("grammar T { tokenA ::= 'a'; }"));
        assert!(needs("grammar T { tokenA = B }"));
        assert!(needs("grammar T { token A = ANYoot R ::= 'a'; }"));
        assert!(needs("grammar T { @predicateR ::= 'a'; }"));
    }
}
