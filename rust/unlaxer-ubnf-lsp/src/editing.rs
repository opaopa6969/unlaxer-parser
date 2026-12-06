use crate::{features, rpc, text, Error};
use serde_json::{json, Map, Value};

const TOKEN_TYPES: &[&str] = &[
    "keyword",
    "type",
    "property",
    "macro",
    "string",
    "number",
    "operator",
    "comment",
    "function",
    "namespace",
];

pub(crate) fn semantic_tokens_provider() -> Value {
    json!({"full":true,"legend":{"tokenTypes":TOKEN_TYPES,"tokenModifiers":["declaration"]}})
}

pub(crate) fn semantic_tokens(source: &str) -> Value {
    let mut data = Vec::new();
    let mut previous_line = 0;
    let mut previous_character = 0;
    for (line_number, mut rest) in source.split('\n').enumerate() {
        let mut character = 0;
        while let Some(first) = rest.chars().next() {
            let matched = semantic_word(rest);
            let length = matched.map_or(first.len_utf8(), str::len);
            rest = &rest[length..];
            let units = matched.map_or(first.len_utf16(), |word| word.encode_utf16().count());
            if let Some(word) = matched {
                let kind = match first {
                    '/' => Some(7),
                    '\'' => Some(4),
                    '0'..='9' => Some(5),
                    '@' => Some(3),
                    _ if word == "::=" || OPERATORS.contains(first) => Some(6),
                    _ if features::keywords().iter().any(|keyword| keyword == word) => Some(
                        if word.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
                            8
                        } else {
                            0
                        },
                    ),
                    _ if word.contains('.') => Some(9),
                    'A'..='Z' if word.bytes().all(|b| !b.is_ascii_lowercase()) => Some(2),
                    'A'..='Z' => Some(1),
                    _ => None,
                };
                if let Some(kind) = kind {
                    let delta_line = line_number - previous_line;
                    let delta_character = if delta_line == 0 {
                        character - previous_character
                    } else {
                        character
                    };
                    data.extend([delta_line, delta_character, units, kind, 0]);
                    previous_line = line_number;
                    previous_character = character;
                }
                if first == '/' {
                    break;
                }
            }
            character += units;
        }
    }
    json!({"data":data})
}

const OPERATORS: &str = "|;{}()[]=+*?%,";

fn semantic_word(rest: &str) -> Option<&str> {
    let identifier = rest.strip_prefix('@').unwrap_or(rest);
    if identifier.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        let end = identifier
            .find(|c| !(text::word(c) || c == '.'))
            .unwrap_or(identifier.len());
        return Some(&rest[..rest.len() - identifier.len() + end]);
    }
    if rest.starts_with("//") {
        return Some(&rest[..rest.find(java_line_ending).unwrap_or(rest.len())]);
    }
    if let Some(literal) = rest.strip_prefix('\'') {
        let mut next = literal.char_indices().peekable();
        let mut escaped_quote = None;
        while let Some((index, c)) = next.next() {
            if c == '\'' {
                return Some(&rest[..index + 2]);
            }
            if c == '\\'
                && next
                    .peek()
                    .is_some_and(|&(_, after)| !java_line_ending(after))
            {
                let (index, after) = next.next().unwrap();
                if after == '\'' {
                    // The regex can backtrack from the escape to a plain
                    // backslash and treat this quote as the closing quote.
                    escaped_quote = Some(index + 2);
                }
            }
        }
        return escaped_quote.map(|end| &rest[..end]);
    }
    if rest.starts_with(|c: char| c.is_ascii_digit()) {
        return Some(
            &rest[..rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len())],
        );
    }
    if rest.starts_with("::=") {
        return Some(&rest[..3]);
    }
    rest.starts_with(|c| OPERATORS.contains(c))
        .then(|| &rest[..1])
}

