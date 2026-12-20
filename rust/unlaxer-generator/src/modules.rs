//! File-based grammar modules. Import aliases are namespaces, not host package names.
//! docs/ubnf-rule-modules.md is the contract shared with the Java UBNFModuleLoader.
use crate::input::FileError;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use unlaxer_ubnf::lexical::{LexicalExpression, Op};
use unlaxer_ubnf::*;

mod spans;

/// Feature with which a module exports its rules in addition to its declarative tokens (#1065).
pub const RULE_MODULES: &str = "ruleModulesV1";

/// One UBNF source of a linked file. Sources\[0\] is the root grammar file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedSource {
    /// Path relative to the root grammar's directory, or `pkg:<id>@<version>/<file>`.
    pub id: String,
    pub text: SourceText,
    base: usize,
}

impl LinkedSource {
    /// UTF-16 offsets of a span of this source.
    pub fn utf16(&self, span: Span) -> Option<(usize, usize)> {
        let start = self.text.position(span.codepoint_start)?.utf16;
        Some((start, self.text.position(span.codepoint_end)?.utf16))
    }
    pub fn slice(&self, span: Span) -> Option<SourceText> {
        self.text.slice(span.codepoint_start..span.codepoint_end)
    }
}

/// Where a node of a linked AST was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin<'a> {
    pub source: &'a LinkedSource,
    /// Position in `source`. Byte offsets are `usize::MAX` for a non-scalar source.
    pub span: Span,
}

/// A rule merged into a root grammar by its imports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedRule {
    pub grammar: String,
    pub rule: String,
    /// Span of the declaration; resolve it with [`LinkedFile::origin`].
    pub span: Span,
    /// The root reference through which the rule was (transitively) imported.
    pub reference: Span,
}

/// A linked file with the sources its nodes came from.
///
/// Spans of root nodes are unchanged. A node of an imported source keeps the code-point
/// range of its own source; its byte range is moved behind the other sources, so `origin`
/// tells equal code-point ranges of different sources apart.
#[derive(Clone, Debug)]
pub struct LinkedFile {
    file: UbnfFile,
    sources: Vec<LinkedSource>,
    imported: Vec<ImportedRule>,
}

impl LinkedFile {
    pub fn ast(&self) -> &UbnfFile {
        &self.file
    }
    pub fn into_ast(self) -> UbnfFile {
        self.file
    }
    pub fn sources(&self) -> &[LinkedSource] {
        &self.sources
    }
    /// Imported rules in generation order.
    pub fn imported_rules(&self) -> &[ImportedRule] {
        &self.imported
    }
    pub fn origin(&self, span: Span) -> Option<Origin<'_>> {
        let index = self
            .sources
            .iter()
            .rposition(|source| source.base <= span.byte_start)?;
        let source = &self.sources[index];
        let byte = |value: usize| match source.text {
            SourceText::Scalar(_) => value - source.base,
            SourceText::Units(_) => usize::MAX,
        };
        Some(Origin {
            source,
            span: Span {
                byte_start: byte(span.byte_start),
                byte_end: byte(span.byte_end),
                ..span
            },
        })
    }
    /// An imported rule of `grammar` with its display position, `<source ID> [start,end)`.
    pub fn imported_rule(
        &self,
        grammar: &GrammarDecl,
        rule: &str,
    ) -> Option<(&ImportedRule, String)> {
        let rule = self
            .imported
            .iter()
            .find(|item| item.grammar == grammar.name && item.rule == rule)?;
        let origin = self.origin(rule.span)?;
        let position = format!(
            "{} [{},{})",
            origin.source.id, origin.span.codepoint_start, origin.span.codepoint_end
        );
        Some((rule, position))
    }
    /// The imported source of a span; `None` for the root grammar file.
    pub fn imported_source(&self, span: Span) -> Option<&str> {
        self.origin(span)
            .filter(|origin| origin.source.base > 0)
            .map(|origin| origin.source.id.as_str())
    }
    /// One line per rejected imported rule, appended to a generation failure.
    pub(crate) fn import_notes(&self, grammar: &GrammarDecl) -> String {
        if !self
            .imported
            .iter()
            .any(|rule| rule.grammar == grammar.name)
        {
            return String::new();
        }
        let issues = crate::validation::collect(grammar);
        let rejected = |rule: &ImportedRule| {
            issues.iter().any(|issue| {
                issue.code.starts_with("E-") && issue.rule.as_deref() == Some(&rule.rule)
            })
        };
        let notes = self.imported.iter().filter(|rule| rejected(rule));
        let notes = notes.filter_map(|rule| {
            let (_, position) = self.imported_rule(grammar, &rule.rule)?;
            Some(format!(
                "\nnote: rule {} is imported from {position}",
                rule.rule
            ))
        });
        notes.collect()
    }
}

