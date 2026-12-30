//! Self-hosting (#1069): the parser and mapper generated from `ubnf.ubnf` read that grammar, and
//! the generator produces the same parser and mapper from what they read.
//! The Java twin is `UbnfSelfHostingTest`, with the same fixture.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use unlaxer_ubnf::lexical::{LexicalExpression as Lex, Op};
use unlaxer_ubnf::*;

struct Frontend(PathBuf);
impl Drop for Frontend {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Frontend {
    /// Compile the frontend generated from `grammar`.
    fn new(grammar: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("unlaxer-self-hosting-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let frontend = Self(directory);
        let directory = &frontend.0;
        fs::create_dir(directory.join("generated")).unwrap();
        for file in unlaxer_generator::generate(grammar).unwrap() {
            fs::write(
                directory.join("generated").join(file.relative_path),
                file.content,
            )
            .unwrap();
        }
        fs::write(
            directory.join("main.rs"),
            r#"
mod generated;
fn main() {
    for path in std::env::args().skip(1) {
        match generated::parser::parse_tree(&std::fs::read_to_string(path).unwrap()) {
            Ok(tree) => println!("{}", generated::mapper::map(&tree).unwrap().canonical_json()),
            Err(_) => println!("null"),
        }
    }
}
"#,
        )
        .unwrap();
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../unlaxer-runtime/src/lib.rs");
        let library = directory.join("libunlaxer_runtime.rlib");
        output(
            Command::new("rustc")
                .args([
                    "--edition=2021",
                    "--crate-type=rlib",
                    "--crate-name=unlaxer_runtime",
                ])
                .arg(runtime)
                .arg("-o")
                .arg(&library),
        );
        output(
            Command::new("rustc")
                .arg("--edition=2021")
                .arg(directory.join("main.rs"))
                .arg("--extern")
                .arg(format!("unlaxer_runtime={}", library.display()))
                .arg("-o")
                .arg(directory.join("probe")),
        );
        frontend
    }
    /// The canonical JSON of each source, or null for a rejected one.
    fn read(&self, sources: &[&str]) -> Vec<Value> {
        let mut command = Command::new(self.0.join("probe"));
        for (index, source) in sources.iter().enumerate() {
            let path = self.0.join(format!("{index}.ubnf"));
            fs::write(&path, source).unwrap();
            command.arg(path);
        }
        output(&mut command)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}
fn output(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn the_generated_frontend_regenerates_itself_and_agrees_with_the_bootstrap_frontend() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let grammar = fs::read_to_string(root.join("unlaxer-dsl/grammar/ubnf.ubnf")).unwrap();
    let cases: Value = serde_json::from_str(
        &fs::read_to_string(root.join("spec-corpus/ubnf-self-hosting/cases.json")).unwrap(),
    )
    .unwrap();
    let valid = cases["valid"].as_array().unwrap();
    let invalid = cases["invalid"].as_array().unwrap();
    assert_eq!((valid.len(), invalid.len()), (5, 14));
    let mut sources = vec![grammar.as_str()];
    sources.extend(
        valid
            .iter()
            .chain(invalid)
            .map(|case| case["source"].as_str().unwrap()),
    );
    let trees = Frontend::new(&grammar).read(&sources);
    assert_eq!(trees.len(), sources.len());

    let before = unlaxer_ubnf::parse(&grammar).unwrap();
    let after = file(&trees[0]);
    assert_eq!(erased(&before), erased(&after));
    assert_eq!(generated(&before), generated(&after));

    for (case, tree) in valid.iter().zip(&trees[1..]) {
        let name = case["name"].as_str().unwrap();
        let source = case["source"].as_str().unwrap();
        assert!(!tree.is_null(), "{name}");
        assert_eq!(
            erased(&unlaxer_ubnf::parse(source).unwrap()),
            erased(&file(tree)),
            "{name}"
        );
        if let Some(expected) = case["nodes"].as_array() {
            let types: Vec<_> = expected.iter().map(|node| &node[0]).collect();
            let mut nodes = Vec::new();
            collect(tree, &types, &mut nodes);
            // `serde_json` sorts the fields of a node, so restore the source order.
            nodes.sort_by_key(|node| (node[1].as_u64(), std::cmp::Reverse(node[2].as_u64())));
            assert_eq!(*expected, nodes, "{name}");
        }
    }
    for (case, tree) in invalid.iter().zip(&trees[1 + valid.len()..]) {
        let name = case["name"].as_str().unwrap();
        assert!(
            unlaxer_ubnf::parse(case["source"].as_str().unwrap()).is_err(),
            "{name}"
        );
        assert!(tree.is_null(), "{name}");
    }
}

fn generated(file: &UbnfFile) -> Vec<(String, String)> {
    unlaxer_generator::generate_grammar(&file.grammars[0])
        .unwrap()
        .into_iter()
        .map(|file| (file.relative_path, file.content))
        .collect()
}

/// The positions of mapped nodes include the trivia after them, unlike the bootstrap frontend's.
fn erased(file: &UbnfFile) -> String {
    let text = format!("{file:#?}");
    let mut kept = String::new();
    let mut skipped: Option<&str> = None;
    for line in text.lines() {
        let indent = &line[..line.len() - line.trim_start().len()];
        match skipped {
            Some(start) if start == indent => skipped = None,
            Some(_) => {}
            None if line.ends_with("span: Span {") => skipped = Some(indent),
            None if line.ends_with("span: Some(") => skipped = Some(indent),
            None if line.ends_with("span: None,") => {}
            None => {
                kept += line;
                kept.push('\n');
            }
        }
    }
    kept
}

fn collect(value: &Value, types: &[&Value], nodes: &mut Vec<Value>) {
    if let Some(values) = value.as_array() {
        for value in values {
            collect(value, types, nodes);
        }
    }
    if value.is_object() {
        if types.contains(&&value["type"]) {
            nodes.push(serde_json::json!([
                value["type"],
                value["span"][0],
                value["span"][1]
            ]));
        }
        for field in value["fields"].as_object().unwrap().values() {
            collect(field, types, nodes);
        }
    }
}

// The generator's input from the canonical JSON; the Java twin is `UbnfSelfHostingBridge`.

fn kind(node: &Value) -> &str {
    node["type"].as_str().unwrap()
}
fn span(node: &Value) -> Span {
    let at = |index: usize| node["span"][index].as_u64().unwrap() as usize;
    Span {
        byte_start: at(0),
        byte_end: at(1),
        codepoint_start: at(0),
        codepoint_end: at(1),
    }
}
fn field<'a>(node: &'a Value, name: &str) -> &'a Value {
    let value = &node["fields"][name];
    assert!(node["fields"].get(name).is_some(), "{name}: {node}");
    value
}
fn optional(node: &Value, name: &str) -> Option<String> {
    let value = field(node, name);
    (!value.is_null()).then(|| value.as_str().unwrap().into())
}
fn text(node: &Value, name: &str) -> String {
    optional(node, name).unwrap()
}
fn texts(node: &Value, name: &str) -> Vec<String> {
    let values = field(node, name).as_array().unwrap();
    values.iter().map(|v| v.as_str().unwrap().into()).collect()
}
fn dotted(node: &Value) -> String {
    texts(node, "parts").join(".")
}
fn list<T>(node: &Value, name: &str, map: impl FnMut(&Value) -> T) -> Vec<T> {
    let values = field(node, name).as_array().unwrap();
    values.iter().map(map).collect()
}
/// A mapped string literal has no quotes, but still its escapes.
fn unescape(text: &str, code_points: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if c != '\\' {
            out.push(c);
            continue;
        }
        if let Some(hex) = rest.strip_prefix("u{").filter(|_| code_points) {
            let end = hex.find('}').unwrap();
            out.push(char::from_u32(u32::from_str_radix(&hex[..end], 16).unwrap()).unwrap());
            rest = &hex[end + 1..];
            continue;
        }
        let escaped = rest.chars().next().unwrap_or_default();
        out.push(match escaped {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '\\' | '\'' => escaped,
            _ => {
                out.push('\\');
                continue;
            }
        });
        rest = &rest[1..];
    }
    out
}
fn literal(node: &Value, name: &str) -> String {
    unescape(&text(node, name), false)
}
fn characters(node: &Value, name: &str) -> String {
    unescape(&text(node, name), true)
}
fn literals(node: &Value, name: &str) -> Vec<String> {
    let values = texts(node, name);
    values.iter().map(|v| unescape(v, false)).collect()
}
fn number(node: &Value, name: &str) -> Option<u32> {
    optional(node, name).map(|digits| digits.parse().unwrap())
}

