use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "unlaxer-native-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}
fn success(output: Output) -> Output {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}
fn invoke(grammar: &Path, output: &Path, check: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_unlaxer"));
    command
        .args(["generate", "--grammar"])
        .arg(grammar)
        .arg("--output")
        .arg(output);
    if check {
        command.arg("--check");
    }
    // If the generator tries Java, Maven, Cargo or rustc during generation, this fails.
    command
        .env("PATH", "")
        .env("JAVA_HOME", "/nonexistent-unlaxer-java")
        .output()
        .unwrap()
}

#[test]
fn native_generation_needs_no_java_and_matches_the_committed_example() {
    let directory = Directory::new();
    let grammar = repo().join("../unlaxer-dsl/src/test/resources/evolution/3/Evolution.ubnf");
    let output = directory.0.join("generated");
    success(invoke(&grammar, &output, false));
    success(invoke(&grammar, &output, true));
    success(
        Command::new(env!("CARGO_BIN_EXE_unlaxer"))
            .args(["generate", "--target", "rust", "--grammar"])
            .arg(&grammar)
            .arg("--output")
            .arg(&output)
            .arg("--check")
            .env("PATH", "")
            .output()
            .unwrap(),
    );
    for name in ["mod.rs", "ast.rs", "parser.rs", "mapper.rs", "evaluator.rs"] {
        assert_eq!(
            fs::read(repo().join("examples/evolution/src/generated").join(name)).unwrap(),
            fs::read(output.join(name)).unwrap(),
            "{name}"
        );
    }
    fs::write(output.join("evaluator.rs"), "// handwritten\n").unwrap();
    assert_eq!(Some(4), invoke(&grammar, &output, true).status.code());
    assert_eq!(Some(4), invoke(&grammar, &output, false).status.code());
    assert_eq!(
        "// handwritten\n",
        fs::read_to_string(output.join("evaluator.rs")).unwrap()
    );
    let missing = directory.0.join("not-created");
    assert_eq!(Some(4), invoke(&grammar, &missing, true).status.code());
    assert!(!missing.exists());
}

#[test]
fn native_generated_operator_modules_compile_and_execute() {
    let directory = Directory::new();
    let grammar = repo().join("../unlaxer-dsl/src/test/resources/associative/Operators.ubnf");
    success(invoke(&grammar, &directory.0.join("generated"), false));
    let library = directory.0.join("libunlaxer_runtime.rlib");
    success(
        Command::new("rustc")
            .args([
                "--edition=2021",
                "--crate-type=rlib",
                "--crate-name=unlaxer_runtime",
            ])
            .arg(repo().join("unlaxer-runtime/src/lib.rs"))
            .arg("-o")
            .arg(&library)
            .output()
            .unwrap(),
    );
    let main = "mod generated; fn main() { let tree = generated::parser::parse_tree(\"10-3-2\").unwrap(); let ast = generated::mapper::map(&tree).unwrap(); drop(tree); if let generated::ast::Ast::Binary { op, right, .. } = ast { assert_eq!(op, vec![\"-\",\"-\"]); assert_eq!(right.len(), 2); } else { panic!(\"not binary\"); } }";
    fs::write(directory.0.join("main.rs"), main).unwrap();
    let compile = || {
        Command::new("rustc")
            .arg("--edition=2021")
            .arg(directory.0.join("main.rs"))
            .arg("--extern")
            .arg(format!("unlaxer_runtime={}", library.display()))
            .arg("-o")
            .arg(directory.0.join("probe"))
            .output()
            .unwrap()
    };
    success(compile());
    success(Command::new(directory.0.join("probe")).output().unwrap());
    fs::write(directory.0.join("main.rs"), "mod generated; struct Stale; impl generated::evaluator::Semantics for Stale { type Output = (); fn eval_number(&mut self, _: &str, _: unlaxer_runtime::Span) {} } fn main() {}").unwrap();
    let stale = compile();
    assert!(!stale.status.success());
    let errors = String::from_utf8_lossy(&stale.stderr);
    assert!(
        errors.contains("E0046") && errors.contains("eval_binary"),
        "{errors}"
    );
}