pub fn load(path: &Path) -> Result<UbnfFile, String> {
    load_linked(path).map(LinkedFile::into_ast)
}

/// Load a grammar file and its imports, keeping the source of every node.
pub fn load_linked(path: &Path) -> Result<LinkedFile, String> {
    load_with_errors(path).map_err(|error| error.to_string())
}

pub(crate) fn load_with_errors(path: &Path) -> Result<LinkedFile, FileError> {
    let path = normalize(path)?;
    let source = crate::input::read_grammar(&path)?;
    resolve_root(
        &source,
        &path,
        &mut crate::packages::Resolver::new(&path),
        true,
    )
}

/// The linked AST alone. See [`LinkedFile`] for the spans of imported nodes.
pub fn resolve(
    source: &str,
    path: &Path,
    packages: &mut crate::packages::Resolver,
) -> Result<UbnfFile, String> {
    resolve_linked(source, path, packages).map(LinkedFile::into_ast)
}

pub fn resolve_linked(
    source: &str,
    path: &Path,
    packages: &mut crate::packages::Resolver,
) -> Result<LinkedFile, String> {
    resolve_root(source, path, packages, true).map_err(|error| error.to_string())
}

/// Parses one imported module body. An editor supplies the host-specific failure text.
pub type ModuleParser<'a> = &'a dyn Fn(SourceText, &Path) -> Result<UbnfFile, String>;

/// Link a root that the caller already parsed from `source`, as Java's editor does.
/// Imported modules go through `parse`; like an AST without a source snapshot, failures
/// in a multi-grammar root have no grammar-location wrapper.
pub fn resolve_ast(
    file: UbnfFile,
    source: &str,
    path: &Path,
    packages: &mut crate::packages::Resolver,
    parse: ModuleParser<'_>,
) -> Result<LinkedFile, String> {
    let path = normalize(path)?;
    link_root(file, source, &path, packages, parse, false).map_err(|error| error.to_string())
}

fn parse_module(source: SourceText, _: &Path) -> Result<UbnfFile, String> {
    parse_source(source)
        .map(LosslessSourceSnapshot::into_ast)
        .map_err(|error| error.to_string())
}

/// Java's vocabulary inspection resolves an AST without a source snapshot, so
/// even multi-grammar I/O failures have no grammar-location wrapper.
pub(crate) fn resolve_for_inspect(
    source: &str,
    path: &Path,
    packages: &mut crate::packages::Resolver,
) -> Result<UbnfFile, String> {
    resolve_root(source, path, packages, false)
        .map(LinkedFile::into_ast)
        .map_err(|error| error.to_string())
}

fn resolve_root(
    source: &str,
    path: &Path,
    packages: &mut crate::packages::Resolver,
    include_location: bool,
) -> Result<LinkedFile, FileError> {
    let path = normalize(path)?;
    let file = parse(source).map_err(|e| e.to_string())?;
    link_root(
        file,
        source,
        &path,
        packages,
        &parse_module,
        include_location,
    )
}

fn link_root(
    mut file: UbnfFile,
    source: &str,
    path: &Path,
    packages: &mut crate::packages::Resolver,
    parse: ModuleParser<'_>,
    include_location: bool,
) -> Result<LinkedFile, FileError> {
    let mut loader = Loader {
        root: path.parent().unwrap_or(Path::new("/")).to_owned(),
        packages,
        parse,
        modules: Vec::new(),
        cache: BTreeMap::new(),
        stack: BTreeSet::from([crate::packages::identity_key(path)]),
        next_base: source.len() + 1,
        sources: vec![LinkedSource {
            id: path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            text: source.into(),
            base: 0,
        }],
    };
    let mut imported = Vec::new();
    let multiple = file.grammars.len() > 1;
    for grammar in &mut file.grammars {
        let rules = loader.link(grammar, path).map_err(|error| {
            if multiple && include_location {
                error.context(&format!(
                    "grammar {} [{},{})",
                    grammar.name, grammar.span.codepoint_start, grammar.span.codepoint_end
                ))
            } else {
                error
            }
        })?;
        imported.extend(rules);
    }
    Ok(LinkedFile {
        file,
        sources: loader.sources,
        imported,
    })
}

