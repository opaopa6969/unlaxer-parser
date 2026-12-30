//! Native side of `spec-corpus/text-capture-spans/corpus.json` (#1216); the Java side is
//! `TextCaptureSpanConformanceTest`. The generated `mapper::map_with_source_map` gives the
//! original code-point span of each plain text capture, the same as Java
//! `parseWithSourceMap(source).sourceSpanOf(text)`.
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec-corpus/text-capture-spans")
}

fn rustc(args: &[&str]) {
    let output = Command::new("rustc").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn generated_mapper_returns_the_corpus_spans() {
    let dir = corpus_dir();
    let corpus: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("corpus.json")).unwrap()).unwrap();
    let probe = fs::read_to_string(dir.join("probe.rs")).unwrap();
    let temp = Temp(std::env::temp_dir().join(format!(
        "unlaxer-text-capture-spans-{}",
        std::process::id()
    )));
    fs::create_dir_all(&temp.0).unwrap();
    let runtime = temp.0.join("libunlaxer_runtime.rlib");
    let runtime_source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../unlaxer-runtime/src/lib.rs");
    rustc(&[
        "--edition=2021",
        "--crate-type=rlib",
        "--crate-name=unlaxer_runtime",
        runtime_source.to_str().unwrap(),
        "-o",
        runtime.to_str().unwrap(),
    ]);
    let (mut expected, mut actual) = (serde_json::Map::new(), serde_json::Map::new());
    for fixture in corpus["fixtures"].as_array().unwrap() {
        let name = fixture["name"].as_str().unwrap();
        let project = temp.0.join(name);
        let generated = project.join("generated");
        fs::create_dir_all(&generated).unwrap();
        for file in unlaxer_generator::generate(fixture["grammar"].as_str().unwrap()).unwrap() {
            fs::write(generated.join(file.relative_path), file.content).unwrap();
        }
        let main = project.join("main.rs");
        fs::write(
            &main,
            probe.replace("__WALK__", fixture["rustWalk"].as_str().unwrap()),
        )
        .unwrap();
        let binary = project.join("probe");
        rustc(&[
            "--edition=2021",
            "-Awarnings",
            "--extern",
            &format!("unlaxer_runtime={}", runtime.display()),
            main.to_str().unwrap(),
            "-o",
            binary.to_str().unwrap(),
        ]);
        for case in fixture["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let output = Command::new(&binary)
                .arg(case["input"].as_str().unwrap())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{name}/{id}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let label = format!("{name}/{id}");
            expected.insert(label.clone(), case["spans"].clone());
            actual.insert(label, serde_json::from_slice(&output.stdout).unwrap());
        }
    }
    assert!(actual.len() >= 5, "cases={}", actual.len());
    // All cases at once, so a difference shows every observed span.
    assert_eq!(
        Value::Object(expected),
        Value::Object(actual.clone()),
        "observed: {}",
        Value::Object(actual)
    );
}
