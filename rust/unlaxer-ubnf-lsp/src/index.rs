use crate::failure;
use crate::text::{self, Lexeme};
use crate::uri;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use unlaxer_generator::{modules, packages::Resolver};
use unlaxer_ubnf::*;

#[derive(Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: &'static str,
    pub detail: SourceText,
    pub origin: String,
    pub uri: String,
    pub range: text::Range,
    pub start: usize,
    pub end: usize,
    pub exported: bool,
}
pub struct Scope {
    pub start: usize,
    pub end: usize,
    pub symbols: Vec<(String, Symbol)>,
    pub uses: Vec<(String, usize, usize)>,
}
pub struct Index {
    pub scopes: Vec<Scope>,
    pub diagnostics: Vec<Value>,
    pub valid: bool,
    pub consumed_length: usize,
    pub declarations: Vec<Symbol>,
    pub safe: bool,
    pub virtual_sources: BTreeMap<String, SourceText>,
}
impl Scope {
    pub fn unique(&self, name: &str) -> Option<&Symbol> {
        let mut found = self.symbols.iter().filter(|(key, _)| key == name);
        let first = &found.next()?.1;
        if found.next().is_some() {
            None
        } else {
            Some(first)
        }
    }
}
impl Index {
    pub fn new(uri: &str, source: &str, sources: BTreeMap<PathBuf, String>) -> Self {
        let lex = text::scan(source);
        let code = text::mask(source);
        // Every binding owns its source lifetime, but shares the immutable text.
        let shared_source: Arc<str> = source.into();
        let failure::Document { base, parsed } = failure::document(source, &lex);
        let mut result = Self {
            scopes: Vec::new(),
            diagnostics: Vec::new(),
            valid: base.as_ref().is_none_or(|base| base.complete),
            consumed_length: base.as_ref().map_or(0, |base| base.consumed),
            declarations: Vec::new(),
            safe: parsed.is_ok(),
            virtual_sources: BTreeMap::new(),
        };
        // The base parse and the editor AST are independent: a parameterized call may
        // fail only here, and a mapper value failure only there.
        let syntax = base.and_then(|base| base.root_diagnostic);
        let syntax_failed = syntax.is_some();
        result.diagnostics.extend(syntax);
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(error) => {
                // Java has no such limit; keep telling why the AST is unavailable.
                if error.kind == DiagnosticKind::NestingLimit && !syntax_failed {
                    result.diagnostics.push(json!({"range":text::range(source,error.span.byte_start,error.span.byte_end),"severity":1,"code":"ULX-PARSE-001","source":"unlaxer","message":error.message}));
                }
                let mut scope = Scope {
                    start: 0,
                    end: source.len(),
                    symbols: Vec::new(),
                    uses: Vec::new(),
                };
                // Java's recovery regex consumes a declaration before searching
                // again; keywords used as names cannot start overlapping matches.
                let mut cursor = 0;
                while cursor + 1 < lex.len() {
                    let first = &lex[cursor];
                    let next = &lex[cursor + 1];
                    let gap = &code[first.end..next.start];
                    let (t, kind) = if !gap.chars().all(text::regex_space)
                        || !text::java_boundary(&code, first.start)
                    {
                        cursor += 1;
                        continue;
                    } else if matches!(first.text, "grammar" | "token")
                        && text::identifier(next.text)
                        && !gap.is_empty()
                    {
                        (
                            next,
                            if first.text == "grammar" {
                                "grammar"
                            } else {
                                "token"
                            },
                        )
                    } else if text::identifier(first.text) && next.text == "::=" {
                        (first, "rule")
                    } else {
                        cursor += 1;
                        continue;
                    };
                    cursor += 2;
                    let symbol = Symbol {
                        name: t.text.into(),
                        kind,
                        detail: "".into(),
                        origin: uri.into(),
                        uri: uri.into(),
                        range: text::Range::new(source, t.start, t.end),
                        start: t.start,
                        end: t.end,
                        exported: false,
                    };
                    scope.symbols.push((t.text.into(), symbol.clone()));
                    result.declarations.push(symbol);
                }
                result.scopes.push(scope);
                // Recover complete import declarations only; the real frontend validates each.
                let imports = recovered_imports(source, &code);
                if let Some(error) = uri::file_path(uri)
                    .err()
                    .filter(|_| code.contains("@import"))
                {
                    result.module_failure(source, error);
                    return result;
                }
                let mut resolver = uri::file_path(uri)
                    .ok()
                    .map(|p| Resolver::with_sources(&p, sources.clone()));
                for import in imports {
                    result.import(0, uri, source, &import, resolver.as_mut(), true);
                }
                return result;
            }
        };
        let AuthoringParse { written, mut file } = parsed;
        // Before linking replaces the file: Java ranges use this document's declarations.
        let declarations = declarations(&file, source, &code);
        for grammar in &file.grammars {
            let mut scope = Scope {
                start: grammar.span.byte_start,
                end: grammar.span.byte_end,
                symbols: Vec::new(),
                uses: Vec::new(),
            };
            let exports_rules = exports_rules(grammar);
            for (name, kind, span, exported) in
                std::iter::once((&grammar.name, "grammar", grammar.span, false))
                    .chain(grammar.tokens.iter().map(|t| {
                        let exported = grammar.rules.is_empty() || exports_rules;
                        (&t.name, "token", t.span, exported)
                    }))
                    .chain(
                        grammar
                            .rules
                            .iter()
                            .map(|r| (&r.name, "rule", r.span, exports_rules)),
                    )
            {
                if let Some(symbol) = symbol(&shared_source, &code, uri, name, kind, span, exported)
                {
                    result.declarations.push(symbol.clone());
                    if kind != "grammar" {
                        scope.uses.push((name.clone(), symbol.start, symbol.end));
                        scope.symbols.push((name.clone(), symbol));
                    }
                } else {
                    result.safe = false;
                }
            }
            for token in &grammar.tokens {
                if let TokenKind::Declarative { expression } = &token.kind {
                    let mut expected = Vec::new();
                    lexical_refs(expression, &mut expected);
                    let actual: Vec<_> = lexical_uses(source, &lex, token.span)
                        .into_iter()
                        .filter(|(name, _, _)| {
                            !["XID_START", "XID_CONTINUE"].contains(&name.as_str())
                                || expected.contains(name)
                        })
                        .collect();
                    if expected.iter().eq(actual.iter().map(|u| &u.0)) {
                        scope.uses.extend(actual);
                    } else {
                        result.safe = false;
                    }
                }
            }
            for setting in &grammar.settings {
                if setting.key == "whitespace" {
                    if let SettingValue::String(style) = &setting.value {
                        policy(&lex, &mut scope, setting.span, style);
                    }
                }
            }
            for rule in &grammar.rules {
                let mut uses = Vec::new();
                body_uses(&rule.body, &mut uses);
                for (name, start, end) in uses {
                    // Expansion/rewrite may retain a span that does not spell a reference.
                    // Like Java, only the AST name plus its real source origin authorizes edits.
                    let word = word_in(&lex, start, end);
                    if let Some((found, from, to)) = word.filter(|w| w.0 == name) {
                        scope.uses.push((found, from, to));
                    } else {
                        result.safe = false;
                    }
                }
                for annotation in &rule.annotations {
                    if let AnnotationKind::Whitespace { style: Some(style) } = &annotation.kind {
                        policy(&lex, &mut scope, annotation.span, style);
                    }
                }
            }
            result.scopes.push(scope);
        }
        let path = uri::file_path(uri);
        if let Some(error) = path.as_ref().err().filter(|_| code.contains("@import")) {
            result.module_failure(source, error.clone());
            return result;
        }
        let mut resolver = path
            .as_ref()
            .ok()
            .map(|p| Resolver::with_sources(p, sources));
        for (i, grammar) in file.grammars.iter().enumerate() {
            for import in &grammar.imports {
                result.import(i, uri, source, import, resolver.as_mut(), false);
            }
        }
        let mut linked_file = None;
        if file.grammars.iter().any(|g| !g.imports.is_empty()) && !result.module_failed() {
            if let (Ok(path), Some(resolver)) = (path, resolver.as_mut()) {
                // Like Java's editor, link the AST: no root grammar location is added.
                match modules::resolve_ast(file.clone(), source, &path, resolver, &parse_module) {
                    Ok(linked) => {
                        file = linked.ast().clone();
                        linked_file = Some(linked);
                    }
                    Err(error) => result.module_failure(source, error),
                }
            }
        }
        // Java suppresses warnings and validation after a module failure.
        if !result.module_failed() {
            for warning in unlaxer_generator::warnings::collect_written(&written) {
                let (start, end) = warning
                    .span
                    .map_or((0, source.chars().next().map_or(0, char::len_utf8)), |s| {
                        (s.byte_start, s.byte_end)
                    });
                result.diagnostics.push(json!({"range":text::range(source,start,end),"severity":2,"code":warning.code,"source":"ubnf-generator","message":warning.line()}));
            }
            for grammar in &file.grammars {
                for mut issue in unlaxer_generator::validation::collect(grammar) {
                    // An imported rule has no text here: show the reference that imports it.
                    let imported = linked_file
                        .as_ref()
                        .zip(issue.rule.as_deref())
                        .and_then(|(linked, rule)| linked.imported_rule(grammar, rule));
                    if let Some((_, position)) = &imported {
                        issue.message += &format!(" (imported from {position})");
                    }
                    let mut diagnostic = validation_diagnostic(source, &declarations, &issue);
                    if let Some((rule, _)) = imported {
                        let span = rule.reference;
                        diagnostic["range"] = text::range(source, span.byte_start, span.byte_end);
                    }
                    result.diagnostics.push(diagnostic);
                }
            }
        }
        result
    }
    fn module_failed(&self) -> bool {
        self.diagnostics.iter().any(|d| d["code"] == "E-MODULE")
    }
    fn module_error(&mut self, source: &str, start: usize, end: usize, message: String) {
        let mut range = text::range(source, start, end);
        // UbnfEditorIndex's outer/recovery catch uses min(1, String.length),
        // unlike the base syntax diagnostic's one-code-point range. Preserve
        // that UTF-16 width even when it bisects a supplementary scalar.
        if start == 0
            && source.chars().next().is_some_and(|c| c.len_utf16() == 2)
            && end == source.chars().next().unwrap().len_utf8()
        {
            range["end"] = json!({"line":0,"character":1});
        }
        self.diagnostics.push(json!({"range":range,"severity":1,"code":"E-MODULE","source":"ubnf-module","message":message}));
    }
    fn module_failure(&mut self, source: &str, error: String) {
        self.module_error(
            source,
            0,
            source.chars().next().map_or(0, char::len_utf8),
            format!(
                "import を解決できません。保存場所・alias・token 名を確認してください: {error}"
            ),
        );
    }
    fn import(
        &mut self,
        scope: usize,
        uri: &str,
        source: &str,
        import: &ImportDecl,
        resolver: Option<&mut Resolver>,
        recovered: bool,
    ) {
        let loaded = (|| -> Result<Vec<(String, Symbol)>, String> {
            let path = uri::file_path(uri)?;
            let resolver = resolver.ok_or("file URI required")?;
            let probe = GrammarDecl {
                name: "Editor".into(),
                imports: vec![import.clone()],
                settings: vec![],
                tokens: vec![],
                rules: vec![],
                span: import.span,
            };
            let probe = UbnfFile {
                grammars: vec![probe],
                span: import.span,
            };
            modules::resolve_ast(probe, source, &path, resolver, &parse_module)?;
            let module = resolver.import_path(&path, modules::import_specifier(&import.path)?)?;
            let text = resolver.read_source(&module)?;
            let identity = resolver.identity(&module)?;
            let module_uri = identity.as_ref().map_or_else(
                || text::file_uri(&module),
                |id| {
                    text::package_uri(id["sha256"].as_str().unwrap(), id["file"].as_str().unwrap())
                },
            );
            let origin = match identity {
                Some(id) => {
                    self.virtual_sources
                        .insert(module_uri.clone(), text.clone());
                    format!(
                        "{}@{} · sha256 {} · {}",
                        id["id"].as_str().unwrap(),
                        id["version"].as_str().unwrap(),
                        id["sha256"].as_str().unwrap(),
                        id["file"].as_str().unwrap()
                    )
                }
                None => module_uri.clone(),
            };
            let parsed = failure::parse_module(text, &module)?;
            let grammar = &parsed.ast().grammars[0];
            let rules = module_rules(&parsed, grammar, &import.alias, &origin, &module_uri);
            Ok(grammar
                .tokens
                .iter()
                .map(|t| {
                    let detail = parsed.slice(t.span).expect("parser returned token span");
                    let symbol = Symbol {
                        name: t.name.clone(),
                        kind: "token",
                        detail,
                        origin: origin.clone(),
                        uri: module_uri.clone(),
                        range: text::source_range(parsed.source(), t.name_span),
                        start: t.name_span.codepoint_start,
                        end: t.name_span.codepoint_end,
                        exported: true,
                    };
                    (format!("{}.{}", import.alias, t.name), symbol)
                })
                .chain(rules)
                .collect())
        })();
        match loaded {
            Ok(symbols) => self.scopes[scope].symbols.extend(symbols),
            Err(error) => {
                let (start, end) = if recovered {
                    (0, source.chars().next().map_or(0, char::len_utf8))
                } else {
                    (import.span.byte_start, import.span.byte_end)
                };
                self.module_error(
                    source,
                    start,
                    end,
                    format!("import {}: {error}", import.alias),
                );
            }
        }
    }
    pub fn scope(&self, offset: usize) -> Option<&Scope> {
        self.scopes
            .iter()
            .find(|s| s.start <= offset && offset <= s.end)
    }
}
/// Symbols of the rules that a rule module exports.
fn module_rules(
    parsed: &LosslessSourceSnapshot,
    grammar: &GrammarDecl,
    alias: &str,
    origin: &str,
    uri: &str,
) -> Vec<(String, Symbol)> {
    if grammar.rules.is_empty() {
        return Vec::new();
    }
    // An unpaired surrogate and its substitute are both one code point and one UTF-16 unit.
    let source = parsed.source().java_utf8_stream();
    let code = text::mask(&source);
    let byte = |codepoint: usize| {
        let mut points = source.char_indices();
        points.nth(codepoint).map_or(source.len(), |(at, _)| at)
    };
    let rules = grammar.rules.iter().filter_map(|rule| {
        let span = Span {
            byte_start: byte(rule.span.codepoint_start),
            byte_end: byte(rule.span.codepoint_end),
            ..rule.span
        };
        let start = declared_at(&code, &rule.name, "rule", span)?;
        let end = start + rule.name.len();
        let symbol = Symbol {
            name: rule.name.clone(),
            kind: "rule",
            detail: parsed.slice(rule.span).expect("parser returned rule span"),
            origin: origin.into(),
            uri: uri.into(),
            range: text::Range::new(&source, start, end),
            start,
            end,
            exported: true,
        };
        Some((format!("{alias}.{}", rule.name), symbol))
    });
    rules.collect()
}
/// Other files may refer to these declarations, so this document alone cannot rename them.
fn exports_rules(grammar: &GrammarDecl) -> bool {
    grammar.settings.iter().any(|setting| {
        setting.key == "feature"
            && matches!(&setting.value, SettingValue::String(value) if value == modules::RULE_MODULES)
    })
}
fn parse_module(source: SourceText, path: &Path) -> Result<UbnfFile, String> {
    failure::parse_module(source, path).map(LosslessSourceSnapshot::into_ast)
}
/// `UbnfEditorIndex.recoveredImports`: complete declarations in the raw text whose
/// `@import` is code. A nonmatching attempt resumes after its first character.
fn recovered_imports(source: &str, code: &str) -> Vec<ImportDecl> {
    let space = |text: &str| text.len() - text.trim_start_matches(text::regex_space).len();
    let word = |text: &str| text.len() - text.trim_start_matches(text::word).len();
    let declaration = |start: usize| -> Option<usize> {
        let mut at = start + "@import".len();
        for keyword in [None, Some("from")] {
            let gap = space(&source[at..]);
            let name = &source[at + gap..][..word(&source[at + gap..])];
            if gap == 0 || !keyword.map_or(text::identifier(name), |k| name == k) {
                return None;
            }
            at += gap + name.len();
        }
        let gap = space(&source[at..]);
        at += gap;
        let mut rest = source[at..].char_indices();
        if gap == 0 || rest.next()?.1 != '\'' {
            return None;
        }
        while let Some((i, c)) = rest.next() {
            match c {
                '\'' => return Some(at + i + 1),
                // Java's '.' excludes every line terminator.
                '\\' => {
                    rest.next().filter(|(_, c)| {
                        !matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
                    })?;
                }
                _ => {}
            }
        }
        None
    };
    let mut imports = Vec::new();
    let mut from = 0;
    while let Some(start) = source[from..].find("@import").map(|i| from + i) {
        let Some(end) = declaration(start) else {
            from = start + 1;
            continue;
        };
        if code[start..].starts_with("@import") {
            let text = format!("grammar Editor {{ {} }}", &source[start..end]);
            imports.extend(
                parse(&text)
                    .into_iter()
                    .flat_map(|f| f.grammars)
                    .flat_map(|g| g.imports),
            );
        }
        from = end;
    }
    imports
}

