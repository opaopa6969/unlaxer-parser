//! MCP service over stdio and loopback HTTP: grammar analysis of text in the request.
//!
//! No request reads a file, resolves an import or starts a process. Only `generate` writes, and
//! only when the operator named an output root at startup: a new directory directly under that
//! root (#1117). See `docs/aot-and-services.md`; Java's `org.unlaxer.dsl.AnalysisService` answers
//! the same.
use crate::forest::{self, Limits, Outcome};
use crate::portability::{self, Target};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Longest accepted message, in bytes.
pub const MESSAGE_LIMIT: usize = 1 << 20;
const HEADER_LIMIT: usize = 16 << 10;
const CONNECTIONS: usize = 16;
const STACK: usize = 16 << 20;
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// Skills that volta reads as resources; the text is shared with Java.
const SKILLS: [(&str, &str); 2] = [
    (
        "build_dsl_with_unlaxer",
        include_str!(
            "../../../unlaxer-dsl/src/main/resources/service-skills/build_dsl_with_unlaxer.md"
        ),
    ),
    (
        "write_ubnf_grammar",
        include_str!(
            "../../../unlaxer-dsl/src/main/resources/service-skills/write_ubnf_grammar.md"
        ),
    ),
];

/// The response to one JSON-RPC message, or `None` for a notification.
pub fn respond(message: &[u8]) -> Option<String> {
    respond_with(message, None)
}

/// As [`respond`]; `root`, when given, enables `generate` under it.
pub fn respond_with(message: &[u8], root: Option<&Path>) -> Option<String> {
    let Ok(request) = serde_json::from_slice::<Value>(message) else {
        return Some(failure(Value::Null, -32700, "Parse error"));
    };
    let id = request.get("id").cloned();
    let reply_to = match &id {
        Some(Value::String(_)) => id.clone(),
        Some(Value::Number(number)) if number.is_i64() => id.clone(),
        Some(_) => Some(Value::Null),
        None => None,
    };
    let invalid_id = id.is_some() && reply_to == Some(Value::Null);
    let method = request.get("method").and_then(Value::as_str);
    let version = request.get("jsonrpc").and_then(Value::as_str);
    let (Some(method), Some("2.0"), false) = (method, version, invalid_id) else {
        let id = reply_to.unwrap_or(Value::Null);
        return Some(failure(id, -32600, "Invalid Request"));
    };
    let id = reply_to?;
    let params = request.get("params").cloned().unwrap_or(json!({}));
    let result = match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools(root) })),
        "tools/call" => call(&params, root),
        "resources/list" => Ok(resources(root)),
        "resources/read" => read(&params, root),
        _ => Err((-32601, "Method not found".to_owned())),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
        Err((code, message)) => failure(id, code, &message),
    })
}

fn failure(id: Value, code: i32, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

fn initialize(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    let version = VERSIONS
        .into_iter()
        .find(|version| Some(*version) == requested)
        .unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}, "resources": {}},
        "serverInfo": {"name": "unlaxer", "version": "1"}
    })
}

fn tools(root: Option<&Path>) -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    let read_only = json!({"readOnlyHint": true, "openWorldHint": false});
    let mut tools = json!([
        {
            "name": "check",
            "description": "Report whether a UBNF grammar can be generated for Java or Rust.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "grammar": text("UBNF source text"),
                    "target": {"type": "string", "enum": ["java", "rust"]}
                },
                "required": ["grammar", "target"],
                "additionalProperties": false
            },
            "annotations": read_only
        },
        {
            "name": "forest",
            "description": "List every parse tree of an input, reading a UBNF grammar as context-free.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "grammar": text("UBNF source text"),
                    "input": text("Text to parse"),
                    "entry": text("Start rule; the @root rule by default")
                },
                "required": ["grammar", "input"],
                "additionalProperties": false
            },
            "annotations": read_only
        }
    ]);
    if root.is_some() {
        tools.as_array_mut().unwrap().push(json!({
            "name": "generate",
            "description": "Generate a Rust parser module from a UBNF grammar into a new directory under the server's output root.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "grammar": text("UBNF source text"),
                    "output": {
                        "type": "string",
                        "description": "Name of a new directory under the server's output root",
                        "pattern": "^[A-Za-z0-9_-]{1,64}$"
                    }
                },
                "required": ["grammar", "output"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            }
        }));
    }
    tools
}