/// Absolute lexical file identity, shared by CLI readers and module/package loading.
/// Does not resolve symlinks or require removed components to exist.
pub fn normalize(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    Ok(crate::packages::normalize(&absolute))
}
pub fn import_specifier(source: &SourceText) -> Result<&str, String> {
    let units = match source {
        // java.nio.file.Path rejects NUL; a network or package reference fails earlier.
        SourceText::Scalar(text)
            if !cfg!(windows)
                && text.contains('\0')
                && !text.contains("://")
                && !text.starts_with("pkg:") =>
        {
            return Err(format!("Nul character not allowed: {text}"));
        }
        SourceText::Scalar(text) => return Ok(text),
        SourceText::Units(units) => units,
    };
    if units
        .windows(3)
        .any(|part| part == [b':' as u16, b'/' as u16, b'/' as u16])
    {
        return Err(error(format!(
            "network imports are unsupported: {}",
            source.java_utf8_stream()
        )));
    }
    if units.starts_with(&[b'p' as u16, b'k' as u16, b'g' as u16, b':' as u16]) {
        return Err("E-PACKAGE: invalid package ID".to_owned());
    }
    let reason = if units.contains(&0) {
        "Nul character not allowed"
    } else {
        "Malformed input or input contains unmappable characters"
    };
    Err(format!("{reason}: {}", source.java_utf8_stream()))
}

fn error(message: impl std::fmt::Display) -> String {
    format!("E-MODULE: {message}")
}
/// A qualified (`alias.Name`) or module-local name.
#[derive(Clone)]
enum Target {
    Token { module: usize, name: String },
    Rule { module: usize, name: String },
}
type Scope = BTreeMap<String, Target>;

struct Module {
    /// Source ID.
    id: String,
    /// Rules are present only in a rule module.
    grammar: GrammarDecl,
    exports: BTreeMap<String, LexicalExpression>,
    imports: Scope,
    /// Aliases of rule modules, whose undefined names may be rules.
    rule_aliases: BTreeSet<String>,
}
impl Module {
    fn local(&self, index: usize, name: &str) -> Option<Target> {
        if self.grammar.rules.iter().any(|rule| rule.name == name) {
            Some(Target::Rule {
                module: index,
                name: name.into(),
            })
        } else {
            self.exports.contains_key(name).then(|| Target::Token {
                module: index,
                name: name.into(),
            })
        }
    }
}