fn java_line_ending(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

pub(crate) fn code_actions(params: &Value, stream: bool) -> Result<Value, Error> {
    let document = &params["textDocument"];
    let diagnostics = &params["context"]["diagnostics"];
    if document.is_null() || diagnostics.is_null() {
        return Err(rpc::internal());
    }
    let uri = rpc::gson_string(&document["uri"]);
    let mut actions = Vec::new();
    for diagnostic in items(diagnostics) {
        if diagnostic.is_null() {
            return Err(rpc::internal());
        }
        if diagnostic["code"] != "W-TOKEN-UNRESOLVED" {
            continue;
        }
        let message = rpc::gson_string(&diagnostic["message"]).ok_or_else(rpc::internal)?;
        let mut rest = message.as_str();
        while let Some((_, tail)) = rest.split_once('\'') {
            let Some(end) = tail.find('\'') else {
                break;
            };
            let candidate = &tail[..end];
            if !candidate.contains('.')
                || !candidate
                    .split('.')
                    .all(|word| !word.is_empty() && word.chars().all(text::word))
            {
                rest = tail;
                continue;
            }
            rest = &tail[end + 1..];
            let uri = uri.as_ref().ok_or_else(rpc::internal)?;
            let diagnostic = diagnostic_json(diagnostic, &message, stream);
            if diagnostic["range"].is_null() {
                return Err(rpc::internal());
            }
            let edit = json!({"range":diagnostic["range"],"newText":candidate});
            actions.push(json!({
                "title": format!("Replace with '{candidate}'"),
                "kind": "quickfix",
                "diagnostics": [diagnostic],
                "edit": {"changes": {uri: [edit]}}
            }));
        }
    }
    Ok(Value::Array(actions))
}

fn items(value: &Value) -> &[Value] {
    value
        .as_array()
        .map_or_else(|| std::slice::from_ref(value), Vec::as_slice)
}

fn fields<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Object(Map::from_iter(
        entries
            .into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, value)| (key.into(), value)),
    ))
}

fn string(value: &Value) -> Value {
    json!(rpc::gson_string(value))
}

fn range(value: &Value, stream: bool) -> Value {
    if value.is_null() {
        return Value::Null;
    }
    let point = |value: &Value| {
        if value.is_null() {
            Value::Null
        } else {
            json!({"line":rpc::gson_integer(&value["line"], stream).unwrap_or(0),
                   "character":rpc::gson_integer(&value["character"], stream).unwrap_or(0)})
        }
    };
    fields([
        ("start", point(&value["start"])),
        ("end", point(&value["end"])),
    ])
}

fn diagnostic_json(input: &Value, message: &str, stream: bool) -> Value {
    let description = &input["codeDescription"];
    let related = &input["relatedInformation"];
    let tags = &input["tags"];
    let known_enum = |value: &Value, last| {
        json!(rpc::gson_integer(value, stream).filter(|code| (1..=last).contains(code)))
    };
    fields([
        ("code", input["code"].clone()),
        ("message", json!(message)),
        ("range", range(&input["range"], stream)),
        ("source", string(&input["source"])),
        ("severity", known_enum(&input["severity"], 4)),
        ("data", diagnostic_data(&input["data"])),
        (
            "codeDescription",
            if description.is_null() {
                Value::Null
            } else {
                fields([("href", string(&description["href"]))])
            },
        ),
        (
            "tags",
            if tags.is_null() {
                Value::Null
            } else {
                Value::Array(items(tags).iter().map(|tag| known_enum(tag, 2)).collect())
            },
        ),
        (
            "relatedInformation",
            if related.is_null() {
                Value::Null
            } else {
                Value::Array(
                    items(related)
                        .iter()
                        .map(|info| {
                            if info.is_null() {
                                return Value::Null;
                            }
                            let location = &info["location"];
                            fields([
                                ("message", string(&info["message"])),
                                (
                                    "location",
                                    if location.is_null() {
                                        Value::Null
                                    } else {
                                        fields([
                                            ("uri", string(&location["uri"])),
                                            ("range", range(&location["range"], stream)),
                                        ])
                                    },
                                ),
                            ])
                        })
                        .collect(),
                )
            },
        ),
    ])
}

fn diagnostic_data(value: &Value) -> Value {
    // Gson omits null object members even inside Diagnostic.data, while
    // retaining null array slots and the original number values.
    match value {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(key, value)| (key.clone(), diagnostic_data(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(diagnostic_data).collect()),
        value => value.clone(),
    }
}