fn valid_output(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Checks, generates in memory, then writes a new directory; nothing is written unless all succeed so far.
fn generate(grammar: &str, root: &Path, output: &str) -> Result<Value, (i32, String)> {
    let report = portability::check_for(grammar, Target::Rust);
    if !report.portable {
        let check: Value = serde_json::from_str(&report.to_json_for(Target::Rust))
            .map_err(|_| (-32603, "Internal error".to_owned()))?;
        return Ok(json!({"schemaVersion": 1, "status": "rejected", "check": check}));
    }
    let failed = json!({"schemaVersion": 1, "status": "failed"});
    match unlaxer_ubnf::parse(grammar) {
        // Imports name files, and a request must not read any.
        Ok(file) if file.grammars.iter().any(|g| !g.imports.is_empty()) => {
            return Ok(json!({"schemaVersion": 1, "status": "unsupported", "subject": "imports"}));
        }
        Ok(_) => {}
        Err(_) => return Ok(failed),
    }
    let Ok(files) = crate::generate(grammar) else {
        return Ok(failed);
    };
    // Java cannot encode unpaired surrogates as UTF-8 either.
    if files.iter().any(|file| file.content_utf16.is_some()) {
        return Ok(failed);
    }
    let directory = root.join(output);
    match fs::create_dir(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Ok(json!({"schemaVersion": 1, "status": "exists", "output": output}));
        }
        Err(_) => return Err((-32603, "Internal error".to_owned())),
    }
    let internal = |_| (-32603, "Internal error".to_owned());
    let mut names = vec![];
    for file in &files {
        let relative = PathBuf::from(&file.relative_path);
        if !relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        {
            return Err((-32603, "Internal error".to_owned()));
        }
        let destination = directory.join(&relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(internal)?;
        }
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .and_then(|mut handle| handle.write_all(file.content.as_bytes()))
            .map_err(internal)?;
        names.push(file.relative_path.clone());
    }
    names.sort_unstable();
    Ok(json!({"schemaVersion": 1, "status": "generated", "output": output, "files": names}))
}

fn skills(root: Option<&Path>) -> impl Iterator<Item = (&'static str, &'static str)> {
    let all = root.is_some();
    SKILLS
        .into_iter()
        .filter(move |(name, _)| all || *name == "write_ubnf_grammar")
}

/// The `description` line of a skill's front matter.
fn description(text: &str) -> &str {
    text.lines()
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap_or("")
}

fn resources(root: Option<&Path>) -> Value {
    let resources: Vec<Value> = skills(root)
        .map(|(name, text)| {
            json!({
                "uri": format!("skill://{name}"),
                "name": name,
                "description": description(text),
                "mimeType": "text/markdown"
            })
        })
        .collect();
    json!({ "resources": resources })
}

fn read(params: &Value, root: Option<&Path>) -> Result<Value, (i32, String)> {
    let Some(uri) = params.get("uri").and_then(Value::as_str) else {
        return Err((-32602, "Invalid argument: uri".to_owned()));
    };
    let name = uri.strip_prefix("skill://").unwrap_or("");
    let Some((_, text)) = skills(root).find(|(known, _)| *known == name) else {
        return Err((-32002, format!("Resource not found: {uri}")));
    };
    Ok(json!({"contents": [{"uri": uri, "mimeType": "text/markdown", "text": text}]}))
}

fn call(params: &Value, root: Option<&Path>) -> Result<Value, (i32, String)> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let allowed: &[&str] = match (name, root) {
        ("check", _) => &["grammar", "target"],
        ("forest", _) => &["grammar", "input", "entry"],
        ("generate", Some(_)) => &["grammar", "output"],
        _ => return Err((-32602, format!("Unknown tool: {name}"))),
    };
    let invalid = |name: &str| (-32602, format!("Invalid argument: {name}"));
    let empty = serde_json::Map::new();
    let arguments = match params.get("arguments") {
        None => &empty,
        Some(Value::Object(arguments)) => arguments,
        Some(_) => return Err(invalid("arguments")),
    };
    // Report the first bad name in sorted order, so that both languages name the same one.
    let mut names: Vec<&str> = arguments.keys().map(String::as_str).collect();
    names.sort_unstable();
    for name in names {
        if !allowed.contains(&name) || !arguments[name].is_string() {
            return Err(invalid(name));
        }
    }
    let get = |name: &str| arguments.get(name).and_then(Value::as_str);
    let grammar = get("grammar").ok_or_else(|| invalid("grammar"))?;
    let text = if name == "check" {
        let target = match get("target") {
            Some("java") => Target::Java,
            Some("rust") => Target::Rust,
            _ => return Err(invalid("target")),
        };
        portability::check_for(grammar, target).to_json_for(target)
    } else if let (Some(root), "generate") = (root, name) {
        let output = get("output").ok_or_else(|| invalid("output"))?;
        if !valid_output(output) {
            return Err(invalid("output"));
        }
        generate(grammar, root, output)?.to_string()
    } else {
        let input = get("input").ok_or_else(|| invalid("input"))?;
        let outcome = match unlaxer_ubnf::parse(grammar) {
            // Imports name files, and a request must not read any.
            Ok(file) if file.grammars.iter().any(|g| !g.imports.is_empty()) => {
                Outcome::Unsupported("imports".into())
            }
            Ok(file) => forest::parse(&file, get("entry"), input, Limits::default()),
            Err(_) => Outcome::InvalidGrammar,
        };
        outcome.to_json()
    };
    Ok(json!({"content": [{"type": "text", "text": text}], "isError": false}))
}

