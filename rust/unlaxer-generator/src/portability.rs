//! Read-only capability inventory followed by structural validation when possible.
//! String API is I/O-free; file API resolves local lexical modules.
use crate::adapters::{token_contract_diagnostics, AdapterRegistry};
use std::fmt::Write;
use unlaxer_ubnf::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub subject: String,
    pub span: Option<Span>,
    /// Source ID when `span` is a position of an imported grammar (#1065).
    pub source: Option<String>,
    pub expected_tokens: Option<Vec<String>>,
    pub cause_code: Option<String>,
}

impl Diagnostic {
    pub fn severity(&self) -> &'static str {
        "error"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub portable: bool,
    /// passed / blocked (by capabilities) / failed / unavailable (syntax error)
    pub structure: &'static str,
    pub diagnostics: Vec<Diagnostic>,
}

/// Generation target of a check. The host running the check does not matter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Rust,
    Java,
}

impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Target::Rust => "rust",
            Target::Java => "java",
        }
    }
}

impl Report {
    pub fn to_json(&self) -> String {
        self.to_json_for(Target::Rust)
    }

    pub fn to_json_for(&self, target: Target) -> String {
        let diagnostics = self
            .diagnostics
            .iter()
            .map(|d| {
                let span = d.span.map_or_else(
                    || "null".into(),
                    |s| {
                        format!(
                            "{{\"start\":{},\"end\":{}}}",
                            s.codepoint_start, s.codepoint_end
                        )
                    },
                );
                let source = d.source.as_ref().map_or_else(String::new, |source| {
                    format!(",\"source\":{}", quote(source))
                });
                let expected = d.expected_tokens.as_ref().map_or_else(String::new, |values| {
                    format!(",\"expectedTokens\":[{}]", values.iter().map(|s| quote(s)).collect::<Vec<_>>().join(","))
                });
                let cause = d.cause_code.as_ref().map_or_else(String::new, |code| format!(",\"causeCode\":{}", quote(code)));
                format!(
                    "{{\"code\":{},\"severity\":\"error\"{source},\"span\":{},\"subject\":{}{expected}{cause}}}",
                    quote(d.code),
                    span,
                    quote(&d.subject)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"schemaVersion\":1,\"target\":{},\"portable\":{},\"structure\":{},\"diagnostics\":[{}]}}",
            quote(target.name()), self.portable, quote(self.structure), diagnostics)
    }
}

pub(crate) fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            ch if ch < ' ' => {
                write!(out, "\\u{:04x}", ch as u32).unwrap();
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Inventory every unsupported construct in the complete AST. Structural errors
/// remain fail-first per grammar, and are explicitly blocked by capability errors.
pub fn check(source: &str) -> Report {
    check_for(source, Target::Rust)
}

/// Java's `UBNFMapper.parseWithSource`: a Java keyword needs no boundary (#1146).
fn java_parse(source: &str) -> std::result::Result<SourceSnapshot, unlaxer_ubnf::Diagnostic> {
    use crate::authoring::failure::{reading, Reading};
    let parsed = parse_with_source(source);
    match reading(source, parsed.is_err()) {
        Reading::Frontend => parsed,
        Reading::Breaks(breaks) => parse_with_source_breaks(source, &breaks),
        Reading::Rejected => Err(unlaxer_ubnf::Diagnostic {
            kind: DiagnosticKind::Syntax,
            message: String::new(),
            span: Span::default(),
            line: 1,
            column: 1,
        }),
    }
}

pub fn check_for(source: &str, target: Target) -> Report {
    let snapshot = match java_parse(source) {
        Ok(snapshot) => snapshot,
        Err(error) if error.message.starts_with("E-REGEX-RETIRED:") => {
            // Java ends the span after the spelling without trivia (#1146).
            let end = crate::authoring::failure::retired_end(source, error.span);
            let span = Span {
                codepoint_end: end,
                byte_end: error.span.byte_start
                    + source[error.span.byte_start..]
                        .chars()
                        .take(end - error.span.codepoint_start)
                        .map(char::len_utf8)
                        .sum::<usize>(),
                ..error.span
            };
            return Report {
                portable: false,
                structure: "unavailable",
                diagnostics: vec![Diagnostic {
                    code: "E-REGEX-RETIRED",
                    subject: "E-REGEX-RETIRED: REGEX execution was removed; use token NAME ::= expression; (see docs/regex-retirement.md)".into(),
                    span: Some(span),
                    source: None,
                    expected_tokens: None,
                    cause_code: None,
                }],
            };
        }
        Err(error) if parameterized_code(&error.message).is_some() => {
            return Report {
                portable: false,
                structure: "unavailable",
                diagnostics: vec![Diagnostic {
                    code: parameterized_code(&error.message).unwrap(),
                    subject: error.message,
                    span: Some(error.span),
                    source: None,
                    expected_tokens: None,
                    cause_code: None,
                }],
            }
        }
        Err(_) => {
            let (span, expected) = crate::authoring::failure::syntax_failure(source);
            return Report {
                portable: false,
                structure: "unavailable",
                diagnostics: vec![Diagnostic {
                    code: "P-SYNTAX",
                    subject: "UBNF syntax".into(),
                    span: Some(span),
                    source: None,
                    expected_tokens: Some(expected),
                    cause_code: None,
                }],
            };
        }
    };
    check_ast_for(snapshot.ast(), target)
}

/// Positioned parameterized-rule rejections (#701) keep their own code and span.
fn parameterized_code(message: &str) -> Option<&'static str> {
    [
        "E-PARAM-ARITY",
        "E-PARAM-UNDEFINED",
        "E-PARAM-CYCLE",
        "E-PARAM-LIMIT",
        "E-PARAM-ANNOTATION",
        "E-PARAM-CAPTURE",
        "E-PARAM-SHADOW",
        "E-PARAM-DUPLICATE",
        "E-PARAM-RESERVED",
        "E-PARAM-NAME-COLLISION",
        "E-PARAM-KIND",
    ]
    .into_iter()
    .find(|code| {
        message
            .strip_prefix(code)
            .is_some_and(|rest| rest.starts_with(':'))
    })
}

pub fn check_file(path: &std::path::Path) -> Report {
    check_file_for(path, Target::Rust)
}

pub fn check_file_for(path: &std::path::Path, target: Target) -> Report {
    if let Ok(source) = crate::modules::normalize(path)
        .and_then(|path| std::fs::read_to_string(path).map_err(|e| e.to_string()))
    {
        match parse(&source) {
            Ok(file)
                if file.grammars.iter().any(|g| {
                    !g.imports.is_empty()
                        && g.settings.iter().any(|s| {
                            s.key == "ubnf"
                                && matches!(&s.value, SettingValue::String(v) if v == "v2")
                        })
                }) => {}
            _ => return check_for(&source, target),
        }
    }
    match crate::modules::load_linked(path) {
        Ok(linked) => check_linked_for(&linked, target),
        Err(_) => Report {
            portable: false,
            structure: "blocked",
            diagnostics: vec![Diagnostic {
                code: "P-MODULE",
                subject: "UBNF module resolution".into(),
                span: None,
                source: None,
                expected_tokens: None,
                cause_code: None,
            }],
        },
    }
}

pub fn check_ast(file: &UbnfFile) -> Report {
    check_ast_for(file, Target::Rust)
}

pub fn check_ast_for(file: &UbnfFile, target: Target) -> Report {
    report(file, target, |_| None)
}

/// Like [`check_ast`], locating the diagnostics of imported rules in their own source.
pub fn check_linked(linked: &crate::modules::LinkedFile) -> Report {
    check_linked_for(linked, Target::Rust)
}

pub fn check_linked_for(linked: &crate::modules::LinkedFile, target: Target) -> Report {
    report(linked.ast(), target, |span| {
        linked.imported_source(span).map(str::to_owned)
    })
}

fn report(file: &UbnfFile, target: Target, source: impl Fn(Span) -> Option<String>) -> Report {
    if target == Target::Java {
        return check_java(file, source);
    }
    let mut inventory = Inventory {
        diagnostics: Vec::new(),
    };
    if file.grammars.is_empty() {
        inventory.add("P-GRAMMAR-COUNT", "expected one grammar", file.span);
    }
    for grammar in &file.grammars {
        if !crate::grammar_files::valid_name(grammar) {
            inventory.add("P-GRAMMAR-NAME", &grammar.name, grammar.span);
        }
    }
    for (grammar, module) in crate::grammar_files::collisions(file) {
        inventory.add("P-OUTPUT-COLLISION", module, grammar.span);
    }
    for grammar in &file.grammars {
        inventory.grammar(grammar);
    }
    let structure = if inventory.diagnostics.is_empty() {
        for grammar in &file.grammars {
            let result = crate::lowering::lower_for_check(grammar)
                .and_then(|ir| unlaxer_codegen::validate_ir(&ir).map_err(|e| e.to_string()));
            if let Err(error) = result {
                if let Some(rule) = error
                    .strip_prefix("E-COMMONFIELD-MISMATCH: ")
                    .and_then(|s| s.split(": ").next())
                    .and_then(|name| grammar.rules.iter().find(|r| r.name == name))
                {
                    inventory.add("P-COMMONFIELD", "commonField schema", rule.span);
                } else if let Some(rule) = error
                    .strip_prefix("E-NESTED-SHAPE: ")
                    .and_then(|s| s.split(": ").next())
                    .and_then(|name| grammar.rules.iter().find(|r| r.name == name))
                {
                    inventory.add("P-NESTED-SHAPE", "nested capture schema", rule.span);
                } else {
                    inventory.structure(grammar, &error);
                }
            }
        }
        if inventory.diagnostics.is_empty() {
            "passed"
        } else {
            "failed"
        }
    } else {
        "blocked"
    };
    inventory.report(structure, source)
}

/// #1068: the Java generators' verdict. See `java_target` for the checks themselves.
fn check_java(file: &UbnfFile, source: impl Fn(Span) -> Option<String>) -> Report {
    let mut inventory = Inventory {
        diagnostics: Vec::new(),
    };
    if file.grammars.is_empty() {
        inventory.add("P-GRAMMAR-COUNT", "expected one grammar", file.span);
    }
    for grammar in &file.grammars {
        if !crate::grammar_files::valid_name(grammar) {
            inventory.add("P-GRAMMAR-NAME", &grammar.name, grammar.span);
        }
    }
    // Java destinations collide by package and case-insensitive class name, unlike Rust modules.
    let mut owners = std::collections::HashSet::new();
    for grammar in &file.grammars {
        let package = grammar
            .settings
            .iter()
            .find(|setting| setting.key == "package")
            .map_or("generated", |setting| match &setting.value {
                SettingValue::String(value) => value.as_str(),
                _ => "",
            });
        if !owners.insert(format!("{package}/{}", grammar.name.to_ascii_lowercase())) {
            inventory.add(
                "P-OUTPUT-COLLISION",
                format!("{package}.{}", grammar.name),
                grammar.span,
            );
        }
    }
    if !inventory.diagnostics.is_empty() {
        return inventory.report("blocked", source);
    }
    for grammar in &file.grammars {
        match crate::java_target::validator(grammar) {
            Ok(errors) => {
                for (code, name) in errors {
                    let rule = name
                        .as_ref()
                        .and_then(|name| grammar.rules.iter().find(|rule| rule.name == *name));
                    let (subject, span) = rule.map_or((&grammar.name, grammar.span), |rule| {
                        (&rule.name, rule.span)
                    });
                    inventory.add(interned(&code), subject, span);
                }
            }
            Err(_) => inventory.add("P-STRUCTURE", "Java structural constraints", grammar.span),
        }
    }
    // Emission starts only when every grammar is valid, like the Java CLI.
    if inventory.diagnostics.is_empty() {
        for grammar in &file.grammars {
            if crate::java_target::emission(grammar).is_err() {
                inventory.add("P-STRUCTURE", "Java structural constraints", grammar.span);
            }
        }
    }
    let structure = if inventory.diagnostics.is_empty() {
        "passed"
    } else {
        "failed"
    };
    inventory.report(structure, source)
}

/// Validator codes are a small fixed vocabulary; keep the public field's static type.
fn interned(code: &str) -> &'static str {
    use std::sync::{Mutex, OnceLock};
    static CODES: OnceLock<Mutex<std::collections::BTreeSet<&'static str>>> = OnceLock::new();
    let mut codes = CODES.get_or_init(Mutex::default).lock().unwrap();
    if let Some(known) = codes.get(code) {
        return known;
    }
    let owned: &'static str = Box::leak(code.to_owned().into_boxed_str());
    codes.insert(owned);
    owned
}

struct Inventory {
    diagnostics: Vec<Diagnostic>,
}

impl Inventory {
    fn report(
        mut self,
        structure: &'static str,
        source: impl Fn(Span) -> Option<String>,
    ) -> Report {
        for diagnostic in &mut self.diagnostics {
            diagnostic.source = diagnostic.span.and_then(&source);
            // A report names positions by source and code points alone.
            if diagnostic.source.is_some() {
                if let Some(span) = &mut diagnostic.span {
                    (span.byte_start, span.byte_end) = (usize::MAX, usize::MAX);
                }
            }
        }
        // Root positions first, then each imported source, then unlocated diagnostics.
        self.diagnostics.sort_by(|a, b| {
            fn key(d: &Diagnostic) -> (bool, Option<&str>, usize, usize) {
                d.span.map_or((true, None, 0, 0), |s| {
                    (
                        false,
                        d.source.as_deref(),
                        s.codepoint_start,
                        s.codepoint_end,
                    )
                })
            }
            key(a)
                .cmp(&key(b))
                .then_with(|| a.code.cmp(b.code))
                .then_with(|| a.subject.cmp(&b.subject))
        });
        self.diagnostics.dedup();
        Report {
            portable: self.diagnostics.is_empty(),
            structure,
            diagnostics: self.diagnostics,
        }
    }
    fn add(&mut self, code: &'static str, subject: impl Into<String>, span: Span) {
        self.diagnostics.push(Diagnostic {
            code,
            subject: subject.into(),
            span: Some(span),
            source: None,
            expected_tokens: None,
            cause_code: None,
        });
    }
    // 例外の説明文から対象を推測せず、共通 validator の最初の診断を参照する。
    fn structure(&mut self, grammar: &GrammarDecl, error: &str) {
        let prefix = error.split(':').next().unwrap_or("");
        let mut code = (prefix.starts_with("E-")
            && prefix
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-'))
        .then(|| prefix.to_owned());
        let mut name = None;
        if !error.contains("depth exceeds") {
            if let Some(issue) = crate::validation::collect(grammar)
                .into_iter()
                .find(|issue| !issue.code.starts_with("W-") && issue.code != "E-JAVA-TOKEN-FINAL")
            {
                code = Some(issue.code);
                name = issue.rule;
            }
        }
        let Some(code) = code else {
            self.add("P-STRUCTURE", "Rust structural constraints", grammar.span);
            return;
        };
        if name.is_none() {
            name = grammar
                .tokens
                .iter()
                .find(|token| match &token.kind {
                    TokenKind::CaseInsensitive { word } => code == "E-CI-EMPTY" && word.is_empty(),
                    TokenKind::CharRange { min, max } => {
                        code == "E-TOKEN-RANGE-SURROGATE"
                            && (*min as u32) <= 0xdfff
                            && (*max as u32) >= 0xd800
                    }
                    _ => false,
                })
                .map(|token| token.name.clone());
        }
        // 同名の規則より、原因が確定している token 宣言を優先する。
        let token_cause = matches!(
            code.as_str(),
            "E-CI-EMPTY" | "E-CI-SCALAR" | "E-TOKEN-RANGE-SURROGATE"
        );
        let origin = name.as_ref().and_then(|name| {
            grammar
                .rules
                .iter()
                .find(|rule| !token_cause && rule.name == *name)
                .map(|rule| (&rule.name, rule.span))
                .or_else(|| {
                    grammar
                        .tokens
                        .iter()
                        .find(|token| token.name == *name)
                        .map(|token| (&token.name, token.span))
                })
        });
        let (subject, span) = origin.unwrap_or((&grammar.name, grammar.span));
        self.add("P-STRUCTURE", subject, span);
        self.diagnostics.last_mut().unwrap().cause_code = Some(code);
    }
    fn grammar(&mut self, grammar: &GrammarDecl) {
        // Java recompiles the lexical tokens for every lookup; the result is the same for one
        // grammar, so compile at most once here (keeps check linear in @whitespace count).
        let lexical = Lexical::new();
        let (_, adapter_issues) = AdapterRegistry::from_grammar(grammar);
        for issue in adapter_issues {
            self.add(issue.code, issue.subject, issue.span);
        }
        for issue in token_contract_diagnostics(grammar) {
            self.add(issue.code, issue.subject, issue.span);
        }
        for issue in crate::lexical_contexts::problems(grammar) {
            self.diagnostics.push(issue);
        }
        for issue in crate::token_stream::problems(grammar) {
            self.add(issue.code, issue.subject, issue.span);
        }
        for issue in crate::indentation::problems(grammar) {
            self.add(issue.code, issue.subject, issue.span);
        }
        for problem in crate::raising::problems(grammar) {
            self.add(problem.code, problem.subject, problem.span);
        }
        for issue in crate::global_comment::problems(grammar) {
            self.add(issue.code, issue.subject, issue.span);
        }
        for import in &grammar.imports {
            self.add("P-IMPORT", import.path.java_utf8_stream(), import.span);
        }
        for setting in &grammar.settings {
            match (&*setting.key, &setting.value) {
                (
                    "package" | "memoSafeToken" | "tokenStream" | "embedding" | "indentation"
                    | "automaticSemicolon" | "literalBoundary",
                    SettingValue::String(_),
                ) => {}
                // Java scanGrammar leaves ubnf/feature validation to structural lowering.
                // Block values still receive P-SETTING through the default arm.
                ("ubnf" | "feature", SettingValue::String(_)) => {}
                // @comment has its own E-COMMENT-* diagnostics, including the block form check.
                ("tokenAdapter" | "tokenContract" | "embedded" | "comment", _) => {}
                ("whitespace", SettingValue::String(value)) => {
                    if !named_whitespace(&lexical, grammar, value) {
                        self.add("P-WHITESPACE", value, setting.value_span);
                    }
                }
                _ => self.add("P-SETTING", &setting.key, setting.span),
            }
        }
        for token in &grammar.tokens {
            match &token.kind {
                TokenKind::Declarative { .. } | TokenKind::Adapter { .. } => {}
                TokenKind::Simple { parser_class } => {
                    if crate::lowering::token_expression(&token.kind).is_err() {
                        self.add("P-EXTERNAL-TOKEN", parser_class, token.span);
                    }
                }
                TokenKind::Regex { .. } => self.add("P-TOKEN-KIND", "REGEX", token.span),
                TokenKind::CaseInsensitive { .. } => {}
                TokenKind::Until { .. }
                | TokenKind::Negation { .. }
                | TokenKind::Lookahead { .. }
                | TokenKind::NegativeLookahead { .. }
                | TokenKind::Any
                | TokenKind::Eof
                | TokenKind::Empty
                | TokenKind::CharRange { .. } => {}
            }
        }
        for rule in &grammar.rules {
            let skip = rule.annotations.iter().any(|annotation| {
                matches!(annotation.kind, AnnotationKind::Skip | AnnotationKind::Enum)
            });
            for annotation in &rule.annotations {
                if skip && matches!(annotation.kind, AnnotationKind::Mapping { .. }) {
                    continue;
                }
                self.annotation(&lexical, grammar, annotation);
            }
            self.body(&rule.body);
        }
    }
    fn annotation(&mut self, lexical: &Lexical, grammar: &GrammarDecl, annotation: &Annotation) {
        let span = annotation.span;
        match &annotation.kind {
            AnnotationKind::Root
            | AnnotationKind::LeftAssoc
            | AnnotationKind::RightAssoc
            | AnnotationKind::LongestChoice
            | AnnotationKind::UniqueLongestChoice
            | AnnotationKind::NamePredicate { .. }
            | AnnotationKind::Predicate { .. }
            | AnnotationKind::PredictiveChoice
            | AnnotationKind::Precedence { .. }
            | AnnotationKind::Declares { .. }
            | AnnotationKind::Backref { .. }
            | AnnotationKind::Catalog { .. }
            | AnnotationKind::LexicalContext { .. } => {}
            AnnotationKind::Mapping { class_name, params } => {
                if !identifier(&crate::common_fields::rust_name(class_name)) {
                    self.add("P-MAPPING-TYPE", class_name, span);
                }
                for param in params {
                    if !identifier(param) || matches!(&**param, "span" | "semantics") {
                        self.add("P-FIELD-NAME", param, span);
                    }
                }
            }
            AnnotationKind::Whitespace { style } => {
                let style = style.as_deref().unwrap_or("javaStyle");
                if !named_whitespace(lexical, grammar, style) {
                    self.add("P-WHITESPACE", style, span);
                }
            }
            AnnotationKind::Interleave { profile } => {
                if !matches!(profile.trim(), "javaStyle" | "commentsAndSpaces") {
                    self.add("P-INTERLEAVE", profile, span);
                }
            }
            AnnotationKind::ScopeTree { mode } => {
                if !matches!(mode.trim(), "lexical" | "dynamic") {
                    self.add("P-SCOPE-MODE", mode, span);
                }
            }
            AnnotationKind::Eval { .. } => {}
            AnnotationKind::Doc { .. } | AnnotationKind::Recovery { .. } => {}
            AnnotationKind::Skip => {}
            // Generated as if absent, like Java; `simple_annotations::warnings` reports the
            // ignored ones as W-ANNOTATION-IGNORED (#715), so P-ANNOTATION is no longer issued.
            AnnotationKind::Simple { .. } => {}
            AnnotationKind::CommonField { .. } => {}
            AnnotationKind::Enum => {}
        }
    }
    fn body(&mut self, body: &RuleBody) {
        for sequence in &body.alternatives {
            for annotated in &sequence.elements {
                self.element(&annotated.element);
            }
        }
    }
    fn element(&mut self, element: &AtomicElement) {
        match &element.kind {
            ElementKind::OwnedCapture { body, .. }
            | ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Catch { choice: body, .. }
            | ElementKind::Group(body)
            | ElementKind::Optional(body)
            | ElementKind::Repeat(body) => self.body(body),
            ElementKind::OneOrMore(element) | ElementKind::BoundedRepeat { element, .. } => {
                self.element(element)
            }
            ElementKind::Separated { element, separator } => {
                self.element(element);
                self.element(separator);
            }
            ElementKind::RuleRef {
                namespace: Some(namespace),
                name,
            } => self.add(
                "P-QUALIFIED-REFERENCE",
                format!("{namespace}.{name}"),
                element.span,
            ),
            ElementKind::Replay { .. } | ElementKind::Error(_) => {}
            ElementKind::Terminal(_)
            | ElementKind::RuleRef {
                namespace: None, ..
            } => {}
        }
    }
}

fn identifier(value: &str) -> bool {
    let mut chars = value.chars();
    chars.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && !matches!(value, "Self" | "self" | "super" | "crate")
}

/// Lazily compiled declarative tokens of one grammar (`None` when compilation fails).
type Lexical = std::cell::OnceCell<
    Option<std::collections::HashMap<String, unlaxer_ubnf::lexical::LexicalExpression>>,
>;

fn named_whitespace(lexical: &Lexical, grammar: &GrammarDecl, value: &str) -> bool {
    // Java resolves even built-in styles only after LexicalCompiler.compile succeeds.
    lexical
        .get_or_init(|| crate::lexical::compile_syntax(grammar).ok())
        .as_ref()
        .is_some_and(|definitions| {
            whitespace(value)
                || definitions
                    .get(value.trim())
                    .is_some_and(|expression| !expression.nullable())
        })
}
fn whitespace(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("javaStyle") || value.trim().eq_ignore_ascii_case("none")
}
