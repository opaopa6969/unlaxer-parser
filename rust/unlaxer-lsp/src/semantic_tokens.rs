use serde_json::{json, Value};
use std::collections::HashMap;
use unlaxer_runtime::source::{Position, Snapshot};

/// Ordered names of the token type and modifier indices in semantic-token data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticTokensLegend {
    pub token_types: Vec<String>,
    pub token_modifiers: Vec<String>,
}
impl Default for SemanticTokensLegend {
    fn default() -> Self {
        Self {
            token_types: vec!["valid".into(), "invalid".into()],
            token_modifiers: vec![],
        }
    }
}

struct Index {
    starts: Vec<usize>,
    ends: Vec<usize>,
    boundaries: Vec<bool>,
}
impl Index {
    // O(source + tokens), including overlapping tokens: never rescan a source prefix per token.
    fn new(text: &str) -> Self {
        let mut result = Self {
            starts: vec![0],
            ends: vec![],
            boundaries: vec![true],
        };
        let mut chars = text.chars().peekable();
        let mut units = 0;
        while let Some(scalar) = chars.next() {
            if scalar == '\r' || scalar == '\n' {
                result.ends.push(units);
                units += 1;
                result.boundaries.push(true);
                if scalar == '\r' && chars.peek() == Some(&'\n') {
                    result.boundaries[units] = false;
                    chars.next();
                    units += 1;
                    result.boundaries.push(true);
                }
                result.starts.push(units);
            } else {
                if scalar.len_utf16() == 2 {
                    result.boundaries.push(false);
                }
                units += scalar.len_utf16();
                result.boundaries.push(true);
            }
        }
        result.ends.push(units);
        result
    }
}

pub(crate) fn validate(
    snapshot: &Snapshot,
    legend: &SemanticTokensLegend,
    data: &[u32],
    multiline: bool,
    overlapping: bool,
) -> Result<(), &'static str> {
    if data.len() % 5 != 0 || data.iter().any(|value| *value > i32::MAX as u32) {
        return Err("invalid semantic token encoding");
    }
    if data.is_empty() {
        return Ok(());
    }
    let allowed_modifiers = if legend.token_modifiers.len() >= 31 {
        i32::MAX as u32
    } else {
        (1 << legend.token_modifiers.len()) - 1
    };
    let index = Index::new(&snapshot.text);
    let (mut line, mut start, mut previous_end) = (0usize, 0usize, 0usize);
    for token in data.chunks_exact(5) {
        line = line
            .checked_add(token[0] as usize)
            .ok_or("semantic token overflow")?;
        start = if token[0] == 0 {
            start
                .checked_add(token[1] as usize)
                .ok_or("semantic token overflow")?
        } else {
            token[1] as usize
        };
        if token[3] >= 65536
            || token[3] as usize >= legend.token_types.len()
            || token[4] & !allowed_modifiers != 0
        {
            return Err("invalid semantic token length or legend index");
        }
        let line_end = *index
            .ends
            .get(line)
            .ok_or("semantic token outside document")?;
        let absolute = index.starts[line]
            .checked_add(start)
            .ok_or("semantic token overflow")?;
        if absolute > line_end {
            return Err("semantic token outside line");
        }
        let raw_end = absolute
            .checked_add(token[2] as usize)
            .ok_or("semantic token overflow")?;
        // LSP 3.17: clients without multiline support interpret excess length at line end.
        let end = if multiline {
            raw_end
        } else {
            raw_end.min(line_end)
        };
        if index.boundaries.get(absolute) != Some(&true)
            || index.boundaries.get(end) != Some(&true)
            || !overlapping && end > absolute && absolute < previous_end
        {
            return Err("invalid semantic token position or overlap");
        }
        previous_end = previous_end.max(end);
    }
    Ok(())
}

/// Per-document base of the next delta. Only the latest result is retained.
#[derive(Default)]
pub(crate) struct Results {
    serial: u64,
    pub latest: HashMap<String, (String, Vec<u32>)>,
}
impl Results {
    pub fn full(&mut self, uri: &str, data: Vec<u32>) -> Value {
        let id = self.remember(uri, &data);
        json!({"resultId":id,"data":data})
    }
    /// An expired or unknown `previous` result is answered in full.
    pub fn delta(&mut self, uri: &str, previous: &str, data: Vec<u32>) -> Value {
        let base = self.latest.remove(uri).filter(|(id, _)| id == previous);
        let id = self.remember(uri, &data);
        match base {
            Some((_, base)) => json!({"resultId":id,"edits":edits(&base, &data)}),
            None => json!({"resultId":id,"data":data}),
        }
    }
    fn remember(&mut self, uri: &str, data: &[u32]) -> String {
        self.serial += 1;
        let id = self.serial.to_string();
        self.latest.insert(uri.into(), (id.clone(), data.to_vec()));
        id
    }
}

/// At most one edit, on whole five-integer groups, turning `previous` into `current`.
fn edits(previous: &[u32], current: &[u32]) -> Vec<Value> {
    let same = |(a, b): &(&[u32], &[u32])| a == b;
    let prefix = previous
        .chunks_exact(5)
        .zip(current.chunks_exact(5))
        .take_while(same)
        .count()
        * 5;
    let (previous, current) = (&previous[prefix..], &current[prefix..]);
    let suffix = previous
        .rchunks_exact(5)
        .zip(current.rchunks_exact(5))
        .take_while(same)
        .count()
        * 5;
    let deleted = previous.len() - suffix;
    let inserted = &current[..current.len() - suffix];
    if deleted == 0 && inserted.is_empty() {
        return vec![];
    }
    vec![json!({"start":prefix,"deleteCount":deleted,"data":inserted})]
}

/// Tokens of validated `data` intersecting a range, re-encoded. Positions past a line or
/// the document are clamped; a reversed range is empty.
pub(crate) fn range(text: &str, data: &[u32], start: Position, end: Position) -> Vec<u32> {
    let index = Index::new(text);
    let offset = |position: Position| match index.starts.get(position.line) {
        Some(start) => start
            .saturating_add(position.character)
            .min(index.ends[position.line]),
        None => *index.ends.last().unwrap(),
    };
    let (from, to) = (offset(start), offset(end));
    let mut result = vec![];
    let (mut line, mut character) = (0, 0);
    let (mut previous_line, mut previous_character) = (0, 0);
    for token in data.chunks_exact(5) {
        line += token[0];
        character = token[1] + if token[0] == 0 { character } else { 0 };
        let start = index.starts[line as usize] + character as usize;
        if start >= to || start + token[2] as usize <= from {
            continue;
        }
        result.push(line - previous_line);
        result.push(if line == previous_line {
            character - previous_character
        } else {
            character
        });
        result.extend_from_slice(&token[2..]);
        (previous_line, previous_character) = (line, character);
    }
    result
}