/// One message per line until the end of input. `root`, when given, enables `generate` under it.
pub fn stdio(root: Option<PathBuf>) -> io::Result<()> {
    let worker = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || messages(root.as_deref()))?;
    worker
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("service failed")))
}

fn messages(root: Option<&Path>) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut line = vec![];
        let read = (&mut input)
            .take(MESSAGE_LIMIT as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        let response = if line.len() > MESSAGE_LIMIT && line.last() != Some(&b'\n') {
            input.skip_until(b'\n')?;
            Some(failure(Value::Null, -32600, "Message too large"))
        } else if line.trim_ascii().is_empty() {
            None
        } else {
            respond_with(&line, root)
        };
        if let Some(response) = response {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
}

/// Serves until the process ends. Binds loopback only; port 0 picks a free port.
pub fn http(port: u16, root: Option<PathBuf>) -> io::Result<()> {
    let root = Arc::new(root);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    println!("http://{}", listener.local_addr()?);
    io::stdout().flush()?;
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if open.load(Ordering::SeqCst) >= CONNECTIONS {
            let _ = reply(&stream, 503, "");
            continue;
        }
        open.fetch_add(1, Ordering::SeqCst);
        let done = open.clone();
        let root = root.clone();
        let spawned = std::thread::Builder::new()
            .stack_size(STACK)
            .spawn(move || {
                let _ = serve(&stream, (*root).as_deref());
                done.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
    Ok(())
}

fn serve(stream: &TcpStream, root: Option<&Path>) -> io::Result<()> {
    let wait = Some(Duration::from_secs(10));
    stream.set_read_timeout(wait)?;
    stream.set_write_timeout(wait)?;
    let mut input = BufReader::new(stream);
    let (status, body) = match read_request(&mut input)? {
        Err(status) => (status, String::new()),
        Ok(request) => answer(&request, root),
    };
    reply(stream, status, &body)?;
    // Let the peer read the reply before unread input resets the connection.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = io::copy(&mut input.take(2 * MESSAGE_LIMIT as u64), &mut io::sink());
    Ok(())
}

struct Request {
    method: String,
    path: String,
    origin: Option<String>,
    body: Vec<u8>,
}

/// `Err` is the HTTP status that rejects a request before its body is read.
fn read_request(input: &mut impl BufRead) -> io::Result<Result<Request, u16>> {
    let mut head = input.take(HEADER_LIMIT as u64);
    let mut lines = vec![];
    loop {
        let mut line = String::new();
        if head.read_line(&mut line)? == 0 {
            return Ok(Err(400));
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        lines.push(line.to_owned());
    }
    let mut start = lines.first().map_or("", String::as_str).split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0")) =
        (start.next(), start.next(), start.next())
    else {
        return Ok(Err(400));
    };
    let mut origin = None;
    let mut length = None;
    for line in &lines[1..] {
        let Some((name, value)) = line.split_once(':') else {
            return Ok(Err(400));
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "origin" => origin = Some(value.to_owned()),
            "transfer-encoding" => return Ok(Err(411)),
            "content-length" => match value.parse::<usize>() {
                Ok(value) if length.is_none_or(|known| known == value) => length = Some(value),
                _ => return Ok(Err(400)),
            },
            _ => {}
        }
    }
    let length = length.unwrap_or(0);
    if length > MESSAGE_LIMIT {
        return Ok(Err(413));
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(Ok(Request {
        method: method.into(),
        path: target.split('?').next().unwrap_or("").into(),
        origin,
        body,
    }))
}

fn answer(request: &Request, root: Option<&Path>) -> (u16, String) {
    // A web page on another site must not reach a loopback service through the browser.
    if request
        .origin
        .as_deref()
        .is_some_and(|origin| !local(origin))
    {
        return (403, String::new());
    }
    match (request.path.as_str(), request.method.as_str()) {
        ("/healthz", "GET") => (200, json!({"name": "unlaxer", "ok": true}).to_string()),
        ("/mcp", "POST") => match respond_with(&request.body, root) {
            Some(response) => (200, response),
            None => (202, String::new()),
        },
        ("/healthz" | "/mcp", _) => (405, String::new()),
        _ => (404, String::new()),
    }
}

fn local(origin: &str) -> bool {
    ["http://127.0.0.1", "http://localhost"].iter().any(|host| {
        origin.strip_prefix(host).is_some_and(|rest| {
            rest.is_empty()
                || rest.strip_prefix(':').is_some_and(|port| {
                    !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
                })
        })
    })
}

fn reply(mut stream: &TcpStream, status: u16, body: &str) -> io::Result<()> {
    let content = if body.is_empty() {
        ""
    } else {
        "Content-Type: application/json\r\n"
    };
    write!(
        stream,
        "HTTP/1.1 {status} unlaxer\r\n{content}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}