struct Loader<'a> {
    root: PathBuf,
    packages: &'a mut crate::packages::Resolver,
    parse: ModuleParser<'a>,
    modules: Vec<Module>,
    cache: BTreeMap<PathBuf, usize>,
    stack: BTreeSet<PathBuf>,
    next_base: usize,
    sources: Vec<LinkedSource>,
}
impl Loader<'_> {
    fn module(&mut self, path: &Path) -> Result<usize, FileError> {
        let path = normalize(path)?;
        let key = crate::packages::identity_key(&path);
        if self.stack.contains(&key) {
            return Err(error(format!("cyclic import: {}", path.display())).into());
        }
        if let Some(module) = self.cache.get(&key) {
            return Ok(*module);
        }
        if self.stack.len() >= 64 {
            return Err(error("import depth exceeds 64").into());
        }
        self.stack.insert(key.clone());
        let result = self.read_module(&path);
        self.stack.remove(&key);
        let index = result?;
        self.cache.insert(key, index);
        Ok(index)
    }

    fn read_module(&mut self, path: &Path) -> Result<usize, FileError> {
        // Another drive or share has no module ID; reading it first would already contact its host.
        #[cfg(windows)]
        crate::windows_path::same_root(&self.root.to_string_lossy(), &path.to_string_lossy())?;
        let source = self.packages.read_source_with_errors(path)?;
        let text = source.clone();
        let mut file = (self.parse)(source, path)?;
        if file.grammars.len() != 1 {
            return Err(error(format!(
                "import requires exactly one grammar: {}",
                path.display()
            ))
            .into());
        }
        let mut grammar = file.grammars.remove(0);
        let rules = exports_rules(&grammar);
        if !rules
            && (!grammar.rules.is_empty()
                || grammar
                    .tokens
                    .iter()
                    .any(|t| !matches!(t.kind, TokenKind::Declarative { .. })))
        {
            return Err(error(format!(
                "only declarative token modules can be imported: {}",
                path.display()
            ))
            .into());
        }
        if !crate::adapters::feature_diagnostics(&grammar).is_empty() {
            return Err(error(format!("invalid module features: {}", path.display())).into());
        }
        let base = self.next_base;
        let length = match &text {
            SourceText::Scalar(text) => text.len(),
            SourceText::Units(units) => units.len(),
        };
        spans::shift(&mut grammar, base, matches!(text, SourceText::Scalar(_)));
        let id = self.source_id(path)?;
        if rules {
            module_boundary(&grammar, &id)?;
        }
        self.next_base += length + 1;
        self.sources.push(LinkedSource {
            id: id.clone(),
            text,
            base,
        });
        // Tokens link and compile exactly as in a token module.
        let mut tokens = GrammarDecl {
            rules: Vec::new(),
            ..grammar.clone()
        };
        let (imports, rule_aliases) = self.imports(&tokens, path)?;
        if !tokens.imports.is_empty() {
            self.link_tokens(&mut tokens, &imports, &rule_aliases)?;
        }
        let exports = crate::lexical::compile_syntax(&tokens)
            .map_err(|message| format!("E-LEXICAL: {message}"))?
            .into_iter()
            .collect();
        let module = Module {
            id,
            grammar,
            exports,
            imports,
            rule_aliases,
        };
        let index = self.modules.len();
        self.modules.push(module);
        self.check_references(index)?;
        Ok(index)
    }

    fn source_id(&mut self, path: &Path) -> Result<String, String> {
        if let Some(identity) = self.packages.identity(path)? {
            let field = |name: &str| identity[name].as_str().unwrap_or_default().to_owned();
            return Ok(format!(
                "pkg:{}@{}/{}",
                field("id"),
                field("version"),
                field("file")
            ));
        }
        relative(&self.root, path)
    }

    /// Names visible as `alias.Name`, in a module or in the root grammar.
    fn imports(
        &mut self,
        grammar: &GrammarDecl,
        path: &Path,
    ) -> Result<(Scope, BTreeSet<String>), FileError> {
        let mut aliases = BTreeSet::new();
        let mut scope = Scope::new();
        let mut rule_aliases = BTreeSet::new();
        for declaration in &grammar.imports {
            let alias = &declaration.alias;
            if !aliases.insert(alias) {
                return Err(error(format!("duplicate import alias: {alias}")).into());
            }
            let specifier = import_specifier(&declaration.path)?;
            if specifier.contains("://") {
                return Err(
                    error(format!("network imports are unsupported: {}", specifier)).into(),
                );
            }
            let target = self.packages.import_path(path, specifier)?;
            let index = self.module(&target)?;
            let module = &self.modules[index];
            if exports_rules(&module.grammar) {
                rule_aliases.insert(alias.clone());
            }
            let names = module
                .exports
                .keys()
                .chain(module.grammar.rules.iter().map(|rule| &rule.name));
            for name in names {
                let target = module.local(index, name).expect("exported name");
                scope.insert(format!("{alias}.{name}"), target);
            }
        }
        Ok((scope, rule_aliases))
    }

    fn link_tokens(
        &self,
        grammar: &mut GrammarDecl,
        imports: &Scope,
        rule_aliases: &BTreeSet<String>,
    ) -> Result<(), String> {
        let mut linker = Linker::new(&self.modules, grammar, imports, rule_aliases);
        linker.tokens(&mut grammar.tokens)?;
        linker.settings(&mut grammar.settings)
    }

    /// Link a root grammar in place; return its imported rules.
    fn link(
        &mut self,
        grammar: &mut GrammarDecl,
        path: &Path,
    ) -> Result<Vec<ImportedRule>, FileError> {
        if grammar.imports.is_empty() {
            return Ok(Vec::new());
        }
        let (imports, rule_aliases) = self.imports(grammar, path)?;
        let mut linker = Linker::new(&self.modules, grammar, &imports, &rule_aliases);
        linker.tokens(&mut grammar.tokens)?;
        linker.settings(&mut grammar.settings)?;
        for rule in &mut grammar.rules {
            linker.annotations(None, rule)?;
            linker.body(None, &mut rule.body, None)?;
        }
        linker.root_style = trivia(grammar).map(|(style, _)| style);
        let mut linked = 0;
        while linked < linker.imported.len() {
            let (module, reference) = linker.queue[linked];
            let name = linker.imported[linked].rule.clone();
            linked += 1;
            let mut rule = self.modules[module]
                .grammar
                .rules
                .iter()
                .find(|rule| rule.name == name)
                .expect("imported rule")
                .clone();
            rule.annotations
                .retain(|annotation| annotation.kind != AnnotationKind::Root);
            linker.annotations(Some(module), &mut rule)?;
            linker.inherit_trivia(module, &mut rule)?;
            linker.body(Some(module), &mut rule.body, Some(reference))?;
            grammar.rules.push(rule);
        }
        grammar.tokens.append(&mut linker.added);
        let imported = linker.imported;
        grammar.imports.clear();
        Ok(imported)
    }

    /// Every reference of a rule module must resolve in that module, so that an unused
    /// rule cannot break later and a name can never be captured by the importing grammar.
    fn check_references(&self, index: usize) -> Result<(), String> {
        let module = &self.modules[index];
        let id = &module.id;
        let check = |name: &str, span: Span| {
            let known = if name.contains('.') {
                module.imports.contains_key(name)
            } else {
                module.local(index, name).is_some()
            };
            if known {
                Ok(())
            } else {
                Err(located(
                    "undefined reference in rule module",
                    name,
                    id,
                    span,
                ))
            }
        };
        if module.grammar.rules.is_empty() {
            return Ok(());
        }
        if let Some((style, span)) = trivia(&module.grammar) {
            if !builtin_trivia(&style) {
                check(style.trim(), span)?;
            }
        }
        for rule in &module.grammar.rules {
            for annotation in &rule.annotations {
                if let AnnotationKind::Whitespace { style: Some(style) } = &annotation.kind {
                    if !builtin_trivia(style) {
                        check(style.trim(), annotation.span)?;
                    }
                }
            }
            references(&rule.body, &check)?;
        }
        Ok(())
    }
}

