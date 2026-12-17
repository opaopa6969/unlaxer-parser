//! `unlaxer serve` arguments and `--bind` (#1117), from the corpus Java's
//! `AnalysisServiceConformanceTest` also runs: `spec-corpus/analysis-service/arguments.json`.
use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv6Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Scratch(PathBuf);
impl Scratch {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("unlaxer-serve-test-{}-{test}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("directory")).unwrap();
        fs::write(path.join("file"), "").unwrap();
        Self(path)
    }
    fn arguments(&self, case: &Value) -> Vec<String> {
        let places = [
            ("missing", "missing"),
            ("file", "file"),
            ("directory", "directory"),
        ];
        case["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|argument| {
                places.iter().fold(
                    argument.as_str().unwrap().to_owned(),
                    |text, (name, path)| {
                        let path = self.0.join(path);
                        text.replace(&format!("{{{name}}}"), path.to_str().unwrap())
                    },
                )
            })
            .collect()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Stops the server this test started, even when an assertion fails.
struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn corpus() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../spec-corpus/analysis-service/arguments.json"
    );
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn refused_arguments_exit_with_the_shared_message() {
    let scratch = Scratch::new("refused");
    for case in corpus()["refused"].as_array().unwrap() {
        let arguments = scratch.arguments(case);
        let output = Command::new(env!("CARGO_BIN_EXE_unlaxer"))
            .arg("serve")
            .args(&arguments)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let label = format!("{arguments:?}");
        assert_eq!(
            output.status.code(),
            case["exit"].as_i64().map(|code| code as i32),
            "{label}"
        );
        assert!(output.stdout.is_empty(), "{label}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        let expected = |key: &str| {
            case[key]
                .as_str()
                .map(|text| scratch.arguments(&serde_json::json!({"arguments": [text]}))[0].clone())
        };
        match (expected("stderr"), expected("stderrPrefix")) {
            (Some(exact), None) => assert_eq!(stderr, exact, "{label}"),
            (None, Some(prefix)) => assert!(stderr.starts_with(&prefix), "{label}: {stderr}"),
            _ => panic!("{label}: needs stderr or stderrPrefix"),
        }
    }
}

#[test]
fn started_servers_print_the_bound_url_and_answer_there() {
    let scratch = Scratch::new("started");
    let ipv6 = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok();
    if !ipv6 {
        println!("[assumption] no IPv6 loopback; the ipv6 entries are skipped");
    }
    for case in corpus()["started"].as_array().unwrap() {
        if case["ipv6"].as_bool() == Some(true) && !ipv6 {
            continue;
        }
        let arguments = scratch.arguments(case);
        let label = format!("{arguments:?}");
        let mut server = Server(
            Command::new(env!("CARGO_BIN_EXE_unlaxer"))
                .arg("serve")
                .args(&arguments)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut url = String::new();
        BufReader::new(server.0.stdout.take().unwrap())
            .read_line(&mut url)
            .unwrap();
        let port = url
            .trim_end()
            .strip_prefix(case["url"].as_str().unwrap())
            .unwrap_or_else(|| panic!("{label}: {url}"));
        assert!(
            port.parse::<u16>().is_ok_and(|port| port > 0),
            "{label}: {url}"
        );
        let at = format!("{}:{port}", case["reach"].as_str().unwrap());
        let (status, body) = exchange(&at, "GET /healthz", "");
        assert_eq!(
            (status, body.as_str()),
            (200, r#"{"name":"unlaxer","ok":true}"#),
            "{label}"
        );
        let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        let (status, body) = exchange(&at, "POST /mcp", list);
        assert_eq!(status, 200, "{label}");
        let answer: Value = serde_json::from_str(&body).unwrap();
        let names: Vec<_> = answer["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].clone())
            .collect();
        assert_eq!(&Value::Array(names), &case["tools"], "{label}");
        if let (Some(other), true) = (case["unreachable"].as_str(), ipv6) {
            let other = format!("{other}:{port}");
            assert!(
                TcpStream::connect(&other).is_err(),
                "{label}: answered at {other}"
            );
        }
    }
}

/// One HTTP/1.1 request; the status and the body.
fn exchange(at: &str, request: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(at).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "{request} HTTP/1.1\r\nHost: {at}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    (head[9..12].parse().unwrap(), body.to_owned())
}