fn file(node: &Value) -> UbnfFile {
    UbnfFile {
        grammars: list(node, "grammars", grammar),
        span: span(node),
    }
}

fn pair(node: &Value) -> KeyValuePair {
    KeyValuePair {
        key: text(node, "key"),
        value: literal(node, "value").into(),
        span: span(node),
    }
}

fn grammar(node: &Value) -> GrammarDecl {
    let settings = list(node, "settings", |node| {
        let key = text(node, "key");
        let value = field(node, "value");
        GlobalSetting {
            value: if kind(value) == "BlockSettingValue" {
                SettingValue::Block(list(value, "entries", pair))
            } else {
                let name = field(value, "value");
                let name = name.as_str().map_or_else(|| dotted(name), String::from);
                SettingValue::String(if key == "ubnf" && name == "2" {
                    "v2".into()
                } else {
                    name
                })
            },
            value_span: span(value),
            span: span(node),
            key,
        }
    });
    let format_two = settings
        .iter()
        .any(|setting| setting.key == "ubnf" && setting.value == SettingValue::String("v2".into()));
    let mut grammar = GrammarDecl {
        name: text(node, "name"),
        imports: list(node, "imports", |node| ImportDecl {
            alias: text(node, "alias"),
            path: literal(node, "path").into(),
            span: span(node),
        }),
        settings,
        tokens: list(node, "tokens", |node| token(node, format_two)),
        rules: list(node, "rules", |node| RuleDecl {
            annotations: list(node, "annotations", |node| Spanned {
                kind: annotation(node),
                span: span(node),
            }),
            name: text(node, "name"),
            body: body(node, "body"),
            span: span(node),
        }),
        span: span(node),
    };
    unlaxer_ubnf::lexical::resolve_scalar_builtins(&mut grammar);
    grammar
}

