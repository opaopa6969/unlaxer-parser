//! Self-contained playground project. Assets are shared byte-for-byte with the Java host.
use std::path::Path;
use unlaxer_codegen::GeneratedFile;
use unlaxer_ubnf::ast::TokenKind;

pub fn generate_profile(path: &Path) -> Result<Vec<GeneratedFile>, String> {
    generate_profile_with_errors(path).map_err(|error| error.to_string())
}

/// Profile Playground entry point preserving profile and module I/O categories.
pub fn generate_profile_with_errors(
    path: &Path,
) -> Result<Vec<GeneratedFile>, crate::input::FileError> {
    let text = crate::input::read_string(path).map_err(crate::input::FileError::Io)?;
    let profile = unlaxer_runtime::language_profile::LanguageProfile::parse(&text)?;
    let grammar_path = path
        .parent()
        .unwrap_or(Path::new("."))
        .join(profile.grammar_file());
    let ast = crate::modules::load_with_errors(&grammar_path)?.into_ast();
    if ast.grammars.len() != 1 {
        return Err(crate::input::FileError::Grammar(
            "profile requires exactly one grammar".into(),
        ));
    }
    let grammar = &ast.grammars[0];
    for entry in profile.entries.keys() {
        if profile.identity(entry)?.grammar != grammar.name
            || !grammar.rules.iter().any(|rule| rule.name == *entry)
        {
            return Err(crate::input::FileError::Grammar(
                "profile grammar/entry mismatch".into(),
            ));
        }
    }
    let mut files = generate_file_with_errors(&grammar_path)?;
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "public/profile.tsv".into(),
        content: profile.canonical_tsv(),
    });
    let index = files
        .iter_mut()
        .find(|file| file.relative_path == "public/index.html")
        .unwrap();
    index.content = index
        .content
        .replace("<body>", "<body data-profile=\"profile.tsv\">");
    Ok(files)
}

pub fn generate_package(manifest: &Path, package_id: &str) -> Result<Vec<GeneratedFile>, String> {
    let selected = crate::packaged_profiles::load(manifest, package_id)?;
    let readiness = crate::portability::check_ast(&selected.ast);
    if !readiness.portable {
        return Err(format!(
            "Playground requires a Rust-portable grammar: {}",
            readiness_diagnostics(&readiness)
        ));
    }
    let mut files = generate_resolved(selected.source, &selected.ast, &selected.vocabulary)?;
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "public/profile.tsv".into(),
        content: selected.profile.canonical_tsv(),
    });
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "public/package.json".into(),
        content: format!(
            "{}\n",
            crate::vocabulary_origins::to_json(&selected.identity)
        ),
    });
    let index = files
        .iter_mut()
        .find(|file| file.relative_path == "public/index.html")
        .unwrap();
    index.content = index
        .content
        .replace("<body>", "<body data-profile=\"profile.tsv\">");
    Ok(files)
}

pub fn generate_file(path: &Path) -> Result<Vec<GeneratedFile>, String> {
    generate_file_with_errors(path).map_err(|error| error.to_string())
}

/// Grammar Playground entry point preserving the entry-file I/O exit category.
pub fn generate_file_with_errors(
    path: &Path,
) -> Result<Vec<GeneratedFile>, crate::input::FileError> {
    let normalized = crate::modules::normalize(path)?;
    let path = normalized.as_path();
    let source = crate::input::read_grammar(path)?;
    let readiness = crate::portability::check_file(path);
    if !readiness.portable {
        let diagnostic = readiness_diagnostics(&readiness);
        return Err(format!("Playground requires a Rust-portable grammar: {diagnostic}").into());
    }
    let file = crate::modules::load(path)?;
    generate_resolved(source, &file, &crate::vocabulary_origins::inspect(path)?).map_err(Into::into)
}

