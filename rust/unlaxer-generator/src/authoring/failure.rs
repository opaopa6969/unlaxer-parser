//! LSP-only replay, called after the ordinary frontend has failed. It never
//! changes that frontend's first-error contract or adds work to successful parses.
mod graph;
mod lexical;
mod mapper;
pub use mapper::{document, exceeds_frames, parse_module, reading, retired_end, Document, Reading};

use super::text;
use serde_json::{json, Value};

pub struct Replay {
    pub consumed: usize,
    pub complete: bool,
    pub root_diagnostic: Option<Value>,
}

/// ParseResult positions use DocumentSnapshot, where CR, LF and CRLF each end
/// a line. Module recovery ranges keep the LF-only text::position instead.
fn position(source: &str, at: usize) -> Value {
    let (mut line, mut character, mut previous) = (0, 0, '\0');
    for c in source[..at].chars() {
        match c {
            '\n' if previous == '\r' => {}
            '\r' | '\n' => (line, character) = (line + 1, 0),
            _ => character += c.len_utf16(),
        }
        previous = c;
    }
    json!({"line": line, "character": character})
}

/// Bootstrap parsers do not implement GrammarRule: ruleStack,
/// ruleStackOmitted and relatedInformation are absent, not empty arrays.
fn diagnostic(
    source: &str,
    at: usize,
    consumed: usize,
    expected: &[impl AsRef<str>],
    deepest: &str,
) -> Value {
    let expected = expected.iter().map(AsRef::as_ref).collect::<Vec<_>>();
    let end = at + source[at..].chars().next().map_or(0, char::len_utf8);
    let pos = position(source, at);
    let message = format!(
        "Expected {} (in {deepest})",
        expected
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join(" or ")
    );
    json!({
        "range": {"start": pos, "end": position(source, end)}, "severity": 1,
        "code": "ULX-PARSE-001", "source": "unlaxer", "message": message,
        "data": {
            "schemaVersion": 1, "code": "ULX-PARSE-001", "kind": "syntax",
            "offset": source[..at].encode_utf16().count(),
            "line": pos["line"], "character": pos["character"],
            "consumedLength": source[..consumed].encode_utf16().count(),
            "totalLength": source.encode_utf16().count(),
            "expectedTokens": expected, "expectedHints": expected,
            "expectedParsers": expected, "deepestMatchedRule": deepest
        }
    })
}

/// check が返す CP 範囲と候補。authoring LSP と同じ最遠失敗の再生を使う。
pub fn syntax_failure(source: &str) -> (unlaxer_ubnf::Span, Vec<String>) {
    let replay = graph::replay_failure(source)
        .ok()
        .and_then(|value| value.root_diagnostic);
    let utf16 = replay
        .as_ref()
        .and_then(|d| d["data"]["offset"].as_u64())
        .unwrap_or(0) as usize;
    let mut units = 0;
    let mut start = source.len();
    for (byte, ch) in source.char_indices() {
        if units >= utf16 {
            start = byte;
            break;
        }
        units += ch.len_utf16();
    }
    let end = start + source[start..].chars().next().map_or(0, char::len_utf8);
    let cp = source[..start].chars().count();
    let expected = replay
        .as_ref()
        .and_then(|d| d["data"]["expectedTokens"].as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    (
        unlaxer_ubnf::Span {
            byte_start: start,
            byte_end: end,
            codepoint_start: cp,
            codepoint_end: cp + usize::from(start < end),
        },
        expected,
    )
}