#[test]
fn native_nested_captures_keep_all_values_scopes_and_list_semantics() {
    let directory = Directory::new();
    let library = directory.0.join("libunlaxer_runtime.rlib");
    success(
        Command::new("rustc")
            .args([
                "--edition=2021",
                "--crate-type=rlib",
                "--crate-name=unlaxer_runtime",
            ])
            .arg(repo().join("unlaxer-runtime/src/lib.rs"))
            .arg("-o")
            .arg(&library)
            .output()
            .unwrap(),
    );
    let cases: &[(&str, &str, &[&str], &[usize])] = &[
        ("('a' @name 'b') @name", "ab", &["a", "ab"], &[0, 0]),
        ("('a' @name) @name", "a", &["a", "a"], &[0, 0]),
        ("[ 'a' @name ] @name '!'", "a!", &["a", "a"], &[0, 0]),
        ("[ 'a' @name ] @name '!'", "!", &[], &[]),
        (
            "{ 'a' @name } @name '!'",
            "aa!",
            &["a", "a", "a", "a"],
            &[0, 0, 1, 1],
        ),
        (
            "('a' @name)+ @name '!'",
            "aa!",
            &["a", "a", "a", "a"],
            &[0, 0, 1, 1],
        ),
        (
            "('a' @name){1,2} @name '!'",
            "aa!",
            &["a", "a", "a", "a"],
            &[0, 0, 1, 1],
        ),
        (
            "('a' @name) % ',' @name '!'",
            "a,a!",
            &["a", "a", "a", "a"],
            &[0, 0, 2, 2],
        ),
        ("('a' @name '😀') @name", "a😀", &["a", "a😀"], &[0, 0]),
    ];
    for (index, (body, input, expected, offsets)) in cases.iter().enumerate() {
        let path = directory.0.join(format!("case-{index}"));
        fs::create_dir(&path).unwrap();
        let grammar = path.join("Nested.ubnf");
        fs::write(
            &grammar,
            format!(
                "grammar Nested {{ @root @scopeTree(mode=lexical) \
            @declares(symbol=name) @mapping(Item,params=[name]) Root ::= {body}; }}"
            ),
        )
        .unwrap();
        success(invoke(&grammar, &path.join("generated"), false));
        success(invoke(&grammar, &path.join("generated"), true));
        fs::write(path.join("main.rs"), format!(r#"
mod generated;
use generated::ast::Ast;
use generated::evaluator::{{Semantics, evaluate}};
use unlaxer_runtime::Span;
struct Evaluator;
impl Semantics for Evaluator {{
    type Output = String;
    fn eval_item(&mut self, name: &[String], _: Span) -> String {{ name.join("|") }}
}}
fn main() {{
    let expected: &[&str] = &{expected:?};
    let offsets: &[usize] = &{offsets:?};
    let tree = generated::parser::parse_tree({input:?}).unwrap();
    assert_eq!(tree.scopes().all_declarations().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), expected);
    assert_eq!(tree.scopes().all_declarations().iter().map(|s| s.source_offset).collect::<Vec<_>>(), offsets);
    let ast = generated::mapper::map(&tree).unwrap();
    drop(tree);
    assert_eq!(ast.span(), Span {{ start: 0, end: {length} }});
    assert_eq!(evaluate(&ast, &mut Evaluator), expected.join("|"));
    let Ast::Item {{ name, .. }} = ast;
    assert_eq!(name, expected);
}}
"#, length = input.chars().count())).unwrap();
        let binary = path.join("probe");
        success(
            Command::new("rustc")
                .arg("--edition=2021")
                .arg(path.join("main.rs"))
                .arg("--extern")
                .arg(format!("unlaxer_runtime={}", library.display()))
                .arg("-o")
                .arg(&binary)
                .output()
                .unwrap(),
        );
        success(Command::new(&binary).output().unwrap());
    }
}

#[test]
fn native_right_associative_generation_evaluates_recursive_owned_nodes() {
    let directory = Directory::new();
    let library = directory.0.join("libunlaxer_runtime.rlib");
    success(
        Command::new("rustc")
            .args([
                "--edition=2021",
                "--crate-type=rlib",
                "--crate-name=unlaxer_runtime",
            ])
            .arg(repo().join("unlaxer-runtime/src/lib.rs"))
            .arg("-o")
            .arg(&library)
            .output()
            .unwrap(),
    );
    for mapped in [false, true] {
        let path = directory.0.join(if mapped { "mapped" } else { "text" });
        fs::create_dir(&path).unwrap();
        let grammar = path.join("Power.ubnf");
        let atom = if mapped {
            "@mapping(Number,params=[value]) Atom ::= (NUMBER) @value;"
        } else {
            "Atom ::= NUMBER;"
        };
        fs::write(&grammar, format!("grammar Power {{ @whitespace: javaStyle token NUMBER = org.unlaxer.parser.elementary.NumberParser\n @root @rightAssoc @precedence(level=10) @mapping(Power,params=[left,op,right]) Expr ::= Atom @left {{ '^' @op Expr @right }}; {atom} }}")).unwrap();
        success(invoke(&grammar, &path.join("generated"), false));
        success(invoke(&grammar, &path.join("generated"), true));
        let left = if mapped { "&Ast" } else { "&str" };
        let value = if mapped {
            "evaluate(left, self)"
        } else {
            // The source-preserving Atom capture includes its trailing comment trivia.
            "left.split('/').next().unwrap().trim().parse::<f64>().unwrap()"
        };
        let number = if mapped {
            "fn eval_number(&mut self, value: &str, _: Span) -> f64 { value.split('/').next().unwrap().trim().parse().unwrap() }"
        } else {
            ""
        };
        fs::write(path.join("main.rs"), format!(r#"
mod generated;
use generated::ast::Ast;
use generated::evaluator::{{Semantics, evaluate}};
use unlaxer_runtime::Span;
struct Calculator;
impl Semantics for Calculator {{
    type Output = f64;
    {number}
    fn eval_power(&mut self, left: {left}, op: &[String], right: &[Ast], _: Span) -> f64 {{
        assert_eq!(op.len(), right.len()); assert!(op.len() <= 1);
        let base = {value};
        if right.is_empty() {{ base }} else {{ assert_eq!(op[0], "^"); base.powf(evaluate(&right[0], self)) }}
    }}
}}
fn main() {{
    assert_eq!(generated::parser::OPERATORS[0].associativity, generated::parser::Associativity::Right);
    for (source, expected) in [("2^3^2",512.0), ("2^3",8.0), ("2",2.0), (" 2 ^ 3 ^ 2 ",512.0), ("2/*😀*/^3^2",512.0)] {{
        let tree = generated::parser::parse_tree(source).unwrap();
        let node = generated::mapper::map(&tree).unwrap(); drop(tree);
        assert_eq!(evaluate(&node, &mut Calculator), expected);
        assert_eq!(node.span().start, 0);
        assert_eq!(node.span().end, source.chars().count());
    }}
    for source in ["", "2^", "^2", "2^^3", "2^3x", "2^3^"] {{ assert!(generated::parser::parse_tree(source).is_err(), "{{source}}"); }}
}}
"#)).unwrap();
        success(
            Command::new("rustc")
                .arg("--edition=2021")
                .arg(path.join("main.rs"))
                .arg("--extern")
                .arg(format!("unlaxer_runtime={}", library.display()))
                .arg("-o")
                .arg(path.join("probe"))
                .output()
                .unwrap(),
        );
        success(Command::new(path.join("probe")).output().unwrap());
    }
}

#[test]
fn right_associative_invalid_shapes_are_rejected_before_output() {
    let directory = Directory::new();
    let source = "grammar Power { @root @rightAssoc @precedence(level=10) @mapping(Power,params=[left,op,right]) Expr ::= 'x' @left { '^' @op Expr @right }; }";
    let invalid = [
        (
            source.replace("@rightAssoc", "@rightAssoc @rightAssoc"),
            "conflicting associativity",
        ),
        (
            source.replace("@rightAssoc", "@leftAssoc @rightAssoc"),
            "conflicting associativity",
        ),
        (
            source.replace("@precedence(level=10)", ""),
            "occur together",
        ),
        (
            source.replace("Expr @right", "'x' @right"),
            "@rightAssoc requires",
        ),
        (
            source.replace("Expr @right", "(Expr) @right"),
            "@rightAssoc requires",
        ),
        (
            source.replace("{ '^' @op Expr @right }", "('^' @op Expr @right){0,}"),
            "@rightAssoc requires",
        ),
        (
            source.replace("'x' @left", "['x'] @left"),
            "@rightAssoc requires",
        ),
        (
            source.replace("'^' @op", "('^' @op) @op"),
            "@rightAssoc requires",
        ),
        (
            source.replace("params=[left,op,right]", "params=[right,op,left]"),
            "@rightAssoc requires",
        ),
        (
            source
                .replace("'x' @left", "['x'] @left")
                .replace("'^' @op", "['^'] @op"),
            "left recursion",
        ),
        (source.replace("'x' @left", "Expr @left"), "left recursion"),
    ];
    for (index, (text, reason)) in invalid.into_iter().enumerate() {
        let grammar = directory.0.join(format!("invalid-{index}.ubnf"));
        let output = directory.0.join(format!("output-{index}"));
        fs::write(&grammar, text).unwrap();
        let result = invoke(&grammar, &output, false);
        assert_eq!(result.status.code(), Some(3));
        let diagnostic = String::from_utf8_lossy(&result.stderr);
        assert!(diagnostic.contains(reason), "{index}: {diagnostic}");
        assert!(!output.exists());
    }
}

#[test]
fn lowerer_rejects_unsupported_or_inconsistent_grammars_without_artifacts() {
    let simple = "grammar G { @root @mapping(Value, params=[value]) Root ::= 'x' @value; }";
    let invalid = [
        (
            simple.replace("'x' @value", "Missing @value"),
            "unknown reference",
        ),
        (
            simple.replace("'x' @value", "[ 'x' ] Root @value"),
            "left recursion",
        ),
        (
            simple.replace("'x' @value", "[ [ 'x' ] ] @value"),
            "nested container capture",
        ),
        (
            simple.replace("@root", "@root @rightAssoc"),
            "occur together",
        ),
        (
            simple.replace("@root", "@root @precedence(level=1)"),
            "occur together",
        ),
        (
            simple.replace("@root", "@root @leftAssoc @precedence(level=1)"),
            "requires left",
        ),
        (
            simple.replace("params=[value]", "params=[other]"),
            "params must match",
        ),
        (simple.replace("value", "span"), "reserved capture"),
        (
            simple.replace("grammar G {", "grammar G { token T = other.NumberParser\n"),
            "unsupported external token",
        ),
        (
            simple.replace("grammar G {", "grammar G { token T = REGEX('x')\n"),
            "E-REGEX-RETIRED",
        ),
        (
            simple.replace("grammar G {", "grammar G { @whitespace: python\n"),
            "unsupported setting",
        ),
        (format!("{simple}\n{simple}"), "P-OUTPUT-COLLISION"),
    ];
    let directory = Directory::new();
    let grammar = directory.0.join("input.ubnf");
    let output = directory.0.join("generated");
    for (source, reason) in invalid {
        fs::write(&grammar, source).unwrap();
        let result = invoke(&grammar, &output, false);
        assert_eq!(
            Some(3),
            result.status.code(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(reason),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(!output.exists());
    }
    assert!(unlaxer_generator::generate(
        &simple.replace("grammar G {", "grammar G { @whitespace: none\n")
    )
    .is_ok());
}

#[test]
fn cli_flags_and_preflight_do_not_overwrite_other_files() {
    let directory = Directory::new();
    let grammar = directory.0.join("input.ubnf");
    fs::write(
        &grammar,
        "grammar G { @root @mapping(Value) Root ::= 'x'; }",
    )
    .unwrap();
    let output = directory.0.join("generated");
    fs::create_dir(&output).unwrap();
    fs::write(
        output.join("parser.rs"),
        "// Generated by unlaxer RustBackend.\nprevious",
    )
    .unwrap();
    fs::write(output.join("evaluator.rs"), "handwritten").unwrap();
    assert_eq!(Some(4), invoke(&grammar, &output, false).status.code());
    assert_eq!(
        "// Generated by unlaxer RustBackend.\nprevious",
        fs::read_to_string(output.join("parser.rs")).unwrap()
    );
    assert!(!output.join("ast.rs").exists());
    for args in [
        vec![],
        vec!["generate"],
        vec!["generate", "--bogus"],
        vec!["generate", "--check", "--check"],
        vec!["generate", "--grammar", "x", "--grammar", "y"],
    ] {
        assert_eq!(
            Some(2),
            Command::new(env!("CARGO_BIN_EXE_unlaxer"))
                .args(args)
                .output()
                .unwrap()
                .status
                .code()
        );
    }
    success(
        Command::new(env!("CARGO_BIN_EXE_unlaxer"))
            .arg("--help")
            .output()
            .unwrap(),
    );
}

#[test]
fn structural_recursion_is_bounded_even_across_transparent_rules() {
    let mut source =
        String::from("grammar G { @root @mapping(Value,params=[value]) Root ::= R0 @value; ");
    for i in 0..300 {
        source.push_str(&format!("R{i} ::= '(' R{} ')'; ", i + 1));
    }
    source.push_str("R300 ::= 'x'; }");
    let error = unlaxer_generator::generate(&source).unwrap_err();
    assert!(error.contains("analysis depth"), "{error}");
}

#[test]
fn nullable_cardinality_shared_mapping_and_operator_boundaries_are_explicit() {
    for (accepted, body) in [
        (true, "token E=EMPTY @root @mapping(V,params=[values]) Root ::= ('a' | E)+ @values;"),
        (true, "token E=EMPTY @root @mapping(V,params=[values]) Root ::= E{1,2} @values;"),
        (true, "token E=EMPTY @root @mapping(V,params=[values]) Root ::= E % E @values;"),
        (false, "@root @mapping(V) Root ::= [ 'x' ] Root;"),
        (false, "@root @mapping(V) Root ::= Prefix Root | 'x'; Prefix ::= [ 'a' ];"),
        (true, "@root @mapping(V,params=[value]) Root ::= ('a' | Node) @value; @mapping(N) Node ::= 'n';"),
        (false, "@root @mapping(V,params=[value]) Root ::= ([ 'a' ]) @value;"),
        (false, "@root Root ::= A | B; @mapping(V,params=[value]) A ::= 'a' @value; @mapping(V,params=[value]) B ::= ['b'] @value;"),
        (false, "@root Root ::= A | B; @mapping(FooBar) A ::= 'a'; @mapping(Foo_bar) B ::= 'b';"),
        (false, "@root @mapping(V,params=[left,op,right]) @leftAssoc @precedence(level=10) Root ::= Base @left { '+' @op Base @right }; @mapping(W,params=[left,op,right]) @leftAssoc @precedence(level=10) Base ::= Atom @left {'*' @op Atom @right}; Atom ::= 'a';"),
        (false, "@root @mapping(V,params=[value]) @precedence(level=10) Root ::= 'x' @value;"),
        (false, "@root @mapping(V,params=[left,op,right]) @leftAssoc Root ::= Atom @left {'+' @op Atom @right}; Atom ::= 'a';"),
        (true, "@root @mapping(V,params=[value]) Root ::= 'a' @value | 'b';"),
        (true, "@root @mapping(V,params=[values]) Root ::= 'a' @values 'b' @values;"),
    ] {
        let result = unlaxer_generator::generate(&format!("grammar G {{ {body} }}"));
        assert_eq!(accepted, result.is_ok(), "{body}: {result:?}");
    }
}

#[cfg(unix)]
#[test]
fn cli_refuses_output_file_directory_and_ancestor_symlinks() {
    use std::os::unix::fs::symlink;
    let directory = Directory::new();
    let grammar = directory.0.join("input.ubnf");
    fs::write(
        &grammar,
        "grammar G { @root @mapping(Value) Root ::= 'x'; }",
    )
    .unwrap();
    let target = directory.0.join("target");
    fs::create_dir(&target).unwrap();
    let link = directory.0.join("link");
    symlink(&target, &link).unwrap();
    assert_eq!(Some(4), invoke(&grammar, &link, false).status.code());
    assert_eq!(
        Some(4),
        invoke(
            &grammar,
            &PathBuf::from(format!("{}/", link.display())),
            false
        )
        .status
        .code()
    );
    assert_eq!(
        Some(4),
        invoke(&grammar, &link.join("."), false).status.code()
    );
    assert_eq!(
        Some(4),
        invoke(&grammar, &link.join("../unexpected"), false)
            .status
            .code()
    );
    assert_eq!(
        Some(4),
        invoke(&grammar, &link.join("nested"), false).status.code()
    );
    let external = directory.0.join("external.rs");
    fs::write(&external, "original").unwrap();
    symlink(&external, target.join("ast.rs")).unwrap();
    assert_eq!(Some(4), invoke(&grammar, &target, false).status.code());
    assert_eq!("original", fs::read_to_string(external).unwrap());
    assert!(fs::symlink_metadata(target.join("ast.rs"))
        .unwrap()
        .file_type()
        .is_symlink());
}

#[test]
fn literal_text_cannot_enable_internal_preferred_captures() {
    let files=unlaxer_generator::generate("grammar LiteralMetadata { @root @mapping(Value,params=[text]) Root ::= '#preferred-depth:' % ',' @text; }").unwrap();
    let parser = &files
        .iter()
        .find(|f| f.relative_path == "parser.rs")
        .unwrap()
        .content;
    assert!(!parser.contains("#preferred-extra:2"));
    assert!(parser.contains(".separated_by_java("));
}

/// Each process seeds hashing anew, so repeated runs catch a report that depends on hash order.
#[test]
fn left_recursion_reports_the_same_rule_on_every_run() {
    let directory = Directory::new();
    let grammar = repo().join("../story/code/calc-leftrec.ubnf");
    for index in 0..16 {
        let output = directory.0.join(format!("output-{index}"));
        let result = invoke(&grammar, &output, false);
        assert_eq!(result.status.code(), Some(3));
        let diagnostic = String::from_utf8_lossy(&result.stderr);
        assert!(
            diagnostic.contains("E-LEFT-RECURSION: left recursion at Expression"),
            "{index}: {diagnostic}"
        );
    }
}

#[test]
fn empty_literals_follow_the_java_parser_each_grammar_mode_generates() {
    let parser = |source: &str| {
        unlaxer_generator::generate(source)
            .unwrap()
            .into_iter()
            .find(|file| file.relative_path == "parser.rs")
            .unwrap()
            .content
    };
    // Java WordParser(""): the literal never matches.
    let word = parser(
        "grammar W { @root @mapping(Value, params=[value]) Root ::= 'x' @value '' [ '' ]; }",
    );
    assert!(word.contains("Expr::JavaEmptyWord, Expr::JavaEmptyWord.optional_java()"));
    assert!(!word.contains("Expr::Literal(\"\")"));
    // Java Lexing.LiteralParser(""): zero-width success, also inside lexical contexts.
    let lexical = parser("grammar L { @ubnf: v2 @tokenStream: enabled token N ::= CHAR_RANGE('a','z')+; @root @mapping(Value, params=[value]) Root ::= N @value ''; }");
    assert!(lexical.contains("Expr::JavaEmptyLiteral"));
    assert!(!lexical.contains("Expr::JavaEmptyWord"));
    let context = parser("grammar C { @ubnf: v2 token N ::= CHAR_RANGE('a','z')+; @root @mapping(Value, params=[value]) @lexicalContext(tokens=['N']) Root ::= N @value ''; }");
    assert!(context.contains("Expr::JavaEmptyLiteral"));
    // Java EMPTY is the same LiteralParser("") there (#1111), and EmptyParser everywhere else.
    for (settings, annotation, lexical) in [
        ("", "", false),
        ("@tokenStream: enabled", "", true),
        ("", "@lexicalContext(tokens=['N'])", true),
    ] {
        let empty = parser(&format!("grammar E {{ @ubnf: v2 {settings} token N ::= CHAR_RANGE('a','z')+; token E = EMPTY @root @mapping(Value, params=[value]) {annotation} Root ::= N @value [ E ] {{ E }}; }}"));
        assert_eq!(empty.contains("Expr::JavaEmptyLiteral"), lexical);
        assert_eq!(
            empty.contains("Expr::JavaEmpty,") || empty.contains("Expr::JavaEmpty."),
            !lexical
        );
    }
    assert!(
        unlaxer_generator::portability::check(
            "grammar W { @root @mapping(Value, params=[value]) Root ::= '' @value; }"
        )
        .portable
    );
}