fn token(node: &Value, format_two: bool) -> TokenDecl {
    let class = if format_two { characters } else { literal };
    let value = field(node, "value");
    let character = |name| class(value, name).chars().next().unwrap();
    let token = if value.is_string() {
        TokenKind::Declarative {
            expression: Lex::leaf(Op::XID_IDENTIFIER, ""),
        }
    } else {
        match kind(value) {
            "DeclarativeTokenValue" => TokenKind::Declarative {
                expression: lexical(field(value, "source")),
            },
            "UntilExpression" => TokenKind::Until {
                terminator: literal(value, "terminator"),
            },
            "NegationExpression" => TokenKind::Negation {
                excluded_chars: class(value, "chars"),
            },
            "LookaheadExpression" => TokenKind::Lookahead {
                pattern: literal(value, "pattern"),
            },
            "NegativeLookaheadExpression" => TokenKind::NegativeLookahead {
                pattern: literal(value, "pattern"),
            },
            "CharRangeExpression" => match (character("min"), character("max")) {
                (min, max) if max > '\u{ffff}' => TokenKind::Declarative {
                    expression: range(min, max),
                },
                (min, max) => TokenKind::CharRange { min, max },
            },
            "CIExpression" => TokenKind::CaseInsensitive {
                word: literal(value, "word"),
            },
            "AdapterExpression" => TokenKind::Adapter {
                id: literal(value, "id"),
                version: text(value, "version"),
            },
            "AnyExpression" => TokenKind::Any,
            "EofExpression" => TokenKind::Eof,
            "EmptyExpression" => TokenKind::Empty,
            "DottedIdentifier" => TokenKind::Simple {
                parser_class: dotted(value),
            },
            _ => panic!("{value}"),
        }
    };
    TokenDecl {
        name: text(node, "name"),
        name_span: span(node),
        kind: token,
        span: span(node),
    }
}

fn range(min: char, max: char) -> Lex {
    Lex {
        min: min as i32,
        max: max as i32,
        ..Lex::leaf(Op::RANGE, "")
    }
}