/// `UbnfEditorIndex.symbol`: the declared name inside its declaration. The search
/// region bounds the text, so a keyword at its start needs no boundary before it.
fn declared_at(code: &str, name: &str, kind: &str, span: Span) -> Option<usize> {
    let region = &code[span.byte_start..span.byte_end];
    let boundary = |at: usize| !region[..at].chars().next_back().is_some_and(text::word);
    let rest = |at: usize| region[at..].trim_start_matches(text::regex_space);
    let head = if kind == "rule" { name } else { kind };
    region
        .match_indices(head)
        .find_map(|(at, _)| {
            let end = at + head.len();
            if !boundary(at) {
                return None;
            }
            if kind == "rule" {
                return rest(end).starts_with("::=").then_some(at);
            }
            let after = rest(end);
            let start = region.len() - after.len();
            let named = start > end
                && after
                    .strip_prefix(name)
                    .is_some_and(|after| !after.chars().next().is_some_and(text::word));
            named.then_some(start)
        })
        .map(|at| span.byte_start + at)
}
fn symbol(
    source: &Arc<str>,
    code: &str,
    uri: &str,
    name: &str,
    kind: &'static str,
    span: Span,
    exported: bool,
) -> Option<Symbol> {
    let start = declared_at(code, name, kind, span)?;
    let end = start + name.len();
    Some(Symbol {
        name: name.into(),
        kind,
        detail: source[span.byte_start..span.byte_end].into(),
        origin: uri.into(),
        uri: uri.into(),
        range: text::Range::new(source, start, end),
        start,
        end,
        exported,
    })
}
fn word_in(lex: &[Lexeme], start: usize, end: usize) -> Option<(String, usize, usize)> {
    // Lexemes are in source order; a whole-document search per reference is quadratic.
    let first = lex.partition_point(|t| t.start < start);
    let (i, t) = lex
        .iter()
        .enumerate()
        .skip(first)
        .take_while(|(_, t)| t.end <= end)
        .find(|(_, t)| text::identifier(t.text))?;
    let (name, after) = qualified(lex, i);
    (lex[after - 1].end <= end).then_some((name, t.start, lex[after - 1].end))
}
fn lexical_uses(source: &str, lex: &[Lexeme], span: Span) -> Vec<(String, usize, usize)> {
    let Some(mut i) = lex
        .iter()
        .position(|t| t.start >= span.byte_start && t.text == "::=")
        .map(|i| i + 1)
    else {
        return vec![];
    };
    let begin = lex[i - 1].end;
    let code = text::mask(source);
    let mut out = Vec::new();
    while i < lex.len() && lex[i].start < span.byte_end {
        let t = &lex[i];
        if !text::identifier(t.text) {
            i += 1;
            continue;
        }
        let (name, end) = qualified(lex, i);
        i = end;
        if ["ANY", "EOF", "BOF", "BOL", "EOL"].contains(&name.as_str()) {
            continue;
        }
        let before = code[begin..t.start].trim_end_matches(text::regex_space);
        if before.strip_suffix('(').is_some_and(|s| {
            let s = s.trim_end_matches(text::regex_space);
            s.ends_with("CAPTURE") || s.ends_with("SAME_AS")
        }) {
            continue;
        }
        if lex.get(end).is_some_and(|v| v.text == "(")
            && [
                "CAPTURE",
                "SAME_AS",
                "LOOKAHEAD",
                "NEGATIVE_LOOKAHEAD",
                "CHAR_RANGE",
                "NEGATION",
            ]
            .contains(&name.as_str())
        {
            continue;
        }
        out.push((name, t.start, lex[end - 1].end));
    }
    out
}
fn qualified(lex: &[Lexeme], start: usize) -> (String, usize) {
    let mut name = lex[start].text.to_owned();
    let mut end = start + 1;
    while end + 1 < lex.len() && lex[end].text == "." && text::identifier(lex[end + 1].text) {
        name.push('.');
        name.push_str(lex[end + 1].text);
        end += 2;
    }
    (name, end)
}
fn policy(lex: &[Lexeme], scope: &mut Scope, span: Span, name: &str) {
    if name.eq_ignore_ascii_case("none") || name.eq_ignore_ascii_case("javaStyle") {
        return;
    }
    for (i, t) in lex
        .iter()
        .enumerate()
        .filter(|(_, t)| t.start >= span.byte_start && t.end <= span.byte_end)
    {
        let (found, end) = qualified(lex, i);
        if found == name {
            scope.uses.push((name.into(), t.start, lex[end - 1].end));
            break;
        }
    }
}
fn lexical_refs(expression: &unlaxer_ubnf::lexical::LexicalExpression, out: &mut Vec<String>) {
    if let Some(name) = expression
        .text
        .as_str()
        .filter(|_| expression.op == unlaxer_ubnf::lexical::Op::REF)
    {
        out.push(name.to_owned());
    }
    for child in &expression.children {
        lexical_refs(child, out);
    }
}
fn body_uses(body: &RuleBody, out: &mut Vec<(String, usize, usize)>) {
    for seq in &body.alternatives {
        for item in &seq.elements {
            atom_uses(&item.element, out);
        }
    }
}
fn atom_uses(atom: &AtomicElement, out: &mut Vec<(String, usize, usize)>) {
    match &atom.kind {
        ElementKind::RuleRef { namespace, name } => out.push((
            namespace
                .as_ref()
                .map_or_else(|| name.clone(), |n| format!("{n}.{name}")),
            atom.span.byte_start,
            atom.span.byte_end,
        )),
        // Java TransparentElement: COMMIT/LABEL/CATCH/CAPTURE/CAPTURE_SCOPE (and the COMMIT
        // inserted by @autoCommit) hold references like a group. Skipping them let rename
        // leave stale references behind (#886).
        ElementKind::Group(b)
        | ElementKind::OwnedCapture { body: b, .. }
        | ElementKind::CaptureScope(b)
        | ElementKind::Commit { body: b, .. }
        | ElementKind::Label { body: b, .. }
        | ElementKind::Catch { choice: b, .. }
        | ElementKind::Optional(b)
        | ElementKind::Repeat(b) => body_uses(b, out),
        ElementKind::OneOrMore(a) | ElementKind::BoundedRepeat { element: a, .. } => {
            atom_uses(a, out)
        }
        ElementKind::Separated { element, separator } => {
            atom_uses(element, out);
            atom_uses(separator, out);
        }
        _ => {}
    }
}