/// Merges the imports of one grammar. `module` arguments name the module whose source is
/// being linked; `None` is the importing grammar itself.
struct Linker<'a> {
    modules: &'a [Module],
    imports: &'a Scope,
    rule_aliases: &'a BTreeSet<String>,
    grammar: String,
    used: BTreeSet<String>,
    synthetic: BTreeMap<String, String>,
    added: Vec<TokenDecl>,
    /// Owner of each mapping class; `None` is the root grammar.
    classes: BTreeMap<String, Option<usize>>,
    imported: Vec<ImportedRule>,
    /// Module and root reference of each imported rule.
    queue: Vec<(usize, Span)>,
    owners: BTreeMap<String, usize>,
    root_style: Option<String>,
}

impl<'a> Linker<'a> {
    fn new(
        modules: &'a [Module],
        grammar: &GrammarDecl,
        imports: &'a Scope,
        rule_aliases: &'a BTreeSet<String>,
    ) -> Self {
        Self {
            modules,
            imports,
            rule_aliases,
            grammar: grammar.name.clone(),
            used: grammar
                .tokens
                .iter()
                .map(|t| t.name.clone())
                .chain(grammar.rules.iter().map(|r| r.name.clone()))
                .collect(),
            synthetic: BTreeMap::new(),
            added: Vec::new(),
            classes: grammar
                .rules
                .iter()
                .flat_map(mapping_classes)
                .map(|class| (class.to_owned(), None))
                .collect(),
            imported: Vec::new(),
            queue: Vec::new(),
            owners: BTreeMap::new(),
            root_style: None,
        }
    }

    fn scope(&self, module: Option<usize>) -> (&'a Scope, &'a BTreeSet<String>) {
        match module {
            Some(index) => (
                &self.modules[index].imports,
                &self.modules[index].rule_aliases,
            ),
            None => (self.imports, self.rule_aliases),
        }
    }