fn lexical(node: &Value) -> Lex {
    let body = || lexical(field(node, "body"));
    match kind(node) {
        "LexicalChoice" => Lex::node(Op::CHOICE, list(node, "alternatives", lexical)),
        "LexicalSequence" => Lex::node(Op::SEQUENCE, list(node, "elements", lexical)),
        "LexicalElement" => {
            let atom = lexical(field(node, "atom"));
            let bounds = field(node, "bounds");
            match optional(node, "postfix").as_deref() {
                Some("?") => Lex::repeat(atom, 0, 1),
                Some("*") => Lex::repeat(atom, 0, -1),
                Some(_) => Lex::repeat(atom, 1, -1),
                None if bounds.is_null() => atom,
                None => {
                    let (min, max) = repeat(bounds);
                    Lex::repeat(atom, min as i32, max.map_or(-1, |max| max as i32))
                }
            }
        }
        "LexicalLiteral" => Lex::leaf(Op::LITERAL, literal(node, "value")),
        "LexicalGroup" => body(),
        "LexicalOptional" => Lex::repeat(body(), 0, 1),
        "LexicalRepeat" => Lex::repeat(body(), 0, -1),
        "LexicalLookahead" => Lex::node(Op::LOOK, vec![body()]),
        "LexicalNegativeLookahead" => Lex::node(Op::NOT, vec![body()]),
        "LexicalCapture" => Lex {
            text: text(node, "name").into(),
            ..Lex::node(Op::CAPTURE, vec![body()])
        },
        "LexicalSameAs" => Lex::leaf(Op::BACKREF, text(node, "name")),
        "LexicalNegation" => Lex::leaf(Op::EXCEPT, characters(node, "chars")),
        "LexicalRange" => {
            let boundary = |name| characters(node, name).chars().next().unwrap();
            range(boundary("min"), boundary("max"))
        }
        "LexicalXidIdentifier" => Lex::leaf(Op::XID_IDENTIFIER, ""),
        "LexicalReference" => match dotted(field(node, "name")).as_str() {
            "ANY" => Lex::leaf(Op::ANY, ""),
            "EOF" => Lex::leaf(Op::EOF, ""),
            "BOF" => Lex::leaf(Op::BOF, ""),
            "BOL" => Lex::leaf(Op::BOL, ""),
            "EOL" => Lex::leaf(Op::EOL, ""),
            name => Lex::leaf(Op::REF, name),
        },
        _ => panic!("{node}"),
    }
}

fn annotation(node: &Value) -> AnnotationKind {
    match kind(node) {
        "RootAnnotation" => AnnotationKind::Root,
        "MappingAnnotation" => AnnotationKind::Mapping {
            class_name: dotted(field(node, "className")),
            params: texts(node, "paramNames"),
        },
        "EvalAnnotation" => {
            let (strategy, params): (Vec<_>, Vec<_>) = list(node, "params", pair)
                .into_iter()
                .partition(|entry| entry.key == "strategy");
            AnnotationKind::Eval {
                kind: literal(node, "kind").into(),
                strategy: strategy
                    .into_iter()
                    .next()
                    .map_or_else(|| "default".into(), |entry| entry.value),
                params,
            }
        }
        "WhitespaceAnnotation" => AnnotationKind::Whitespace {
            style: optional(node, "style"),
        },
        "InterleaveAnnotation" => AnnotationKind::Interleave {
            profile: text(node, "profile"),
        },
        "LexicalContextAnnotation" => AnnotationKind::LexicalContext {
            tokens: literals(node, "tokens"),
            literals: literals(node, "literals"),
        },
        "BackrefAnnotation" => AnnotationKind::Backref {
            name: text(node, "name"),
        },
        "ScopeTreeAnnotation" => AnnotationKind::ScopeTree {
            mode: text(node, "mode"),
        },
        "DeclaresAnnotation" => AnnotationKind::Declares {
            symbol_capture: text(node, "symbol"),
            description: optional(node, "description"),
        },
        "CatalogAnnotation" => AnnotationKind::Catalog {
            context: literal(node, "context").into(),
        },
        "LeftAssocAnnotation" => AnnotationKind::LeftAssoc,
        "RightAssocAnnotation" => AnnotationKind::RightAssoc,
        "LongestChoiceAnnotation" => AnnotationKind::LongestChoice,
        "UniqueLongestChoiceAnnotation" => AnnotationKind::UniqueLongestChoice,
        "NamePredicateAnnotation" => AnnotationKind::NamePredicate {
            snapshot: literal(node, "snapshot"),
            version: literal(node, "version"),
            name: literal(node, "name"),
            kind: literal(node, "kind"),
        },
        "PredicateAnnotation" => AnnotationKind::Predicate {
            name: literal(node, "name"),
        },
        "PredictiveChoiceAnnotation" => AnnotationKind::PredictiveChoice,
        "PrecedenceAnnotation" => AnnotationKind::Precedence {
            level: text(node, "level").parse().unwrap(),
        },
        "DocAnnotation" => AnnotationKind::Doc {
            text: literal(node, "text").into(),
        },
        "RecoveryAnnotation" => match optional(node, "mode").as_deref() {
            Some("auto") => AnnotationKind::Recovery {
                mode: RecoveryMode::Auto,
                sync_tokens: Vec::new(),
            },
            Some(_) => AnnotationKind::Recovery {
                mode: RecoveryMode::Skip,
                sync_tokens: Vec::new(),
            },
            None => AnnotationKind::Recovery {
                mode: RecoveryMode::Sync,
                sync_tokens: literal(node, "syncTokens")
                    .split(',')
                    .map(|token| token.trim().to_owned())
                    .filter(|token| !token.is_empty())
                    .collect(),
            },
        },
        "SkipAnnotation" => AnnotationKind::Skip,
        "CommonFieldAnnotation" => AnnotationKind::CommonField {
            fields: texts(node, "fieldNames"),
        },
        "EnumAnnotation" => AnnotationKind::Enum,
        "SimpleAnnotation" => AnnotationKind::Simple {
            name: text(node, "name"),
        },
        _ => panic!("{node}"),
    }
}

