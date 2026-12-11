//! Classic LSP stdio transport. Parsing remains in unlaxer-runtime.
//! Backend calls execute serially on immutable snapshots; stdio receives cancellation concurrently.
mod cancellation;
mod catalog;
mod edits;
mod grammar_tokens;
mod semantic_tokens;
pub use catalog::{CatalogEntry, CatalogParser, CatalogResolver, CatalogTarget};
pub use grammar_tokens::grammar_semantic_tokens;
pub use semantic_tokens::SemanticTokensLegend;

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, BufRead, Write};
use unlaxer_runtime::incremental::{Revisions, SnapshotParseCache, Stats};
pub use unlaxer_runtime::language_profile::{LanguageProfile, Selection};
use unlaxer_runtime::language_queries::{LanguageQueries, QueryResult, QueryView};
use unlaxer_runtime::source::{validate_edits, Edit, Operation, Position, Snapshot, State};
use unlaxer_runtime::{scope_tree::ScopeTree, SharedGrammar, Span};

/// Snapshot-bound application hooks. Spans use Unicode code points unless explicitly LSP encoded.
pub trait Backend {
    fn grammar(&self) -> &str;
    fn entry(&self) -> &str;
    fn keywords(&self) -> &[String];
    fn validate(&mut self, snapshot: &Snapshot) -> Vec<Diagnostic>;
    /// Opt in only when validation is pure for the complete key and snapshot. Custom
    /// backends default to uncached; external state must be represented by revisions.
    fn validation_cache_key(&self) -> Option<ValidationCacheKey> {
        None
    }

    /// Return typed/provider items for this exact immutable source and version.
    fn complete(&mut self, _snapshot: &Snapshot, _cursor: usize) -> Vec<Completion> {
        vec![]
    }
    /// LSP legend advertised at initialize; defaults to the Java generated server legend.
    fn semantic_tokens_legend(&self) -> SemanticTokensLegend {
        SemanticTokensLegend::default()
    }
    /// Full LSP-encoded data: deltaLine, deltaStart, UTF-16 length, type, modifier bitset.
    /// Called only for the current open immutable snapshot. Invalid data fails the request.
    fn semantic_tokens(&mut self, _snapshot: &Snapshot) -> Result<Vec<u32>, String> {
        Ok(vec![])
    }
    /// Whether the grammar itself declares symbols. Their bindings then complete and resolve
    /// without a registered provider.
    fn declares_symbols(&self) -> bool {
        false
    }
    /// Scope snapshot of this exact document; `None` when it does not parse completely.
    fn scopes(&mut self, _snapshot: &Snapshot) -> Option<ScopeTree> {
        None
    }
    /// Explicitly registered providers. Metadata cannot install one.
    fn query_capabilities(&self) -> HashSet<Operation> {
        HashSet::new()
    }
    /// Fresh immutable binding for the exact source. None with registration means unavailable.
    fn language_queries(&mut self, _snapshot: &Snapshot) -> Option<LanguageQueries> {
        None
    }
    /// Language-specific identifier extraction; no Rust approximation of Java Unicode categories.
    fn query_parameters(
        &self,
        _snapshot: &Snapshot,
        _cursor: usize,
        _operation: Operation,
    ) -> BTreeMap<String, String> {
        BTreeMap::new()
    }
}
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub span: Span,
    pub message: String,
    pub data: Value,
}
#[derive(Clone, Debug)]
pub struct Completion {
    pub snapshot: Snapshot,
    pub label: String,
    pub replacement: Option<(Span, String)>,
    pub detail: Option<String>,
    pub data: Value,
}
/// Retains the actual immutable grammar allocation, preventing in-place mutation or
/// allocator address reuse from making a stale grammar look current.
#[derive(Clone)]
pub struct ValidationCacheKey {
    pub grammar: SharedGrammar,
    pub root: usize,
    pub whitespace: bool,
    pub revisions: Revisions,
}
impl PartialEq for ValidationCacheKey {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.grammar, &other.grammar)
            && self.root == other.root
            && self.whitespace == other.whitespace
            && self.revisions == other.revisions
    }
}
impl Eq for ValidationCacheKey {}
/// Generated grammar adapter. Extra semantic completion is supplied by implementing Backend.
pub struct GrammarBackend {
    pub name: String,
    pub entry: String,
    pub grammar: SharedGrammar,
    pub root: usize,
    pub whitespace: bool,
    pub keywords: Vec<String>,
}
impl Backend for GrammarBackend {
    fn grammar(&self) -> &str {
        &self.name
    }
    fn entry(&self) -> &str {
        &self.entry
    }
    fn keywords(&self) -> &[String] {
        &self.keywords
    }
    fn declares_symbols(&self) -> bool {
        unlaxer_runtime::scope_tree::declares_symbols(&self.grammar)
    }
    fn scopes(&mut self, snapshot: &Snapshot) -> Option<ScopeTree> {
        let tree = unlaxer_runtime::parse_detailed_shared_with_options(
            &self.grammar,
            self.root,
            self.whitespace,
            &snapshot.text,
            unlaxer_runtime::ParseOptions::default(),
        )
        .ok()?;
        ScopeTree::of(&self.grammar, &tree).ok()
    }
    fn validation_cache_key(&self) -> Option<ValidationCacheKey> {
        if !unlaxer_runtime::incremental::grammar_is_snapshot_cacheable(&self.grammar) {
            return None;
        }
        Some(ValidationCacheKey {
            grammar: self.grammar.clone(),
            root: self.root,
            whitespace: self.whitespace,
            revisions: Revisions {
                grammar: "generated".into(),
                profile: String::new(),
                state: String::new(),
            },
        })
    }
    fn validate(&mut self, snapshot: &Snapshot) -> Vec<Diagnostic> {
        match unlaxer_runtime::parse_detailed_shared_with_rule_stack(
            &self.grammar,
            self.root,
            self.whitespace,
            &snapshot.text,
            unlaxer_runtime::ParseOptions::default(),
        ) {
            Ok(_) => vec![],
            Err(failure) => {
                let error = failure.diagnostic;
                // Editor diagnostics follow Java's farthest syntax failure, while the
                // public parse_detailed primary still identifies unconsumed input.
                // Keep non-syntax failures (in particular resource limits) primary.
                let (offset, expected) =
                    if error.kind == "trailing_input" && error.farthest.offset >= error.offset {
                        (error.farthest.offset, &error.farthest.expected)
                    } else {
                        (error.offset, &error.expected)
                    };
                let mut start = offset.min(snapshot.len());
                if snapshot.lsp(start).is_err() {
                    start = start.saturating_sub(1);
                }
                let mut end = (start + 1).min(snapshot.len());
                // A CRLF is one line terminator; diagnostics cannot bisect it.
                if snapshot.lsp(end).is_err() {
                    end = (end + 1).min(snapshot.len());
                }
                // A committed or labeled failure (#700) reports its declared message as is.
                let raised = matches!(error.kind, "commit" | "label");
                vec![Diagnostic {
                    span: Span { start, end },
                    message: if raised {
                        expected.join(" or ")
                    } else if expected.is_empty() {
                        format!(
                            "Parse error at offset {}",
                            snapshot.utf16(start).unwrap_or(0)
                        )
                    } else {
                        format!(
                            "Expected {}",
                            unlaxer_runtime::display_expected(expected, " or ")
                        )
                    },
                    data: rule_stack_data(
                        json!({"schemaVersion":1,"code":"ULX-PARSE-001","kind":if raised { error.kind } else { "syntax" },"offset":snapshot.utf16(start).unwrap_or(0),"totalLength":snapshot.utf16(snapshot.len()).unwrap_or(0),"expectedTokens":expected}),
                        snapshot,
                        failure.rule_stack.filter(|stack| stack.offset == offset),
                        start,
                    ),
                }]
            }
        }
    }
    fn semantic_tokens_legend(&self) -> SemanticTokensLegend {
        SemanticTokensLegend {
            token_types: grammar_tokens::TYPES.map(str::to_owned).to_vec(),
            token_modifiers: vec![],
        }
    }
    fn semantic_tokens(&mut self, snapshot: &Snapshot) -> Result<Vec<u32>, String> {
        Ok(grammar_semantic_tokens(
            &self.grammar,
            self.root,
            self.whitespace,
            snapshot,
            &self.semantic_tokens_legend(),
        ))
    }
}