    fn qualified(&self, module: Option<usize>, name: &str) -> Result<Target, String> {
        let (scope, rule_aliases) = self.scope(module);
        scope.get(name).cloned().ok_or_else(|| {
            let alias = name.split('.').next().unwrap_or_default();
            error(if rule_aliases.contains(alias) {
                format!("undefined imported rule or token: {name}")
            } else {
                format!("undefined imported token: {name}")
            })
        })
    }

    fn tokens(&self, tokens: &mut [TokenDecl]) -> Result<(), String> {
        for token in tokens {
            if let TokenKind::Declarative { expression } = &mut token.kind {
                self.external_refs(expression)?;
            }
        }
        Ok(())
    }

    fn external_refs(&self, expression: &mut LexicalExpression) -> Result<(), String> {
        if let Some(name) = expression
            .text
            .as_str()
            .filter(|name| expression.op == Op::REF && name.contains('.'))
        {
            match self.qualified(None, name)? {
                Target::Token { module, name } => {
                    *expression = self.modules[module].exports[&name].clone();
                }
                Target::Rule { .. } => {
                    return Err(error(format!("imported rule is not a token: {name}")))
                }
            }
            return Ok(());
        }
        for child in &mut expression.children {
            self.external_refs(child)?;
        }
        Ok(())
    }

    fn settings(&mut self, settings: &mut [GlobalSetting]) -> Result<(), String> {
        for setting in settings {
            if setting.key == "whitespace" {
                if let SettingValue::String(style) = &mut setting.value {
                    self.policy(None, style)?;
                }
            }
        }
        Ok(())
    }

    fn annotations(&mut self, module: Option<usize>, rule: &mut RuleDecl) -> Result<(), String> {
        for annotation in &mut rule.annotations {
            if let AnnotationKind::LexicalContext { tokens, .. } = &mut annotation.kind {
                for name in tokens {
                    self.policy(module, name)?;
                }
            }
            if let AnnotationKind::Whitespace { style: Some(style) } = &mut annotation.kind {
                self.policy(module, style)?;
            }
        }
        Ok(())
    }

    /// A whitespace style or lexical-context token.
    fn policy(&mut self, module: Option<usize>, style: &mut String) -> Result<(), String> {
        let target = match (module, style.contains('.')) {
            (_, true) => {
                let name = style.trim().to_owned();
                self.qualified(module, if module.is_some() { &name } else { style })?
            }
            (None, false) => return Ok(()),
            (Some(_), false) if builtin_trivia(style) => return Ok(()),
            (Some(index), false) => self.modules[index]
                .local(index, style.trim())
                .expect("checked module reference"),
        };
        match target {
            Target::Token {
                module: owner,
                name,
            } => {
                let key = match module {
                    None => style.clone(),
                    Some(_) => format!("{owner}:{name}"),
                };
                *style = self.token(key, owner, &name);
                Ok(())
            }
            Target::Rule { .. } => Err(error(format!("imported rule is not a token: {style}"))),
        }
    }

    /// An imported rule keeps the trivia of its own module instead of inheriting the
    /// importing grammar's.
    fn inherit_trivia(&mut self, module: usize, rule: &mut RuleDecl) -> Result<(), String> {
        if rule.annotations.iter().any(|annotation| {
            matches!(
                annotation.kind,
                AnnotationKind::Whitespace { .. } | AnnotationKind::Interleave { .. }
            )
        }) {
            return Ok(());
        }
        let own = trivia(&self.modules[module].grammar);
        let (mut style, span) = own.unwrap_or(("none".into(), rule.span));
        if normalized_trivia(&style)
            == normalized_trivia(self.root_style.as_deref().unwrap_or("none"))
            && builtin_trivia(&style)
        {
            return Ok(());
        }
        self.policy(Some(module), &mut style)?;
        rule.annotations.push(Annotation {
            kind: AnnotationKind::Whitespace { style: Some(style) },
            span,
        });
        Ok(())
    }

    fn token(&mut self, key: String, module: usize, name: &str) -> String {
        if let Some(name) = self.synthetic.get(&key) {
            return name.clone();
        }
        let mut index = self.synthetic.len();
        let generated = loop {
            let candidate = format!("ImportedLexical{index}");
            if self.used.insert(candidate.clone()) {
                break candidate;
            }
            index += 1;
        };
        self.synthetic.insert(key, generated.clone());
        let module = &self.modules[module];
        let declaration = module.grammar.tokens.iter().find(|t| t.name == name);
        let declaration = declaration.expect("exported token");
        self.added.push(TokenDecl {
            name: generated.clone(),
            name_span: declaration.name_span,
            span: declaration.span,
            kind: TokenKind::Declarative {
                expression: module.exports[name].clone(),
            },
        });
        generated
    }