fn body(node: &Value, name: &str) -> RuleBody {
    let node = field(node, name);
    RuleBody {
        alternatives: list(node, "alternatives", |node| Sequence {
            elements: list(node, "elements", element),
            span: span(node),
        }),
        span: span(node),
    }
}

fn repeat(node: &Value) -> (u32, Option<u32>) {
    let min = number(node, "min").unwrap();
    match optional(node, "open") {
        Some(_) => (min, number(node, "max")),
        None => (min, Some(min)),
    }
}

fn element(node: &Value) -> AnnotatedElement {
    let span = span(node);
    let mut inner = atom(field(node, "element"));
    let wrap = |element: AtomicElement| RuleBody {
        span: element.span,
        alternatives: vec![Sequence {
            span: element.span,
            elements: vec![AnnotatedElement {
                span: element.span,
                element,
                capture: None,
                typeof_constraint: None,
                capture_span: None,
                typeof_span: None,
            }],
        }],
    };
    let bounds = field(node, "bounds");
    let separator = field(node, "separator");
    if let Some(postfix) = optional(node, "postfix") {
        inner = Spanned {
            kind: match postfix.as_str() {
                "+" => ElementKind::OneOrMore(Box::new(inner)),
                "*" => ElementKind::Repeat(wrap(inner)),
                _ => ElementKind::Optional(wrap(inner)),
            },
            span,
        };
    } else if !bounds.is_null() {
        let (min, max) = repeat(bounds);
        inner = Spanned {
            kind: ElementKind::BoundedRepeat {
                element: Box::new(inner),
                min,
                max,
            },
            span,
        };
    } else if !separator.is_null() {
        inner = Spanned {
            kind: ElementKind::Separated {
                element: Box::new(inner),
                separator: Box::new(atom(separator)),
            },
            span,
        };
    }
    let typeof_constraint = field(node, "typeofConstraint");
    AnnotatedElement {
        element: inner,
        capture: optional(node, "captureName"),
        typeof_constraint: (!typeof_constraint.is_null())
            .then(|| text(typeof_constraint, "captureName")),
        capture_span: None,
        typeof_span: None,
        span,
    }
}

fn atom(node: &Value) -> AtomicElement {
    let kind = match kind(node) {
        "OwnedCaptureElement" => ElementKind::OwnedCapture {
            name: text(node, "name"),
            body: body(node, "body"),
        },
        "ReplayElement" => ElementKind::Replay {
            name: text(node, "name"),
        },
        "CaptureScopeElement" => ElementKind::CaptureScope(body(node, "body")),
        "CommitElement" => ElementKind::Commit {
            body: body(node, "body"),
            message: optional(node, "message").map(|message| unescape(&message, false)),
        },
        "LabelElement" => ElementKind::Label {
            label: text(node, "label"),
            body: body(node, "body"),
        },
        "CatchElement" => catch_element(
            body(node, "body"),
            body(node, "alternative"),
            texts(node, "labels"),
        ),
        "GroupElement" => ElementKind::Group(body(node, "body")),
        "OptionalElement" => ElementKind::Optional(body(node, "body")),
        "RepeatElement" => ElementKind::Repeat(body(node, "body")),
        "ErrorElement" => ElementKind::Error(literal(node, "message")),
        "TerminalElement" => ElementKind::Terminal(literal(node, "value").into()),
        "RuleRefElement" => {
            let namespace = texts(node, "namespace");
            ElementKind::RuleRef {
                namespace: (!namespace.is_empty()).then(|| namespace.join(".")),
                name: text(node, "name"),
            }
        }
        _ => panic!("{node}"),
    };
    Spanned {
        kind,
        span: span(node),
    }
}