fn generate_resolved(
    source: String,
    file: &unlaxer_ubnf::UbnfFile,
    vocabulary: &serde_json::Value,
) -> Result<Vec<GeneratedFile>, String> {
    if file.grammars.len() != 1 {
        return Err("playground requires exactly one grammar".into());
    }
    let grammar = &file.grammars[0];
    for token in &grammar.tokens {
        if !matches!(
            token.kind,
            TokenKind::Declarative { .. } | TokenKind::CaseInsensitive { .. }
        ) {
            return Err(format!("Playground requires declarative token {} ::= expression; (host bindings are not executed)", token.name));
        }
    }
    let ir = crate::lowering::lower(grammar)?;
    let mut files = crate::generate_grammar(grammar)?;
    for file in &mut files {
        file.relative_path = format!("src/generated/{}", file.relative_path);
    }
    macro_rules! asset {
        ($target:literal, $source:literal) => {
            files.push(GeneratedFile {
                content_utf16: None,
                relative_path: $target.into(),
                content: include_str!(concat!("../../../unlaxer-dsl/src/main/resources/", $source))
                    .into(),
            });
        };
    }
    asset!("Cargo.toml", "playground/Cargo.toml");
    asset!("package.json", "playground/package.json");
    asset!("build.mjs", "playground/build.mjs");
    asset!("serve.mjs", "playground/serve.mjs");
    asset!("README.txt", "playground/README.txt");
    asset!(".cargo/config.toml", "playground/config.toml");
    asset!("runtime/Cargo.toml", "playground/runtime-Cargo.toml");
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "runtime/LICENSE".into(),
        content: include_str!("../../../LICENSE").into(),
    });
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "runtime/UNICODE-LICENSE.txt".into(),
        content: include_str!("../../../spec-corpus/xid-identifier/UNICODE-LICENSE.txt").into(),
    });
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "public/UNICODE-LICENSE.txt".into(),
        content: include_str!("../../../spec-corpus/xid-identifier/UNICODE-LICENSE.txt").into(),
    });
    macro_rules! runtime {
        ($name:literal) => {
            files.push(GeneratedFile {
                content_utf16: None,
                relative_path: concat!("runtime/src/", $name).into(),
                content: include_str!(concat!("../../unlaxer-runtime/src/", $name)).into(),
            });
        };
    }
    runtime!("lib.rs");
    runtime!("token.rs");
    runtime!("capture_tree.rs");
    runtime!("token_trace.rs");
    runtime!("scope.rs");
    runtime!("names.rs");
    runtime!("semantic.rs");
    runtime!("semantic_rules.rs");
    runtime!("semantic_predicates.rs");
    runtime!("editor.rs");
    runtime!("editor_cst.rs");
    runtime!("editor_queries.rs");
    runtime!("language_queries.rs");
    runtime!("semantic_queries.rs");
    runtime!("semantic_project.rs");
    runtime!("semantic_query_cache.rs");
    runtime!("type_system.rs");
    runtime!("call_inference.rs");
    runtime!("cancellation.rs");
    runtime!("semantic_rename.rs");
    runtime!("source_edits.rs");
    runtime!("source.rs");
    runtime!("shared_calls.rs");
    runtime!("rule_stack.rs");
    runtime!("rule_names.rs");
    runtime!("language_profile.rs");
    runtime!("embedded.rs");
    runtime!("provider_protocol.rs");
    runtime!("provider_process.rs");
    runtime!("pipeline.rs");
    runtime!("lexing.rs");
    runtime!("layout.rs");
    runtime!("mapping.rs");
    runtime!("mapping_recovered.rs");
    runtime!("scope_environment.rs");
    runtime!("scope_tree.rs");
    runtime!("first.rs");
    runtime!("lexical.rs");
    runtime!("unicode_xid.rs");
    runtime!("unicode_grapheme_data.rs");
    runtime!("unicode_case_data.rs");
    runtime!("incremental.rs");
    runtime!("grapheme.rs");
    runtime!("long_code_fence.rs");
    runtime!("memo_retention_tests.rs");
    runtime!("suggest.rs");
    runtime!("diagnostic_format.rs");
    runtime!("recipes.rs");
    runtime!("selection.rs");
    runtime!("matched_tokens.rs");
    runtime!("cst.rs");
    let wrapper = include_str!("../../../unlaxer-dsl/src/main/resources/playground/lib.rs")
        .replace(
            "@@DOCS@@",
            if ir.rules.iter().any(|rule| !rule.documentation.is_empty()) {
                "generated::parser::RULE_DOCS"
            } else {
                "&[]"
            },
        )
        .replace("@@NAME@@", &format!("{:?}", grammar.name))
        .replace("@@ROOT@@", &ir.root.to_string());
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "src/lib.rs".into(),
        content: wrapper,
    });
    asset!("src/editor_adapter.rs", "playground/editor_adapter.rs");
    asset!("src/region_adapter.rs", "playground/region_adapter.rs");
    asset!("src/query_adapter.rs", "playground/query_adapter.rs");
    asset!("public/index.html", "playground/index.html");
    asset!("public/playground.css", "playground/playground.css");
    asset!("public/playground.js", "playground/playground.js");
    asset!("public/worker.js", "playground/worker.js");
    asset!("public/help/index.html", "ubnf-help/index.html");
    asset!("public/help/help.css", "ubnf-help/help.css");
    asset!("public/help/help.js", "ubnf-help/help.js");
    asset!("public/help/catalog.json", "ubnf-help/catalog.json");
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "public/grammar.ubnf".into(),
        content: source,
    });
    files.push(GeneratedFile {
        content_utf16: None,
        relative_path: "public/vocabulary.json".into(),
        content: format!("{}\n", crate::vocabulary_origins::to_json(vocabulary)),
    });
    Ok(files)
}

// Java List<Diagnostic>#toString, including record spans and unescaped subjects.
// Keep this presentation separate from the public check JSON contract.
fn readiness_diagnostics(report: &crate::portability::Report) -> String {
    let diagnostics = report
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.span.map_or_else(
                || "null".into(),
                |span| {
                    format!(
                        "Span[start={}, end={}]",
                        span.codepoint_start, span.codepoint_end
                    )
                },
            );
            let source = diagnostic
                .source
                .as_ref()
                .map_or_else(String::new, |source| format!(", source={source}"));
            format!(
                "Diagnostic[code={}{source}, span={span}, subject={}]",
                diagnostic.code, diagnostic.subject
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{diagnostics}]")
}