    fn rule(&mut self, module: usize, name: &str, reference: Span) -> Result<(), String> {
        if self.owners.get(name) == Some(&module) {
            return Ok(());
        }
        let modules = self.modules;
        let rules = &modules[module].grammar.rules;
        let rule = rules.iter().find(|rule| rule.name == name);
        let rule = rule.expect("imported rule");
        let failure = |message: &str, subject: &str| {
            located(message, subject, &modules[module].id, rule.span)
        };
        if !self.used.insert(name.to_owned()) {
            return Err(failure("imported rule name is already used", name));
        }
        for class in mapping_classes(rule) {
            if *self.classes.entry(class.to_owned()).or_insert(Some(module)) != Some(module) {
                let subject = format!("{class} on {name}");
                return Err(failure("imported mapping class is already used", &subject));
            }
        }
        self.owners.insert(name.to_owned(), module);
        self.queue.push((module, reference));
        self.imported.push(ImportedRule {
            grammar: self.grammar.clone(),
            rule: name.to_owned(),
            span: rule.span,
            reference,
        });
        Ok(())
    }

    fn body(
        &mut self,
        module: Option<usize>,
        value: &mut RuleBody,
        reference: Option<Span>,
    ) -> Result<(), String> {
        for sequence in &mut value.alternatives {
            for item in &mut sequence.elements {
                self.atom(module, &mut item.element, reference)?;
            }
        }
        Ok(())
    }

    fn atom(
        &mut self,
        module: Option<usize>,
        value: &mut AtomicElement,
        reference: Option<Span>,
    ) -> Result<(), String> {
        match &mut value.kind {
            ElementKind::RuleRef { namespace, name } => {
                let (target, qualified) = match (&namespace, module) {
                    (Some(namespace), _) => {
                        let qualified = format!("{namespace}.{name}");
                        (self.qualified(module, &qualified)?, qualified)
                    }
                    (None, Some(index)) => (
                        self.modules[index]
                            .local(index, name)
                            .expect("checked module reference"),
                        name.clone(),
                    ),
                    (None, None) => return Ok(()),
                };
                let linked = match target {
                    Target::Token {
                        module: owner,
                        name,
                    } => {
                        let key = match module {
                            None => qualified,
                            Some(_) => format!("{owner}:{name}"),
                        };
                        self.token(key, owner, &name)
                    }
                    Target::Rule {
                        module: owner,
                        name,
                    } => {
                        self.rule(owner, &name, reference.unwrap_or(value.span))?;
                        name
                    }
                };
                value.kind = ElementKind::RuleRef {
                    namespace: None,
                    name: linked,
                };
            }
            ElementKind::OwnedCapture { body, .. }
            | ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Catch { choice: body, .. }
            | ElementKind::Group(body)
            | ElementKind::Optional(body)
            | ElementKind::Repeat(body) => self.body(module, body, reference)?,
            ElementKind::OneOrMore(child) | ElementKind::BoundedRepeat { element: child, .. } => {
                self.atom(module, child, reference)?
            }
            ElementKind::Separated { element, separator } => {
                self.atom(module, element, reference)?;
                self.atom(module, separator, reference)?;
            }
            _ => {}
        }
        Ok(())
    }
}

fn exports_rules(grammar: &GrammarDecl) -> bool {
    grammar.settings.iter().any(|setting| {
        setting.key == "feature"
            && matches!(&setting.value, SettingValue::String(value) if value == RULE_MODULES)
    })
}

fn located(message: &str, subject: &str, id: &str, span: Span) -> String {
    error(format!(
        "{message}: {subject} ({id} [{},{}))",
        span.codepoint_start, span.codepoint_end
    ))
}