/// A Java `UbnfEditorIndex` declaration: grammar, then tokens, then rules per grammar,
/// each the first lexeme its node-bounded pattern matches (masked comments/strings).
struct Declaration {
    name: String,
    start: usize,
    end: usize,
    /// `tokenDetail` of the token node text; `None` for grammars and rules.
    detail: Option<String>,
}

fn declarations(file: &UbnfFile, source: &str, code: &str) -> Vec<Declaration> {
    let mut out = vec![];
    let mut find = |name: &str, span: Span, kind: &str| {
        if let Some(start) = declared_at(code, name, kind, span) {
            out.push(Declaration {
                name: name.into(),
                start,
                end: start + name.len(),
                detail: (kind == "token")
                    .then(|| token_detail(&source[span.byte_start..span.byte_end])),
            });
        }
    };
    for grammar in &file.grammars {
        find(&grammar.name, grammar.span, "grammar");
        for token in &grammar.tokens {
            find(&token.name, token.span, "token");
        }
        for rule in &grammar.rules {
            find(&rule.name, rule.span, "rule");
        }
    }
    out
}

/// Java `(?s)\btoken\s+\w+\s*(?:::=|=)\s*(.*)` (ASCII classes), first match, then `strip()`.
fn token_detail(declaration: &str) -> String {
    let bytes = declaration.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let skip = |mut i: usize, test: &dyn Fn(u8) -> bool| {
        while i < bytes.len() && test(bytes[i]) {
            i += 1;
        }
        i
    };
    for (at, _) in declaration.match_indices("token") {
        if at > 0 && word(bytes[at - 1]) {
            continue;
        }
        let name = skip(at + 5, &space);
        if name == at + 5 {
            continue;
        }
        let after = skip(name, &word);
        if after == name {
            continue;
        }
        let op = skip(after, &space);
        let rest = if declaration[op..].starts_with("::=") {
            op + 3
        } else if declaration[op..].starts_with('=') {
            op + 1
        } else {
            continue;
        };
        return declaration[skip(rest, &space)..]
            .trim_matches(text::java_whitespace)
            .to_owned();
    }
    String::new()
}

