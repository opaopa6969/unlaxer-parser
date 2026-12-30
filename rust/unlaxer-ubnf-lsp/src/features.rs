use crate::{
    index::Index,
    rpc,
    text::{self, Cursor},
    Error,
};
use serde_json::{json, Value};
use std::sync::OnceLock;
use unlaxer_ubnf::*;

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("authoring-data.json")).unwrap())
}
fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}
pub fn markdown(value: impl Into<String>) -> Value {
    json!({"kind":"markdown","value":value.into()})
}

pub(crate) fn signature_help(
    source: Option<&str>,
    position: &Value,
    stream: bool,
) -> Result<Value, Error> {
    let empty = || json!({"signatures":[],"activeSignature":0,"activeParameter":0});
    let Some(source) = source else {
        return Ok(empty());
    };
    if position.is_null() {
        return Err(rpc::internal());
    }
    let line = rpc::gson_integer(&position["line"], stream).unwrap_or(0);
    let character = rpc::gson_integer(&position["character"], stream).unwrap_or(0);
    let end = usize::try_from(character).map_err(|_| rpc::internal())?;
    let line = source.split('\n').nth(line as usize).unwrap_or_default();
    let prefix = String::from_utf16_lossy(&line.encode_utf16().take(end).collect::<Vec<_>>());
    // The Java pattern searches left to right for an annotation call after the
    // last close paren, using ASCII word and whitespace classes.
    let tail = prefix.rsplit(')').next().unwrap();
    let name = tail.match_indices('@').find_map(|(start, suffix)| {
        let word = &tail[start + suffix.len()..];
        let end = word.find(|c| !text::word(c)).unwrap_or(word.len());
        (end != 0
            && word[end..]
                .trim_start_matches(java_regex_space)
                .starts_with('('))
        .then_some(&tail[start..start + 1 + end])
    });
    let Some(annotation) = data()["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| Some(string(a, "label")) == name)
    else {
        return Ok(empty());
    };
    let label = string(annotation, "signature");
    let mut signature = json!({"label":label,"documentation":markdown(string(annotation,"doc"))});
    if let Some((_, args)) = label
        .split_once('(')
        .and_then(|(before, rest)| rest.split_once(')').map(|(args, _)| (before, args)))
    {
        signature["parameters"] = Value::Array(
            args.split(',')
                .map(|arg| json!({"label":arg.trim()}))
                .collect(),
        );
    }
    let commas = prefix.bytes().filter(|&b| b == b',').count();
    Ok(json!({"signatures":[signature],"activeSignature":0,"activeParameter":commas}))
}

fn java_regex_space(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}
fn help(id: &str) -> Option<String> {
    static CATALOG: OnceLock<Value> = OnceLock::new();
    let catalog = CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../unlaxer-dsl/src/main/resources/ubnf-help/catalog.json"
        ))
        .unwrap()
    });
    let entry = catalog["entries"]
        .as_array()?
        .iter()
        .find(|e| e["id"] == id)?;
    let mut text = format!(
        "{}\n\n{}\n\n```ubnf\n{}\n```",
        string(entry, "title"),
        string(entry, "summary"),
        string(entry, "syntax")
    );
    for detail in entry["details"].as_array()? {
        text.push_str("\n\n");
        text.push_str(detail.as_str()?);
    }
    Some(text)
}
pub(crate) fn keywords() -> &'static Vec<String> {
    static WORDS: OnceLock<Vec<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let file = parse(include_str!("../../../unlaxer-dsl/grammar/ubnf.ubnf"))
            .expect("bundled meta grammar");
        let mut words = Vec::new();
        for grammar in file.grammars {
            for rule in grammar.rules {
                body_words(&rule.body, &mut words);
            }
        }
        for word in ["BOF", "BOL", "EOL"] {
            if !words.iter().any(|v| v == word) {
                words.push(word.into());
            }
        }
        words
    })
}
fn body_words(body: &RuleBody, out: &mut Vec<String>) {
    for seq in &body.alternatives {
        for item in &seq.elements {
            atom_words(&item.element, out);
        }
    }
}
fn atom_words(atom: &AtomicElement, out: &mut Vec<String>) {
    match &atom.kind {
        ElementKind::Terminal(word) => {
            if let Some(word) = word.as_str() {
                if !word.is_empty()
                    && (word.as_bytes()[0].is_ascii_alphabetic() || word.starts_with('_'))
                    && word.chars().all(text::word)
                    && !out.iter().any(|candidate| candidate == word)
                {
                    out.push(word.into());
                }
            }
        }
        ElementKind::Group(b) | ElementKind::Optional(b) | ElementKind::Repeat(b) => {
            body_words(b, out)
        }
        ElementKind::OneOrMore(a) | ElementKind::BoundedRepeat { element: a, .. } => {
            atom_words(a, out)
        }
        ElementKind::Separated { element, separator } => {
            atom_words(element, out);
            atom_words(separator, out);
        }
        _ => {}
    }
}
/// Whether the last `::=` starting at or before the offset opened a token whose expression
/// is still open there. Java: `\btoken\s+\w+\s*` ahead of it, and no `;` after it.
fn lexical_context(source: &str, offset: usize) -> bool {
    let code = text::mask(source);
    let Some(assignment) = code.as_bytes()[..code.len().min(offset + 3)]
        .windows(3)
        .rposition(|window| window == b"::=")
    else {
        return false;
    };
    let name = code[..assignment].trim_end_matches(text::regex_space);
    let gap = name.trim_end_matches(text::word);
    let head = gap.trim_end_matches(text::regex_space);
    name.len() > gap.len()
        && gap.len() > head.len()
        && head
            .strip_suffix("token")
            .is_some_and(|before| text::java_boundary(head, before.len()))
        && !code[assignment..offset.max(assignment)].contains(';')
}
pub fn completion(
    source: &str,
    index: &Index,
    cursor: Cursor,
    empty_line: bool,
    index_offset: Option<usize>,
) -> Value {
    let offset = cursor.byte;
    let line_start = source[..offset].rfind('\n').map_or(0, |i| i + 1);
    let mut prefix = if empty_line {
        String::new()
    } else {
        source[line_start..offset].to_owned()
    };
    if cursor.inside {
        // Java keeps the leading surrogate, which no class below matches.
        prefix.push(char::REPLACEMENT_CHARACTER);
    }
    let prefix = prefix.as_str();
    // Java's leading `.*` stays on one line, and its `\s` is ASCII.
    let one_line = |text: &str| !text.contains(text::java_line_terminator);
    let suffix = prefix.trim_end_matches(text::word);
    if suffix.strip_suffix('@').is_some_and(one_line) {
        return Value::Array(data()["annotations"].as_array().unwrap().iter().map(|a|{
            let label=string(a,"label");
            json!({"label":label,"kind":23,"detail":a["signature"],"documentation":markdown(help(&label[1..]).unwrap_or_else(||string(a,"doc").into())),"insertTextFormat":2,"insertText":&string(a,"snippet")[1..],"filterText":&label[1..]})
        }).collect());
    }
    if prefix.split_once('=').is_some_and(|(before, after)| {
        let mut parts = before
            .split(text::regex_space)
            .filter(|part| !part.is_empty());
        parts.next() == Some("token")
            && parts
                .next()
                .is_some_and(|name| name.chars().all(text::word))
            && parts.next().is_none()
            && !after
                .trim_start_matches(text::regex_space)
                .contains(text::regex_space)
    }) {
        return Value::Array(data()["parsers"].as_array().unwrap().iter().map(|p|json!({"label":p,"kind":7,"detail":"bundled unlaxer parser","sortText":format!("0{}",p.as_str().unwrap())})).collect());
    }
    let whitespace = prefix
        .rsplit_once("@whitespace")
        .is_some_and(|(head, tail)| {
            let tail = tail.trim_start_matches(text::regex_space);
            one_line(head)
                && (tail.starts_with(':') || tail.starts_with('('))
                && tail[1..]
                    .trim_start_matches(text::regex_space)
                    .chars()
                    .all(|c| text::word(c) || c == '.')
        });
    let mut start = offset;
    while let Some((i, c)) = source[..start].char_indices().next_back() {
        if !cursor.inside && (text::java_letter_or_digit(c) || c == '_' || c == '.') {
            start = i;
        } else {
            break;
        }
    }
    // Java: `([A-Za-z_]\w*\.)\w*$` on the line prefix (ASCII \w, last qualifier only).
    // Its `$` also matches before a final line terminator, such as the CR of a CRLF line.
    let qualifier = prefix
        .strip_suffix(text::java_line_terminator)
        .unwrap_or(prefix)
        .trim_end_matches(text::word)
        .strip_suffix('.')
        .and_then(|before| {
            let run = &before[before.trim_end_matches(text::word).len()..];
            let first = run.find(|c: char| c.is_ascii_alphabetic() || c == '_')?;
            Some(format!("{}.", &run[first..]))
        });
    let lexical = index_offset.is_some_and(|offset| lexical_context(source, offset));
    let range = if cursor.inside {
        text::inside(source, offset)
    } else {
        text::Range::new(source, start, offset)
    }
    .json();
    let mut items = Vec::new();
    if whitespace {
        items.push(
            json!({"label":"javaStyle","kind":21,"detail":"組込みの空白・行/block コメント"}),
        );
        items.push(json!({"label":"none","kind":21,"detail":"自動読み飛ばしなし"}));
    }
    if qualifier.is_none() && !whitespace {
        let words = if lexical {
            vec![
                "CHAR_RANGE",
                "NEGATION",
                "LOOKAHEAD",
                "NEGATIVE_LOOKAHEAD",
                "ANY",
                "XID_START",
                "XID_CONTINUE",
                "EOF",
                "BOF",
                "BOL",
                "EOL",
                "CAPTURE",
                "SAME_AS",
            ]
        } else {
            keywords().iter().map(String::as_str).collect()
        };
        for word in words {
            let mut item = json!({"label":word,"kind":14});
            if let Some(help) = help(word) {
                item["documentation"] = markdown(help);
            }
            items.push(item);
        }
        if !lexical {
            for snippet in data()["snippets"].as_array().unwrap() {
                items.push(json!({"label":snippet["label"],"kind":15,"detail":snippet["detail"],"insertTextFormat":2,"insertText":snippet["body"]}));
            }
        }
    }
    if let Some(scope) = index_offset.and_then(|offset| index.scope(offset)) {
        for (name, symbol) in &scope.symbols {
            if scope.unique(name).is_none()
                || ((lexical || whitespace) && symbol.kind != "token")
                || qualifier.as_ref().is_some_and(|q| !name.starts_with(q))
            {
                continue;
            }
            if whitespace
                && (!symbol.detail.java_utf8_stream().contains("::=")
                    || name.eq_ignore_ascii_case("none")
                    || name.eq_ignore_ascii_case("javaStyle"))
            {
                continue;
            }
            items.push(json!({"label":name,"kind":if symbol.kind=="token" {21}else{7},"detail":format!("{} · {}",symbol.kind,symbol.origin),"documentation":markdown(format!("```ubnf\n{}\n```",symbol.detail.java_utf8_stream())),"textEdit":{"range":range,"newText":name}}));
        }
    }
    Value::Array(items)
}
pub fn hover(
    source: &str,
    index: &Index,
    cursor: Cursor,
    empty_line: bool,
    index_offset: Option<usize>,
) -> Value {
    let parsed = || json!({"contents":markdown(if index.valid {"Valid UBNF".into()}else{format!("Parse error at offset {}", index.consumed_length)})});
    // No word or declaration continues through a surrogate pair.
    if cursor.inside {
        return parsed();
    }
    let offset = cursor.byte;
    let mut start = offset;
    let mut end = offset;
    while let Some((i, c)) = source[..start].char_indices().next_back() {
        if text::java_letter_or_digit(c) || c == '_' {
            start = i;
        } else {
            break;
        }
    }
    for (i, c) in source[offset..].char_indices() {
        if text::java_letter_or_digit(c) || c == '_' {
            end = offset + i + c.len_utf8();
        } else {
            break;
        }
    }
    let word = if empty_line { "" } else { &source[start..end] };
    let annotation = !empty_line && start > 0 && source.as_bytes()[start - 1] == b'@';
    if annotation || keywords().iter().any(|k| k == word) {
        if let Some(help) = help(word) {
            return json!({"contents":markdown(help)});
        }
    }
    if annotation {
        if let Some(a) = data()["annotations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| string(a, "label")[1..] == *word)
        {
            return json!({"contents":markdown(format!("**{}**\n\n{}",string(a,"signature"),string(a,"doc")))});
        }
    }
    if let Some(scope) = index_offset.and_then(|offset| index.scope(offset)) {
        if let Some((name, _, _)) = scope
            .uses
            .iter()
            .find(|(_, start, end)| *start <= offset && offset < *end)
        {
            if let Some(symbol) = scope.unique(name) {
                // Each local declaration has one use; imported declarations live elsewhere.
                let local = scope.uses.iter().filter(|(n, _, _)| n == name).count();
                let imported = name.contains('.');
                let refs = if imported {
                    local
                } else {
                    local.saturating_sub(1)
                };
                return json!({"contents":markdown(format!("**{} {}**\n\n```ubnf\n{}\n```\n\n{}\n\n{} reference(s) in this document",symbol.kind,symbol.name,symbol.detail.java_utf8_stream(),symbol.origin,refs))});
            }
        }
    }
    parsed()
}