/// Evaluator and host-code declarations stay in the grammar that owns their host.
fn module_boundary(grammar: &GrammarDecl, id: &str) -> Result<(), String> {
    for setting in &grammar.settings {
        let string = matches!(setting.value, SettingValue::String(_));
        if !string || !matches!(&*setting.key, "ubnf" | "feature" | "whitespace" | "package") {
            let subject = format!("@{}", setting.key);
            return Err(located(
                "setting cannot be imported",
                &subject,
                id,
                setting.span,
            ));
        }
    }
    let mut names = BTreeSet::new();
    for token in &grammar.tokens {
        if !matches!(token.kind, TokenKind::Declarative { .. }) {
            return Err(located(
                "host token cannot be imported",
                &token.name,
                id,
                token.span,
            ));
        }
        if !names.insert(&token.name) {
            return Err(located(
                "duplicate name in rule module",
                &token.name,
                id,
                token.span,
            ));
        }
    }
    for rule in &grammar.rules {
        if !names.insert(&rule.name) {
            return Err(located(
                "duplicate name in rule module",
                &rule.name,
                id,
                rule.span,
            ));
        }
        for annotation in &rule.annotations {
            let (message, name) = match annotation.kind {
                AnnotationKind::Eval { .. } => ("evaluator cannot be imported", "eval"),
                AnnotationKind::Predicate { .. } => ("host code cannot be imported", "predicate"),
                AnnotationKind::LexicalContext { .. } => {
                    ("token stream cannot be imported", "lexicalContext")
                }
                _ => continue,
            };
            let subject = format!("@{name} on {}", rule.name);
            return Err(located(message, &subject, id, annotation.span));
        }
    }
    Ok(())
}

fn mapping_classes(rule: &RuleDecl) -> impl Iterator<Item = &str> {
    rule.annotations
        .iter()
        .filter_map(|annotation| match &annotation.kind {
            AnnotationKind::Mapping { class_name, .. } => Some(class_name.as_str()),
            _ => None,
        })
}

fn trivia(grammar: &GrammarDecl) -> Option<(String, Span)> {
    grammar
        .settings
        .iter()
        .find_map(|setting| match &setting.value {
            SettingValue::String(style) if setting.key == "whitespace" => {
                Some((style.clone(), setting.span))
            }
            _ => None,
        })
}

fn normalized_trivia(style: &str) -> String {
    let style = style.trim();
    if builtin_trivia(style) {
        style.to_ascii_lowercase()
    } else {
        style.to_owned()
    }
}

fn builtin_trivia(style: &str) -> bool {
    let style = style.trim();
    style.eq_ignore_ascii_case("javaStyle") || style.eq_ignore_ascii_case("none")
}

fn references(
    body: &RuleBody,
    check: &dyn Fn(&str, Span) -> Result<(), String>,
) -> Result<(), String> {
    fn atom(
        value: &AtomicElement,
        check: &dyn Fn(&str, Span) -> Result<(), String>,
    ) -> Result<(), String> {
        match &value.kind {
            ElementKind::RuleRef { namespace, name } => match namespace {
                Some(namespace) => check(&format!("{namespace}.{name}"), value.span),
                None => check(name, value.span),
            },
            ElementKind::OwnedCapture { body, .. }
            | ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Catch { choice: body, .. }
            | ElementKind::Group(body)
            | ElementKind::Optional(body)
            | ElementKind::Repeat(body) => references(body, check),
            ElementKind::OneOrMore(child) | ElementKind::BoundedRepeat { element: child, .. } => {
                atom(child, check)
            }
            ElementKind::Separated { element, separator } => {
                atom(element, check)?;
                atom(separator, check)
            }
            _ => Ok(()),
        }
    }
    body.alternatives
        .iter()
        .flat_map(|sequence| &sequence.elements)
        .try_for_each(|item| atom(&item.element, check))
}

/// `path` relative to the directory `root`, with `/` separators. Both are normalized.
fn relative(root: &Path, path: &Path) -> Result<String, String> {
    let same = |left: &Path, right: &Path| {
        crate::packages::identity_key(left) == crate::packages::identity_key(right)
    };
    #[cfg(windows)]
    crate::windows_path::same_root(&root.to_string_lossy(), &path.to_string_lossy())?;
    let root: Vec<_> = root.components().collect();
    let path: Vec<_> = path.components().collect();
    let common = root
        .iter()
        .zip(&path)
        .take_while(|(left, right)| same(left.as_ref(), right.as_ref()))
        .count();
    Ok(std::iter::repeat_n("..".into(), root.len() - common)
        .chain(
            path[common..]
                .iter()
                .map(|part| part.as_os_str().to_string_lossy().into_owned()),
        )
        .collect::<Vec<String>>()
        .join("/"))
}