fn validation_diagnostic(
    source: &str,
    declarations: &[Declaration],
    issue: &unlaxer_generator::validation::Issue,
) -> Value {
    // Java's `decls` keeps the document-wide first declaration of each name (putIfAbsent).
    let declaration = |name: &str| declarations.iter().find(|d| d.name == name);
    let mut range = json!({"start":{"line":0,"character":0},"end":{"line":0,"character":1}});
    let unresolved = (issue.code == "W-TOKEN-UNRESOLVED")
        .then(|| {
            issue
                .message
                .strip_prefix("token ")?
                .split_once(" references unresolved parser class: ")
        })
        .flatten();
    let detail_range = unresolved.and_then(|(name, _)| {
        let site = declaration(name)?;
        let detail = site.detail.as_deref()?;
        let line_start = source[..site.start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = source[site.start..]
            .find('\n')
            .map_or(source.len(), |i| site.start + i);
        let col = source[line_start..line_end].find(detail)?;
        Some(text::range(
            source,
            line_start + col,
            line_start + col + detail.len(),
        ))
    });
    if let Some(found) = detail_range {
        range = found;
    } else if let Some(site) = issue.rule.as_deref().and_then(declaration) {
        range = text::range(source, site.start, site.end);
    }
    json!({"range":range,"severity":if issue.code.starts_with("W-"){2}else{1},"code":issue.code,"source":"ubnf-validator","message":format!("{} — {}",issue.message,issue.hint)})
}