struct StagedLanguageDiagnostics {
    values: Vec<(Snapshot, Value)>,
    warnings: Vec<Value>,
}
struct DiagnosticDocument {
    snapshot: Snapshot,
    diagnostics: Vec<Value>,
}

pub struct Server<B> {
    backend: B,
    catalog: Option<catalog::Catalog>,
    validation_cache: SnapshotParseCache<Vec<Diagnostic>>,
    validation_identity: Option<ValidationCacheKey>,
    documents: HashMap<String, Snapshot>,
    /// Documents whose rejected change left later ranged edits without a known base.
    unsynchronized: HashSet<String>,
    diagnostic_contributions: BTreeMap<String, BTreeMap<String, DiagnosticDocument>>,
    profile: Option<Selection>,
    initialized: bool,
    semantic_tokens_legend: SemanticTokensLegend,
    semantic_token_results: semantic_tokens::Results,
    semantic_multiline: bool,
    semantic_overlapping: bool,
    versioned_workspace_edits: bool,
    shutdown: bool,
    exited: bool,
}
impl<B: Backend> Server<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            catalog: None,
            validation_cache: SnapshotParseCache::new(128, 1_048_576),
            validation_identity: None,
            documents: HashMap::new(),
            unsynchronized: HashSet::new(),
            diagnostic_contributions: BTreeMap::new(),
            profile: None,
            initialized: false,
            semantic_tokens_legend: SemanticTokensLegend::default(),
            semantic_token_results: semantic_tokens::Results::default(),
            semantic_multiline: false,
            semantic_overlapping: false,
            versioned_workspace_edits: false,
            shutdown: false,
            exited: false,
        }
    }
    /// Enable grammar-directed catalog fallback behind explicit language query providers.
    pub fn with_catalog(mut self, targets: &'static [CatalogTarget], parse: CatalogParser) -> Self {
        self.catalog = Some(catalog::Catalog {
            targets,
            parse,
            resolver: None,
            files: None,
        });
        self
    }

    pub fn set_catalog_resolver(&mut self, resolver: CatalogResolver) {
        if let Some(catalog) = &mut self.catalog {
            catalog.resolver = Some(resolver);
        }
    }
    pub fn validation_cache_stats(&self) -> Stats {
        self.validation_cache.stats()
    }
    pub fn invalidate_parse_cache(&mut self) {
        self.validation_cache.invalidate_all();
        self.validation_identity = None;
    }
    /// Explicit mutation invalidates any prior pure-validation results.
    pub fn backend_mut(&mut self) -> &mut B {
        self.invalidate_parse_cache();
        &mut self.backend
    }
    fn validate(&mut self, snapshot: &Snapshot) -> Vec<Diagnostic> {
        let Some(key) = self.backend.validation_cache_key() else {
            self.invalidate_parse_cache();
            return self.backend.validate(snapshot);
        };
        if self.validation_identity.as_ref() != Some(&key) {
            self.validation_cache.invalidate_all();
            self.validation_identity = Some(key.clone());
        }
        if let Some(result) = self.validation_cache.get(snapshot, &key.revisions) {
            return result;
        }
        let result = self.backend.validate(snapshot);
        self.validation_cache.put(snapshot, &key.revisions, &result);
        result
    }
    pub fn snapshot(&self, uri: &str) -> Option<&Snapshot> {
        self.documents.get(uri)
    }
    /// Exit status for a stdio main; library serving never exits the hosting process.
    pub fn exit_code(&self) -> i32 {
        if self.exited && self.shutdown {
            0
        } else {
            1
        }
    }
    fn allows(&self, capability: &str) -> bool {
        self.profile.as_ref().is_none_or(|p| {
            p.allows(
                capability,
                operation(capability)
                    .is_some_and(|op| self.backend.query_capabilities().contains(&op)),
            )
        })
    }
    /// Process one message; emitted notifications precede a request response.
    pub fn handle(&mut self, message: Value) -> Vec<Value> {
        let id = message.get("id").cloned();
        let request = id.is_some();
        if !message.is_object()
            || message.get("jsonrpc") != Some(&json!("2.0"))
            || !message.get("method").is_some_and(Value::is_string)
            || id
                .as_ref()
                .is_some_and(|v| !(v.is_string() || v.is_i64() || v.is_u64()))
        {
            return vec![failure(Value::Null, -32600, "Invalid Request")];
        }
        let method = message["method"].as_str().unwrap();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let mut notifications = vec![];
        let result: Result<Value, (i64, String)> = (|| {
            if method == "exit" && !request {
                self.exited = true;
                return Ok(Value::Null);
            }
            if self.exited || self.shutdown {
                return Err((-32600, "Server has shut down".into()));
            }
            if !request
                && matches!(
                    method,
                    "initialize"
                        | "shutdown"
                        | "unlaxer/configure"
                        | "textDocument/semanticTokens/full"
                        | "textDocument/semanticTokens/full/delta"
                        | "textDocument/semanticTokens/range"
                        | "textDocument/completion"
                        | "textDocument/hover"
                        | "textDocument/definition"
                        | "textDocument/rename"
                        | "textDocument/formatting"
                        | "textDocument/codeAction"
                )
            {
                return Ok(Value::Null);
            }
            if method == "initialize" {
                if self.initialized {
                    return Err((-32600, "Server already initialized".into()));
                }
                let result = self.configure(&params)?;
                self.initialized = true;
                return Ok(result);
            }
            if !self.initialized {
                return if request {
                    Err((-32002, "Server not initialized".into()))
                } else {
                    Ok(Value::Null)
                };
            }
            if request
                && matches!(
                    method,
                    "exit"
                        | "initialized"
                        | "$/setTrace"
                        | "textDocument/didOpen"
                        | "textDocument/didChange"
                        | "textDocument/didClose"
                        | "textDocument/didSave"
                        | "workspace/didChangeConfiguration"
                        | "workspace/didChangeWatchedFiles"
                        | "textDocument/willSave"
                        | "window/workDoneProgress/cancel"
                        | "notebookDocument/didOpen"
                        | "notebookDocument/didChange"
                        | "notebookDocument/didSave"
                        | "notebookDocument/didClose"
                        | "workspace/didCreateFiles"
                        | "workspace/didDeleteFiles"
                        | "workspace/didRenameFiles"
                        | "workspace/didChangeWorkspaceFolders"
                )
            {
                return Err((-32600, "Notification method requires a notification".into()));
            }
            match method {
                "unlaxer/configure" => self.configure(&params),
                "initialized" => Ok(Value::Null),
                "$/cancelRequest" if !request => Ok(Value::Null),
                "shutdown" if request => {
                    self.shutdown = true;
                    Ok(Value::Null)
                }
                "textDocument/didOpen" => {
                    let doc = &params["textDocument"];
                    let uri = string(doc, "uri")?;
                    let version = version(doc)?;
                    let text = string(doc, "text")?;
                    let snapshot = Snapshot::new(uri, version, text).map_err(invalid)?;
                    if self
                        .documents
                        .get(uri)
                        .is_some_and(|old| old.version >= version)
                    {
                        return Ok(Value::Null);
                    }
                    self.validation_cache.invalidate(uri);
                    self.unsynchronized.remove(uri);
                    self.documents.insert(uri.into(), snapshot.clone());
                    self.diagnostics(&snapshot, &mut notifications);
                    Ok(Value::Null)
                }
                "textDocument/didChange" => {
                    let uri = string(&params["textDocument"], "uri")?;
                    let version = version(&params["textDocument"])?;
                    let old = self
                        .documents
                        .get(uri)
                        .ok_or_else(|| invalid("unopened document"))?;
                    if version <= old.version {
                        return Ok(Value::Null);
                    }
                    let changes = params["contentChanges"]
                        .as_array()
                        .filter(|a| !a.is_empty())
                        .ok_or_else(|| invalid("empty changes"))?;
                    // An invalid change rejects the whole notification. The client has moved
                    // on, so only a full replacement may follow the retained old text.
                    let base = (!self.unsynchronized.contains(uri)).then_some(old.text.as_str());
                    let Some(text) = edits::apply_changes(base, changes) else {
                        self.unsynchronized.insert(uri.into());
                        return Err(invalid("invalid content change"));
                    };
                    self.unsynchronized.remove(uri);
                    let snapshot = Snapshot::new(uri, version, text).map_err(invalid)?;
                    self.validation_cache.invalidate(uri);
                    self.documents.insert(uri.into(), snapshot.clone());
                    self.diagnostics(&snapshot, &mut notifications);
                    Ok(Value::Null)
                }
                "textDocument/didClose" => {
                    let uri = string(&params["textDocument"], "uri")?;
                    self.documents.remove(uri);
                    self.unsynchronized.remove(uri);
                    self.semantic_token_results.latest.remove(uri);
                    self.validation_cache.invalidate(uri);
                    let mut affected = std::collections::BTreeSet::from([uri.to_owned()]);
                    if let Some(previous) = self.diagnostic_contributions.remove(uri) {
                        affected.extend(previous.into_keys());
                    }
                    self.publish_diagnostic_contributions(affected, &mut notifications);
                    Ok(Value::Null)
                }
                "textDocument/didSave" => {
                    let uri = string(&params["textDocument"], "uri")?;
                    if let Some(snapshot) = self.documents.get(uri).cloned() {
                        self.diagnostics(&snapshot, &mut notifications);
                    }
                    Ok(Value::Null)
                }
                "textDocument/semanticTokens/full"
                | "textDocument/semanticTokens/full/delta"
                | "textDocument/semanticTokens/range" => {
                    let uri = string(&params["textDocument"], "uri")?;
                    let previous = match method {
                        "textDocument/semanticTokens/full/delta" => {
                            Some(string(&params, "previousResultId")?)
                        }
                        _ => None,
                    };
                    let range = match method {
                        "textDocument/semanticTokens/range" => {
                            let range = &params["range"];
                            Some((position(&range["start"])?, position(&range["end"])?))
                        }
                        _ => None,
                    };
                    let Some(snapshot) = self.documents.get(uri).cloned() else {
                        return Ok(json!({"data":[]}));
                    };
                    let data = self
                        .backend
                        .semantic_tokens(&snapshot)
                        .map_err(|error| (-32603, error))?;
                    semantic_tokens::validate(
                        &snapshot,
                        &self.semantic_tokens_legend,
                        &data,
                        self.semantic_multiline,
                        self.semantic_overlapping,
                    )
                    .map_err(|error| (-32603, error.into()))?;
                    if let Some((start, end)) = range {
                        let data = semantic_tokens::range(&snapshot.text, &data, start, end);
                        return Ok(json!({"data":data}));
                    }
                    let results = &mut self.semantic_token_results;
                    Ok(match previous {
                        Some(previous) => results.delta(uri, previous, data),
                        None => results.full(uri, data),
                    })
                }
                "textDocument/completion" => {
                    if !self.allows("COMPLETION") {
                        return Ok(json!([]));
                    }
                    let uri = string(&params["textDocument"], "uri")?;
                    let position = position(&params["position"])?;
                    let mut items = vec![];
                    let snapshot = self.documents.get(uri).cloned();
                    let cursor = snapshot.as_ref().map(|s| s.from_lsp(position));
                    if matches!(cursor, Some(Err(_))) {
                        return Ok(json!([]));
                    }
                    if let (Some(host), Some(Ok(point))) = (&snapshot, &cursor) {
                        if let Some(view) =
                            self.query(host, *point, Operation::Completion, BTreeMap::new())
                        {
                            return Ok(query_completions(host, view));
                        }
                    } else if !self.backend.query_capabilities().is_empty() {
                        return Ok(json!([]));
                    }
                    for keyword in self.backend.keywords() {
                        items.push(json!({"label":keyword,"kind":14}));
                    }
                    if let (Some(snapshot), Some(Ok(cursor))) = (snapshot, cursor) {
                        for item in self.backend.complete(&snapshot, cursor) {
                            if item.snapshot != snapshot {
                                continue;
                            }
                            let mut value = json!({"label":item.label,"kind":6,"data":item.data});
                            if let Some(detail) = item.detail {
                                value["detail"] = json!(detail);
                            }
                            if let Some((span, replacement)) = item.replacement {
                                let Ok(range) = range(&snapshot, span) else {
                                    continue;
                                };
                                value["textEdit"] = json!({"range":range,"newText":replacement});
                            }
                            items.push(value);
                        }
                        if let Some(catalog) = &self.catalog {
                            if let Some(hit) = catalog.hit(&snapshot.text, cursor, true) {
                                let prefix = snapshot
                                    .slice(Span {
                                        start: hit.span.start,
                                        end: cursor,
                                    })
                                    .map_err(invalid)?;
                                for entry in catalog.entries(hit.context)? {
                                    if entry.name.starts_with(prefix)
                                        && !items.iter().any(|item| item["label"] == entry.name)
                                    {
                                        let mut item = json!({"label":entry.name,"kind":6,"textEdit":{
                                            "range":range(&snapshot, hit.span).map_err(invalid)?,"newText":entry.name}});
                                        if !entry.description.is_empty() {
                                            item["detail"] = json!(entry.description);
                                        }
                                        items.push(item);
                                    }
                                }
                            }
                        }
                        if self.backend.declares_symbols() {
                            if let Some(scopes) = self.backend.scopes(&snapshot) {
                                for binding in scopes.visible_at(cursor) {
                                    if !items.iter().any(|item| item["label"] == binding.name) {
                                        items.push(json!({"label":binding.name,"kind":6}));
                                    }
                                }
                            }
                        }
                    }
                    Ok(json!(items))
                }
                "textDocument/rename" => self.rename(&params),
                "textDocument/formatting" => self.formatting(&params),
                "textDocument/codeAction" => self.code_actions(&params),
                "textDocument/hover" | "textDocument/definition" => {
                    let op = if method.ends_with("hover") {
                        Operation::Hover
                    } else {
                        Operation::Definition
                    };
                    let empty = if op == Operation::Hover {
                        Value::Null
                    } else {
                        json!([])
                    };
                    if !self.allows(unlaxer_runtime::language_queries::operation_name(op)) {
                        return Ok(empty);
                    }
                    let uri = string(&params["textDocument"], "uri")?;
                    let Some(snapshot) = self.documents.get(uri).cloned() else {
                        return Ok(empty);
                    };
                    let Ok(cursor) = snapshot.from_lsp(position(&params["position"])?) else {
                        return Ok(empty);
                    };
                    if let Some(view) = self.query(&snapshot, cursor, op, BTreeMap::new()) {
                        let Some(view) = view else {
                            return Ok(empty);
                        };
                        if !matches!(view.result.state, State::Complete | State::Partial) {
                            return Ok(empty);
                        }
                        if op == Operation::Hover {
                            let text = view
                                .result
                                .items
                                .iter()
                                .map(|item| format!("{}: {}", item.label, item.detail))
                                .collect::<Vec<_>>()
                                .join("\n");
                            return Ok(if text.is_empty() {
                                Value::Null
                            } else {
                                json!({"contents":{"kind":"plaintext","value":text}})
                            });
                        }
                        let mut locations = vec![];
                        for item in view.result.items {
                            for mapping in item.locations {
                                if let Ok(range) =
                                    range(&mapping.location.snapshot, mapping.location.span)
                                {
                                    locations.push(
                                        json!({"uri":mapping.location.snapshot.uri,"range":range}),
                                    );
                                }
                            }
                        }
                        return Ok(json!(locations));
                    }
                    if op == Operation::Definition {
                        if self.backend.declares_symbols() {
                            if let Some(scopes) = self.backend.scopes(&snapshot) {
                                if let Some(binding) = scopes.binding_at(cursor) {
                                    let range = range(&snapshot, binding.span).map_err(invalid)?;
                                    return Ok(json!([{"uri":snapshot.uri,"range":range}]));
                                }
                            }
                        }
                        return Ok(empty);
                    }
                    if let Some(catalog) = &self.catalog {
                        if let Some(hit) = catalog.hit(&snapshot.text, cursor, false) {
                            if let Some(entry) = catalog
                                .entries(hit.context)?
                                .into_iter()
                                .find(|e| e.name == hit.text)
                            {
                                let value = if entry.description.is_empty() {
                                    entry.name
                                } else {
                                    entry.description
                                };
                                return Ok(json!({"contents":{"kind":"plaintext","value":value},
                                    "range":range(&snapshot, hit.span).map_err(invalid)?}));
                            }
                        }
                    }
                    let diagnostics = self.validate(&snapshot);
                    let text = diagnostics.first().map_or_else(
                        || format!("Valid {}", self.backend.grammar()),
                        |diagnostic| diagnostic.message.clone(),
                    );
                    Ok(json!({"contents":{"kind":"plaintext","value":text}}))
                }
                _ if !request => Ok(Value::Null),
                _ => Err((-32601, "Method not found".into())),
            }
        })();
        if let Some(id) = id {
            notifications.push(match result {
                Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                Err((code, msg)) => failure(id, code, &msg),
            });
        }
        notifications
    }
    /// Explicit application extension for profile/client configuration after initialize.
    fn configure(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let selection = self.select_profile(params).map_err(invalid)?;
        if let Some(catalog) = &mut self.catalog {
            catalog.configure(&params["initializationOptions"], self.backend.grammar());
        }
        self.profile = selection;
        self.semantic_tokens_legend = self.backend.semantic_tokens_legend();
        self.semantic_token_results.latest.clear();
        let semantic = &params["capabilities"]["textDocument"]["semanticTokens"];
        self.semantic_multiline = semantic["multilineTokenSupport"] == true;
        self.semantic_overlapping = semantic["overlappingTokenSupport"] == true;
        self.versioned_workspace_edits =
            params["capabilities"]["workspace"]["workspaceEdit"]["documentChanges"] == true;
        let mut caps = json!({"positionEncoding":"utf-16","textDocumentSync":2,
        "semanticTokensProvider":{"legend":{
            "tokenTypes":self.semantic_tokens_legend.token_types,
            "tokenModifiers":self.semantic_tokens_legend.token_modifiers},"full":{"delta":true},"range":true}});
        if self.allows("COMPLETION") {
            caps["completionProvider"] = json!({"resolveProvider":false});
        }
        if self.allows("HOVER") {
            caps["hoverProvider"] = json!(true);
        }
        if self.allows("DEFINITION")
            && (self.backend.declares_symbols()
                || self
                    .backend
                    .query_capabilities()
                    .contains(&Operation::Definition))
        {
            caps["definitionProvider"] = json!(true);
        }
        for (name, operation, field) in [
            ("RENAME", Operation::Rename, "renameProvider"),
            ("FORMAT", Operation::Format, "documentFormattingProvider"),
            ("CODE_ACTION", Operation::CodeAction, "codeActionProvider"),
        ] {
            if self.allows(name) && self.backend.query_capabilities().contains(&operation) {
                caps[field] = json!(true);
            }
        }
        let mut operations = serde_json::Map::new();
        for name in [
            "VALIDATE",
            "COMPLETION",
            "HOVER",
            "DEFINITION",
            "RENAME",
            "FORMAT",
            "CODE_ACTION",
        ] {
            let registered =
                operation(name).is_some_and(|op| self.backend.query_capabilities().contains(&op));
            let allowed = self.allows(name);
            operations.insert(name.into(), json!({"transport":true,"providerRegistered":registered,"profileAllowed":allowed,"available":registered && allowed}));
        }
        caps["experimental"] =
            json!({"languageQueryConsumer":{"schemaVersion":1,"operations":operations}});
        if let Some(p) = &self.profile {
            let l = &p.language;
            caps["experimental"]["languageProfile"] = json!({"schemaVersion":1,"tsv":p.profile.canonical_tsv(),"entry":l.entry,"grammar":l.grammar,"language":l.id,"package":l.package_id,"version":l.version});
        }
        self.invalidate_parse_cache();
        Ok(json!({"capabilities":caps,"serverInfo":{"name":"unlaxer-classic-rust"}}))
    }

    fn query(
        &mut self,
        snapshot: &Snapshot,
        cursor: usize,
        operation: Operation,
        transport: BTreeMap<String, String>,
    ) -> Option<Option<QueryView>> {
        let queries = self.backend.language_queries(snapshot);
        let Some(queries) = queries else {
            return if self.backend.query_capabilities().is_empty() {
                None
            } else {
                Some(None)
            };
        };
        let mut parameters = self.backend.query_parameters(snapshot, cursor, operation);
        parameters.extend(transport);
        Some(
            queries
                .view(snapshot, queries.project(), cursor, operation, &parameters)
                .ok(),
        )
    }
    fn select_profile(&self, params: &Value) -> Result<Option<Selection>, String> {
        let value = &params["initializationOptions"]["languageProfile"];
        if params["initializationOptions"]
            .as_object()
            .is_none_or(|o| !o.contains_key("languageProfile"))
        {
            return Ok(None);
        }
        let object = value
            .as_object()
            .ok_or("invalid language profile options")?;
        if object.len() != 2 || !object.contains_key("tsv") || !object.contains_key("entry") {
            return Err("invalid language profile options".into());
        }
        let tsv = value["tsv"]
            .as_str()
            .ok_or("invalid language profile TSV")?;
        let entry = value["entry"]
            .as_str()
            .ok_or("invalid language profile entry")?;
        if entry != self.backend.entry() {
            return Err("profile entry differs from generated root".into());
        }
        Ok(Some(
            LanguageProfile::parse(tsv)?.select(self.backend.grammar(), entry)?,
        ))
    }
    fn diagnostics(&mut self, snapshot: &Snapshot, output: &mut Vec<Value>) {
        let mut diagnostics = vec![];
        if self.allows("VALIDATE") {
            for diagnostic in self.validate(snapshot) {
                let Ok(range) = range(snapshot, diagnostic.span) else {
                    continue;
                };
                let mut item = json!({"range":range,"severity":1,"code":"ULX-PARSE-001","source":"unlaxer","message":diagnostic.message,"data":diagnostic.data});
                if let Some(related) = rule_stack_related(snapshot, &diagnostic) {
                    item["relatedInformation"] = related;
                }
                diagnostics.push(item);
            }
        }
        let mut staged = BTreeMap::from([(
            snapshot.uri.clone(),
            DiagnosticDocument {
                snapshot: snapshot.clone(),
                diagnostics: diagnostics.clone(),
            },
        )]);
        if self.allows("VALIDATE") {
            if let Some(queries) = self.backend.language_queries(snapshot) {
                let collect = || -> Result<StagedLanguageDiagnostics, &'static str> {
                    for source in queries.project().documents.values() {
                        if self
                            .documents
                            .get(&source.uri)
                            .is_some_and(|opened| opened != source)
                        {
                            return Err("stale project document");
                        }
                    }
                    let mut values = vec![];
                    let mut warnings = vec![];
                    for result in
                        queries.diagnostics_all(snapshot, queries.project(), &BTreeMap::new())?
                    {
                        if matches!(result.state, State::Timeout | State::Failed) {
                            warnings.push(notification("window/logMessage",json!({"type":2,"message":format!("Language diagnostics {} for {}",format!("{:?}",result.state).to_uppercase(),result.region)})));
                        }
                        for diagnostic in result.diagnostics {
                            let mut related = vec![];
                            for mapping in &diagnostic.locations {
                                let location = &mapping.location;
                                related.push(json!({"location":{"uri":location.snapshot.uri,"range":range(&location.snapshot,location.span)?},"message":diagnostic.message}));
                            }
                            for mapping in &diagnostic.locations {
                                let location = &mapping.location;
                                let severity = match diagnostic.severity.as_str() {
                                    "ERROR" => 1,
                                    "WARNING" | "MANDATORY_WARNING" => 2,
                                    "HINT" | "HELP" | "SUGGESTION" => 4,
                                    _ => 3,
                                };
                                let mut item = json!({"range":range(&location.snapshot,location.span)?,"severity":severity,"code":diagnostic.code,"source":"unlaxer-language","message":diagnostic.message,
                                    "data":{"region":result.region,"state":format!("{:?}",result.state).to_uppercase(),"exact":mapping.exact,"uri":location.snapshot.uri,"version":location.snapshot.version.to_string(),"severity":diagnostic.severity}});
                                if related.len() > 1 {
                                    item["relatedInformation"] = json!(related);
                                }
                                values.push((location.snapshot.clone(), item));
                            }
                        }
                    }
                    Ok(StagedLanguageDiagnostics { values, warnings })
                };
                match collect() {
                    Ok(StagedLanguageDiagnostics { values, warnings }) => {
                        output.extend(warnings);
                        for (source, item) in values {
                            let document = staged.entry(source.uri.clone()).or_insert_with(|| {
                                DiagnosticDocument {
                                    snapshot: source.clone(),
                                    diagnostics: vec![],
                                }
                            });
                            document.diagnostics.push(item);
                        }
                    }
                    Err(error) => {
                        staged = BTreeMap::from([(
                            snapshot.uri.clone(),
                            DiagnosticDocument {
                                snapshot: snapshot.clone(),
                                diagnostics,
                            },
                        )]);
                        output.push(notification("window/logMessage",json!({"type":2,"message":format!("Language diagnostics unavailable: {error}")})));
                    }
                }
            }
        }
        if self.documents.get(&snapshot.uri) != Some(snapshot) {
            return;
        }
        let mut affected: std::collections::BTreeSet<String> = staged.keys().cloned().collect();
        if let Some(previous) = self
            .diagnostic_contributions
            .insert(snapshot.uri.clone(), staged)
        {
            affected.extend(previous.into_keys());
        }
        self.publish_diagnostic_contributions(affected, output);
    }
    fn publish_diagnostic_contributions(
        &self,
        uris: std::collections::BTreeSet<String>,
        output: &mut Vec<Value>,
    ) {
        for uri in uris {
            let opened = self.documents.get(&uri);
            let mut expected = opened;
            let mut ambiguous = false;
            let mut diagnostics = vec![];
            for contributions in self.diagnostic_contributions.values() {
                let Some(contribution) = contributions.get(&uri) else {
                    continue;
                };
                if expected.is_none() {
                    expected = Some(&contribution.snapshot);
                }
                if expected != Some(&contribution.snapshot) {
                    if opened.is_none() {
                        ambiguous = true;
                    }
                    continue;
                }
                diagnostics.extend(contribution.diagnostics.iter().cloned());
            }
            if ambiguous {
                diagnostics.clear();
            }
            let mut params = json!({"uri":uri,"diagnostics":diagnostics});
            if !ambiguous {
                if let Some(snapshot) = expected {
                    if snapshot.version <= i32::MAX as u64 {
                        params["version"] = json!(snapshot.version);
                    }
                }
            }
            output.push(notification("textDocument/publishDiagnostics", params));
        }
    }
    /// Serve Content-Length frames until exit/EOF. Framing failures are I/O errors.
    pub fn serve<R: BufRead, W: Write>(&mut self, input: &mut R, output: &mut W) -> io::Result<()> {
        while !self.exited {
            let Some(bytes) = read_frame(input)? else {
                break;
            };
            let messages = match serde_json::from_slice(&bytes) {
                Ok(message) => self.handle(message),
                Err(_) => vec![failure(Value::Null, -32700, "Parse error")],
            };
            for message in messages {
                write_frame(output, &message)?;
            }
        }
        output.flush()
    }
    pub fn serve_stdio(&mut self) -> io::Result<()> {
        self.serve_cancellable(io::BufReader::new(io::stdin()), &mut io::stdout().lock())
    }
}
fn invalid(message: impl ToString) -> (i64, String) {
    (-32602, message.to_string())
}
fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, (i64, String)> {
    value[key]
        .as_str()
        .ok_or_else(|| invalid(format!("invalid {key}")))
}
fn number(value: &Value, key: &str) -> Result<u64, (i64, String)> {
    value[key]
        .as_u64()
        .ok_or_else(|| invalid(format!("invalid {key}")))
}
fn position(value: &Value) -> Result<Position, (i64, String)> {
    Ok(Position {
        line: usize::try_from(number(value, "line")?).unwrap_or(usize::MAX),
        character: usize::try_from(number(value, "character")?).unwrap_or(usize::MAX),
    })
}
fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","method":method,"params":params})
}
fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
/// Adds the rule stack of a syntax failure (#703) to its diagnostic data, outermost
/// first, with UTF-16 offsets as Java's generated server reports them.
fn rule_stack_data(
    mut data: Value,
    snapshot: &Snapshot,
    stack: Option<unlaxer_runtime::RuleStack>,
    error_start: usize,
) -> Value {
    if let Some(stack) = stack {
        data["ruleStack"] = stack
            .frames
            .iter()
            .map(|frame| {
                let mut start = frame.start.min(error_start);
                // A CRLF is one line terminator: a frame starting at its LF starts at its CR,
                // as the diagnostic itself does.
                if snapshot.lsp(start).is_err() {
                    start = start.saturating_sub(1);
                }
                json!({"rule":frame.rule,"offset":snapshot.utf16(start).unwrap_or(0)})
            })
            .collect();
        data["ruleStackOmitted"] = json!(stack.omitted);
    }
    data
}

