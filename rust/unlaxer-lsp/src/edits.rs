use super::*;

/// LSP 3.17 clamps a character past its line end; a missing line or a split surrogate
/// pair is invalid. Returns a UTF-8 byte offset.
fn change_offset(text: &str, position: &Value) -> Option<usize> {
    let mut line = position["line"].as_u64()?;
    let character = position["character"].as_u64()?;
    let mut start = 0;
    while line > 0 {
        let terminator = start + text[start..].find(['\r', '\n'])?;
        start = terminator
            + if text[terminator..].starts_with("\r\n") {
                2
            } else {
                1
            };
        line -= 1;
    }
    let content = text[start..].split(['\r', '\n']).next().unwrap_or("");
    let mut units = 0u64;
    for (offset, scalar) in content.char_indices() {
        if units == character {
            return Some(start + offset);
        }
        units += scalar.len_utf16() as u64;
        if units > character {
            return None;
        }
    }
    Some(start + content.len())
}

/// Apply ordered content changes. `base` is the client's current text when known; a full
/// replacement establishes a new base for the changes after it.
pub(crate) fn apply_changes(base: Option<&str>, changes: &[Value]) -> Option<String> {
    let mut text = base.map(str::to_owned);
    for change in changes {
        let replacement = change["text"].as_str()?;
        if change["range"].is_null() {
            text = Some(replacement.to_owned());
            continue;
        }
        let current = text?;
        let start = change_offset(&current, &change["range"]["start"])?;
        let end = change_offset(&current, &change["range"]["end"])?;
        let prefix = current.get(..start)?;
        if start > end {
            return None;
        }
        text = Some(format!("{prefix}{replacement}{}", &current[end..]));
    }
    text
}

fn text_edits(host: &Snapshot, edits: &[Edit]) -> Result<Vec<Value>, &'static str> {
    edits
        .iter()
        .map(|edit| Ok(json!({"range":range(host, edit.span)?,"newText":edit.replacement})))
        .collect()
}
fn usable(result: &QueryResult) -> bool {
    matches!(result.state, State::Complete | State::Partial)
}

impl<B: Backend> Server<B> {
    fn workspace_edit(&self, host: &Snapshot, edits: Vec<Value>) -> Value {
        if self.versioned_workspace_edits {
            json!({"documentChanges":[{"textDocument":{"uri":host.uri,"version":host.version},"edits":edits}]})
        } else {
            let mut changes = serde_json::Map::new();
            changes.insert(host.uri.clone(), json!(edits));
            json!({"changes":changes})
        }
    }
    /// The provider's single checked plan, or null when nothing can be renamed.
    pub(crate) fn rename(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let new_name = string(params, "newName")?.to_owned();
        let uri = string(&params["textDocument"], "uri")?;
        let Some(host) = self.documents.get(uri).cloned() else {
            return Ok(Value::Null);
        };
        let Some(cursor) = lsp_point(&host, &params["position"]) else {
            return Ok(Value::Null);
        };
        let parameters = BTreeMap::from([("newName".to_owned(), new_name)]);
        let Some(view) = self.edit_query(&host, cursor, Operation::Rename, parameters) else {
            return Ok(Value::Null);
        };
        let [item] = view.result.items.as_slice() else {
            return Ok(Value::Null);
        };
        match text_edits(&host, &item.edits) {
            Ok(edits) if !edits.is_empty() => Ok(self.workspace_edit(&host, edits)),
            _ => Ok(Value::Null),
        }
    }
    /// Every formatting region contributes one plan; any invalid or conflicting plan
    /// abandons the whole edit.
    pub(crate) fn formatting(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let uri = string(&params["textDocument"], "uri")?;
        let Some(host) = self.documents.get(uri).cloned() else {
            return Ok(json!([]));
        };
        if !self.allows("FORMAT") {
            return Ok(json!([]));
        }
        let mut parameters = self.backend.query_parameters(&host, 0, Operation::Format);
        let options = &params["options"];
        if let Some(size) = options["tabSize"].as_u64() {
            parameters.insert("tabSize".into(), size.to_string());
        }
        if let Some(spaces) = options["insertSpaces"].as_bool() {
            parameters.insert("insertSpaces".into(), spaces.to_string());
        }
        let Some(queries) = self.backend.language_queries(&host) else {
            return Ok(json!([]));
        };
        let edits = || -> Result<Vec<Value>, &'static str> {
            let mut edits = vec![];
            for result in
                queries.query_all(&host, queries.project(), Operation::Format, &parameters)?
            {
                if !usable(&result) {
                    continue;
                }
                if result.items.len() > 1 {
                    return Err("ambiguous formatting plans");
                }
                for item in result.items {
                    edits.extend(item.edits);
                }
            }
            validate_edits(&edits)?;
            text_edits(&host, &edits)
        };
        Ok(json!(edits().unwrap_or_default()))
    }
    pub(crate) fn code_actions(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let empty = json!([]);
        if params["context"]["only"].as_array().is_some_and(|only| {
            !only
                .iter()
                .any(|kind| matches!(kind.as_str(), Some("" | "quickfix")))
        }) {
            return Ok(empty);
        }
        let uri = string(&params["textDocument"], "uri")?;
        let Some(host) = self.documents.get(uri).cloned() else {
            return Ok(empty);
        };
        let (Some(start), Some(end)) = (
            lsp_point(&host, &params["range"]["start"]),
            lsp_point(&host, &params["range"]["end"]),
        ) else {
            return Ok(empty);
        };
        if start > end {
            return Ok(empty);
        }
        let parameters = BTreeMap::from([
            ("rangeStart".to_owned(), start.to_string()),
            ("rangeEnd".to_owned(), end.to_string()),
        ]);
        let Some(view) = self.edit_query(&host, start, Operation::CodeAction, parameters) else {
            return Ok(empty);
        };
        let mut actions = vec![];
        for item in &view.result.items {
            if item.edits.is_empty() {
                continue;
            }
            let Ok(edits) = text_edits(&host, &item.edits) else {
                return Ok(empty);
            };
            actions.push(json!({"title":item.label,"kind":"quickfix","edit":self.workspace_edit(&host, edits),
                "data":{"uri":host.uri,"version":host.version.to_string(),"region":view.result.region,"state":format!("{:?}",view.result.state).to_uppercase(),"detail":item.detail}}));
        }
        Ok(json!(actions))
    }
    fn edit_query(
        &mut self,
        host: &Snapshot,
        cursor: usize,
        operation: Operation,
        transport: BTreeMap<String, String>,
    ) -> Option<QueryView> {
        if !self.allows(unlaxer_runtime::language_queries::operation_name(operation)) {
            return None;
        }
        self.query(host, cursor, operation, transport)
            .flatten()
            .filter(|view| view.host == *host && usable(&view.result))
    }
}

pub(crate) fn lsp_point(snapshot: &Snapshot, position: &Value) -> Option<usize> {
    snapshot
        .from_lsp(Position {
            line: usize::try_from(position["line"].as_u64()?).ok()?,
            character: usize::try_from(position["character"].as_u64()?).ok()?,
        })
        .ok()
}
