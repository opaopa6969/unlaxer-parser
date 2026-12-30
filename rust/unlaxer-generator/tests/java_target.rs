//! `check --target java` against the shared hand-written expectations (#1068).
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "unlaxer-java-target-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn contents(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| (path.clone(), fs::read(path).unwrap()))
            .collect();
        files.sort();
        files
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The grammar without its `⟦ ⟧` marks, and the marked code point ranges in opening order.
fn marked(source: &str) -> (String, Vec<(usize, usize)>) {
    let (mut text, mut spans, mut open, mut length) = (String::new(), vec![], vec![], 0);
    for ch in source.chars() {
        match ch {
            '⟦' => {
                open.push(spans.len());
                spans.push((length, 0));
            }
            '⟧' => spans[open.pop().unwrap()].1 = length,
            _ => {
                text.push(ch);
                length += 1;
            }
        }
    }
    (text, spans)
}

fn cli(directory: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_unlaxer"))
        .args(args)
        .current_dir(directory)
        .env("PATH", "")
        .env("JAVA_HOME", "/missing-java")
        .output()
        .unwrap()
}

#[test]
fn every_case_matches_the_shared_expectations_without_writing_files() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../spec-corpus/java-target-check/cases.json"
    ))
    .unwrap();
    for case in cases.as_array().unwrap() {
        for ending in ["\n", "\r\n"] {
            let label = format!("{} {ending:?}", case["id"]);
            let (source, spans) = marked(&case["source"].as_str().unwrap().replace('\n', ending));
            let directory = Directory::new();
            fs::write(directory.0.join("main.ubnf"), &source).unwrap();
            let mut sources = HashMap::new();
            for (name, module) in case["modules"].as_object().into_iter().flatten() {
                let (module, spans) = marked(&module.as_str().unwrap().replace('\n', ending));
                fs::write(directory.0.join(name), module).unwrap();
                sources.insert(name.as_str(), spans);
            }
            let before = directory.contents();
            let passed = case["structure"] == "passed";
            let diagnostics: Vec<_> = case["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .map(|expected| {
                    let source = expected[3].as_str();
                    let span = expected[2].as_u64().map(|index| {
                        let spans = source.map_or(&spans, |source| &sources[source]);
                        let (start, end) = spans[index as usize];
                        json!({"start": start, "end": end})
                    });
                    let mut value = json!({"code": expected[0], "severity": "error", "span": span,
                        "subject": expected[1]});
                    if expected[0] == "P-SYNTAX" {
                        value["expectedTokens"] = case["expectedTokens"].clone();
                    }
                    if let Some(source) = source {
                        value["source"] = source.into();
                    }
                    value
                })
                .collect();
            let output = cli(
                &directory.0,
                &["check", "--target", "java", "--grammar", "main.ubnf"],
            );
            assert_eq!(
                json!({"schemaVersion": 1, "target": "java", "portable": passed,
                    "structure": case["structure"], "diagnostics": diagnostics}),
                serde_json::from_slice::<Value>(&output.stdout).unwrap(),
                "{label}"
            );
            assert!(output.stderr.is_empty(), "{label}");
            let code = if passed { 0 } else { 3 };
            assert_eq!(Some(code), output.status.code(), "{label}");
            assert_eq!(before, directory.contents(), "{label}");
        }
    }
}

#[test]
fn target_is_required_once_and_only_java_or_rust() {
    let directory = Directory::new();
    for target in [
        &["cobol"][..],
        &["Java"],
        &[""],
        &["java", "--target", "java"],
    ] {
        let mut args = vec!["check", "--grammar", "absent", "--target"];
        args.extend(target);
        let output = cli(&directory.0, &args);
        assert_eq!(Some(2), output.status.code(), "{target:?}");
        assert!(output.stdout.is_empty(), "{target:?}");
    }
    let absent = ["check", "--target", "java", "--grammar", "absent"];
    assert_eq!(Some(4), cli(&directory.0, &absent).status.code());
}