/// relatedInformation for `data.ruleStack`: one location per rule, from where the rule
/// started to the diagnostic, outermost first. The first notes any omitted outer rules. A
/// frame that cannot be located is skipped; it never costs the other frames.
fn rule_stack_related(snapshot: &Snapshot, diagnostic: &Diagnostic) -> Option<Value> {
    let frames = diagnostic.data.get("ruleStack")?.as_array()?;
    let omitted = diagnostic
        .data
        .get("ruleStackOmitted")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut related = vec![];
    for frame in frames {
        let located = || -> Option<(&str, Value)> {
            let rule = frame.get("rule")?.as_str()?;
            let start = snapshot
                .from_utf16(usize::try_from(frame.get("offset")?.as_u64()?).ok()?)
                .ok()?;
            let span = Span {
                start: start.min(diagnostic.span.start),
                end: diagnostic.span.start,
            };
            Some((rule, range(snapshot, span).ok()?))
        };
        let Some((rule, location)) = located() else {
            continue;
        };
        let note = if related.is_empty() && omitted > 0 {
            format!(" ({omitted} outer rules omitted)")
        } else {
            String::new()
        };
        related.push(json!({"location":{"uri":snapshot.uri,"range":location},"message":format!("in rule {rule}{note}")}));
    }
    (!related.is_empty()).then(|| json!(related))
}

