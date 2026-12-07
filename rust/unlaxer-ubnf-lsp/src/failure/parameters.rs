//! LSP replay of ParameterizedRules.prescan, including incomplete input.
//! Byte spans are internal; protocol positions are converted only at the boundary.
use super::text;
use std::collections::BTreeSet;

struct Token<'a> {
    kind: char,
    start: usize,
    end: usize,
    word: &'a str,
}
pub(super) struct Region<'a> {
    start: usize,
    end: usize,
    names: BTreeSet<&'a str>,
}

pub(super) fn scan(source: &str) -> Vec<Region<'_>> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < source.len() {
        let c = source[at..].chars().next().unwrap();
        if text::regex_space(c) {
            at += c.len_utf8();
            continue;
        }
        if source[at..].starts_with("//") {
            at += source[at..].find(['\r', '\n']).unwrap_or(source.len() - at);
            continue;
        }
        if source[at..].starts_with("/*") {
            at = source[at + 2..]
                .find("*/")
                .map_or(source.len(), |i| at + 4 + i);
            continue;
        }
        let start = at;
        if c == '\'' || c == '"' {
            at += 1;
            while at < source.len() {
                let next = source[at..].chars().next().unwrap();
                at += next.len_utf8();
                if next == c {
                    break;
                }
                if next == '\\' {
                    at += source[at..].chars().next().map_or(0, char::len_utf8);
                }
            }
            tokens.push(Token {
                kind: '\'',
                start: 0,
                end: 0,
                word: "",
            });
            continue;
        }
        let kind = if c.is_ascii_alphabetic() || c == '_' {
            while at < source.len() && source[at..].chars().next().is_some_and(text::word) {
                at += 1;
            }
            '\0'
        } else if source[at..].starts_with("::=") {
            at += 3;
            '\x01'
        } else {
            at += c.len_utf8();
            c
        };
        tokens.push(Token {
            kind,
            start,
            end: at,
            word: &source[start..at],
        });
    }
    let mut regions = Vec::new();
    let mut i = 0;
    while i + 2 < tokens.len() {
        if tokens[i].word != "grammar" || tokens[i + 1].kind != '\0' || tokens[i + 2].kind != '{' {
            i += 1;
            continue;
        }
        let mut end = i + 2;
        let mut depth = 0;
        while end < tokens.len() {
            match tokens[end].kind {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            end += 1;
        }
        let mut names = BTreeSet::new();
        let body = &tokens[i + 3..end];
        for (t, name) in body.iter().enumerate() {
            if name.kind != '\0'
                || !body
                    .get(t + 1)
                    .is_some_and(|open| open.kind == '(' && open.start == name.end)
            {
                continue;
            }
            let mut j = t + 2;
            loop {
                if body.get(j).is_some_and(|token| token.kind == '=') {
                    j += 1;
                }
                if !body.get(j).is_some_and(|token| token.kind == '\0') {
                    break;
                }
                j += 1;
                if body.get(j).is_some_and(|token| token.kind == ',') {
                    j += 1;
                    continue;
                }
                if body.get(j).is_some_and(|token| token.kind == ')')
                    && body.get(j + 1).is_some_and(|token| token.kind == '\x01')
                {
                    names.insert(name.word);
                }
                break;
            }
        }
        regions.push(Region {
            start: tokens[i].start,
            end: tokens.get(end).map_or(source.len(), |t| t.end),
            names,
        });
        i = end + 1;
    }
    regions
}

pub(super) fn name_end(source: &str, at: usize, regions: &[Region<'_>]) -> Option<usize> {
    let first = source[at..].chars().next()?;
    if !first.is_ascii_alphabetic() && first != '_' {
        return None;
    }
    let end = at
        + source[at..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
    let name = &source[at..end];
    if !source[end..].starts_with('(')
        || [
            "CAPTURE",
            "SAME_AS",
            "CAPTURE_SCOPE",
            "COMMIT",
            "LABEL",
            "CATCH",
            "ERROR",
        ]
        .contains(&name)
    {
        return None;
    }
    regions
        .iter()
        .any(|r| r.start <= at && at < r.end && r.names.contains(name))
        .then_some(end)
}