fn range(snapshot: &Snapshot, span: Span) -> Result<Value, &'static str> {
    snapshot.check(span)?;
    let start = snapshot.lsp(span.start)?;
    let end = snapshot.lsp(span.end)?;
    Ok(
        json!({"start":{"line":start.line,"character":start.character},"end":{"line":end.line,"character":end.character}}),
    )
}
pub use unlaxer_protocol::read_frame;
pub fn write_frame<W: Write>(output: &mut W, value: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    unlaxer_protocol::write_frame(output, &bytes)
}

fn operation(capability: &str) -> Option<Operation> {
    match capability {
        "COMPLETION" => Some(Operation::Completion),
        "HOVER" => Some(Operation::Hover),
        "DEFINITION" => Some(Operation::Definition),
        "VALIDATE" => Some(Operation::Validate),
        "RENAME" => Some(Operation::Rename),
        "FORMAT" => Some(Operation::Format),
        "CODE_ACTION" => Some(Operation::CodeAction),
        _ => None,
    }
}
fn query_completions(snapshot: &Snapshot, view: Option<QueryView>) -> Value {
    let Some(view) = view else {
        return json!([]);
    };
    if view.host != *snapshot || !matches!(view.result.state, State::Complete | State::Partial) {
        return json!([]);
    }
    let mut items = vec![];
    for item in view.result.items {
        let mut value = json!({"label":item.label,"kind":6,"detail":item.detail,"data":{"uri":snapshot.uri,"version":snapshot.version.to_string(),"region":view.result.region,"state":format!("{:?}",view.result.state).to_uppercase()}});
        let mut edits = vec![];
        let mut invalid = false;
        for edit in item.edits {
            match range(snapshot, edit.span) {
                Ok(range) => edits.push(json!({"range":range,"newText":edit.replacement})),
                Err(_) => {
                    invalid = true;
                    break;
                }
            }
        }
        if invalid {
            continue;
        }
        if edits.is_empty() {
            value["insertText"] = json!("");
        } else {
            value["textEdit"] = edits.remove(0);
            if !edits.is_empty() {
                value["additionalTextEdits"] = json!(edits);
            }
        }
        items.push(value);
    }
    json!(items)
}
/// Adapt a checked partial/complete typed editor result. The caller supplies the language's prefix span.
pub fn editor_completions<T>(
    snapshot: &Snapshot,
    cursor: usize,
    prefix: Span,
    result: &unlaxer_runtime::editor::EditorParseResult<T>,
) -> Vec<Completion> {
    if result.uri() != snapshot.uri
        || result.source() != snapshot.text
        || u64::try_from(result.version()).ok() != Some(snapshot.version)
        || prefix.end != cursor
    {
        return vec![];
    }
    let Ok(text) = snapshot.slice(prefix) else {
        return vec![];
    };
    let Ok(candidates) = result.complete_at(cursor, None, result.version(), text) else {
        return vec![];
    };
    candidates.into_iter().map(|candidate| Completion {
        snapshot:snapshot.clone(),label:candidate.symbol.name.clone(),replacement:Some((prefix,candidate.symbol.name)),
        detail:Some(format!("{} · {}",candidate.symbol.type_id,candidate.expected_types.join(", "))),
        data:json!({"status":result.status().name(),"version":snapshot.version,"expectedTypes":candidate.expected_types})
    }).collect()
}

fn version(document: &Value) -> Result<u64, (i64, String)> {
    number(document, "version").and_then(|value| {
        if value <= i32::MAX as u64 {
            Ok(value)
        } else {
            Err(invalid("invalid version"))
        }
    })
}
