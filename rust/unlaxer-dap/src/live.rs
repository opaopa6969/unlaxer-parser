//! Explicit cooperative evaluator session. Structural traversal never enters this module.
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::mpsc,
    time::Duration,
};
use unlaxer_runtime::{source::Snapshot, Span};

/// All positions belong to the original launch source, in Unicode code points.
#[derive(Clone, Debug)]
pub struct Stop {
    pub label: String,
    pub span: Span,
    pub variables: BTreeMap<String, String>,
}
pub enum Tick {
    Running,
    Stopped(Stop),
    Exited,
}
/// Hooks must return in finite time. Errors must leave evaluator state unchanged.
/// `tick` executes one bounded quantum; it is never called while stopped.
/// Scope/AOT integrations supply this interface explicitly; no AST walk simulates execution.
pub trait Evaluator {
    fn capabilities(&self) -> BTreeSet<String> {
        BTreeSet::new()
    }
    fn start(&mut self, source: &str, arguments: &Value) -> Result<Stop, String>;
    fn resume(&mut self, command: &str) -> Result<(), String>;
    fn tick(&mut self) -> Result<Tick, String>;
    fn pause(&mut self) -> Result<Stop, String>;
    fn evaluate(&mut self, _expression: &str) -> Result<String, String> {
        Err("unsupported request".into())
    }
    fn set_variable(&mut self, _name: &str, _value: &str) -> Result<String, String> {
        Err("unsupported request".into())
    }
    fn source(&mut self, _original: &str) -> Result<String, String> {
        Err("unsupported request".into())
    }
    /// Idempotent cleanup; also called on relaunch and transport shutdown.
    fn disconnect(&mut self) {}
}
// Preserve Java's numeric equality for integer-valued JSON numbers (including 1.0),
// while rejecting fractional values, strings and 32-bit overflow before any hook.
fn integer(value: &Value, minimum: u32) -> Option<u32> {
    value
        .as_f64()
        .filter(|number| {
            number.is_finite()
                && *number >= f64::from(minimum)
                && *number <= f64::from(i32::MAX)
                && number.fract() == 0.0
        })
        .map(|number| number as u32)
}
fn number(value: &Value, expected: u32) -> bool {
    integer(value, 0) == Some(expected)
}

/// A single owner serializes requests and execution quanta; stale workers cannot emit events.
pub struct Session<E> {
    evaluator: E,
    capabilities: BTreeSet<String>,
    seq: u64,
    source: Option<Snapshot>,
    program: String,
    pending: bool,
    running: bool,
    closed: bool,
    stop: Option<Stop>,
    arguments: Value,
    breakpoints: BTreeSet<usize>,
    line_base: usize,
    column_base: usize,
    motion: String,
}
impl<E: Evaluator> Session<E> {
    pub fn new(evaluator: E) -> Self {
        let capabilities = evaluator.capabilities();
        Self {
            evaluator,
            capabilities,
            seq: 0,
            source: None,
            program: String::new(),
            pending: false,
            running: false,
            closed: false,
            stop: None,
            arguments: Value::Null,
            breakpoints: BTreeSet::new(),
            line_base: 1,
            column_base: 1,
            motion: "continue".into(),
        }
    }
    fn event(&mut self, name: &str, body: Value) -> Value {
        self.seq += 1;
        json!({"seq":self.seq,"type":"event","event":name,"body":body})
    }
    fn stopped(&mut self, reason: &str) -> Value {
        self.event(
            "stopped",
            json!({"reason":reason,"threadId":1,"allThreadsStopped":true}),
        )
    }
    fn validate_stop(&self, stop: &Stop) -> Result<(), String> {
        let source = self.source.as_ref().ok_or("unavailable request")?;
        if stop.span.start > stop.span.end {
            return Err("invalid evaluator span".into());
        }
        source
            .lsp(stop.span.start)
            .map_err(|_| "invalid evaluator span")?;
        source
            .lsp(stop.span.end)
            .map_err(|_| "invalid evaluator span")?;
        Ok(())
    }
    fn require_stop(&self) -> Result<&Stop, String> {
        self.stop
            .as_ref()
            .filter(|_| !self.running)
            .ok_or("unavailable request".into())
    }
    fn supports(&self, command: &str) -> Result<(), String> {
        if self.capabilities.contains(command) {
            Ok(())
        } else {
            Err("unsupported request".into())
        }
    }
    pub fn request(&mut self, request: &Value) -> Vec<Value> {
        let command = request["command"].as_str().unwrap_or("");
        let args = &request["arguments"];
        let request_seq = integer(&request["seq"], 1).unwrap_or(0);
        let mut events = Vec::new();
        let result: Result<Value, String> = (|| {
            if self.closed || command.is_empty() || request["type"] != "request" || request_seq == 0
            {
                return Err("invalid request".into());
            }
            match command {
                "initialize" => {
                    self.line_base = usize::from(args["linesStartAt1"] != false);
                    self.column_base = usize::from(args["columnsStartAt1"] != false);
                    Ok(json!({"supportsConfigurationDoneRequest":true,
                        "supportsEvaluateForHovers":self.capabilities.contains("evaluate"),
                        "supportsSetVariable":self.capabilities.contains("setVariable")}))
                }
                "launch" => {
                    let program = args["program"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or("invalid program")?;
                    let text =
                        std::fs::read_to_string(program).map_err(|_| "source unavailable")?;
                    self.evaluator.disconnect();
                    if super::normalized_debug_path(program)
                        != super::normalized_debug_path(&self.program)
                    {
                        self.breakpoints.clear();
                    }
                    self.program = program.into();
                    self.source = Some(Snapshot::new(program, 0, text)?);
                    self.arguments = args.clone();
                    self.pending = true;
                    self.running = false;
                    self.stop = None;
                    events.push(self.event("initialized", Value::Null));
                    Ok(Value::Null)
                }
                "configurationDone" => {
                    if !self.pending {
                        return Err("configurationDone requires a new launch".into());
                    }
                    self.pending = false;
                    let stop = self
                        .evaluator
                        .start(&self.source.as_ref().unwrap().text, &self.arguments)?;
                    self.validate_stop(&stop)?;
                    self.stop = Some(stop);
                    if self.arguments["stopOnEntry"] == true {
                        events.push(self.stopped("entry"));
                    } else if self.breakpoints.contains(
                        &(self
                            .source
                            .as_ref()
                            .unwrap()
                            .lsp(self.stop.as_ref().unwrap().span.start)
                            .map_err(str::to_owned)?
                            .line
                            + self.line_base),
                    ) {
                        events.push(self.stopped("breakpoint"));
                    } else {
                        self.evaluator.resume("continue")?;
                        self.motion = "continue".into();
                        self.running = true;
                    }
                    Ok(Value::Null)
                }
                "setBreakpoints" => {
                    let same = !self.program.is_empty()
                        && (args["source"].is_null()
                            || args["source"]["path"]
                                .as_str()
                                .and_then(super::normalized_debug_path)
                                == super::normalized_debug_path(&self.program));
                    let rows = args["breakpoints"]
                        .as_array()
                        .ok_or("invalid breakpoints")?;
                    let mut lines = BTreeSet::new();
                    let mut response = Vec::new();
                    for row in rows {
                        let line =
                            integer(&row["line"], 0).ok_or("invalid breakpoint line")? as usize;
                        if !row["condition"].is_null()
                            || !row["hitCondition"].is_null()
                            || !row["logMessage"].is_null()
                        {
                            return Err("unsupported request".into());
                        }
                        lines.insert(line);
                        response.push(json!({"line":line,"verified":same}));
                    }
                    if same {
                        self.breakpoints = lines;
                    }
                    Ok(json!({"breakpoints":response}))
                }
                "threads" => Ok(json!({"threads":[{"id":1,"name":"main"}]})),
                "stackTrace" => {
                    if !number(&args["threadId"], 1) {
                        return Err("unavailable request".into());
                    }
                    let stop = self.require_stop()?;
                    let source = self.source.as_ref().unwrap();
                    let start = source.lsp(stop.span.start).map_err(str::to_owned)?;
                    let end = source.lsp(stop.span.end).map_err(str::to_owned)?;
                    Ok(
                        json!({"stackFrames":[{"id":0,"name":stop.label,"source":{"path":self.program},
                        "line":start.line+self.line_base,"column":start.character+self.column_base,
                        "endLine":end.line+self.line_base,"endColumn":end.character+self.column_base}]}),
                    )
                }
                "scopes" => {
                    self.require_stop()?;
                    if !number(&args["frameId"], 0) {
                        return Err("unavailable request".into());
                    }
                    Ok(
                        json!({"scopes":[{"name":"Evaluator","variablesReference":1,"expensive":false}]}),
                    )
                }
                "variables" => {
                    let stop = self.require_stop()?;
                    if !number(&args["variablesReference"], 1) {
                        return Err("unavailable request".into());
                    }
                    Ok(
                        json!({"variables":stop.variables.iter().map(|(name,value)| json!({"name":name,"value":value,"variablesReference":0})).collect::<Vec<_>>()}),
                    )
                }
                "continue" | "next" | "stepIn" | "stepOut" => {
                    self.require_stop()?;
                    if !number(&args["threadId"], 1) {
                        return Err("unavailable request".into());
                    }
                    if command != "continue" {
                        self.supports(command)?;
                    }
                    self.evaluator.resume(command)?;
                    self.motion = command.into();
                    self.running = true;
                    events.push(self.event(
                        "continued",
                        json!({"threadId":1,"allThreadsContinued":true}),
                    ));
                    Ok(if command == "continue" {
                        json!({"allThreadsContinued":true})
                    } else {
                        Value::Null
                    })
                }
                "pause" => {
                    self.supports(command)?;
                    if !self.running || !number(&args["threadId"], 1) {
                        return Err("unavailable request".into());
                    }
                    let stop = self.evaluator.pause()?;
                    self.validate_stop(&stop)?;
                    self.stop = Some(stop);
                    self.running = false;
                    events.push(self.stopped("pause"));
                    Ok(Value::Null)
                }
                "evaluate" => {
                    self.supports(command)?;
                    self.require_stop()?;
                    if !args["frameId"].is_null() && !number(&args["frameId"], 0) {
                        return Err("unavailable request".into());
                    }
                    let value = self
                        .evaluator
                        .evaluate(args["expression"].as_str().ok_or("invalid expression")?)?;
                    Ok(json!({"result":value,"variablesReference":0}))
                }
                "setVariable" => {
                    self.supports(command)?;
                    self.require_stop()?;
                    if !number(&args["variablesReference"], 1) {
                        return Err("unavailable request".into());
                    }
                    let name = args["name"].as_str().ok_or("invalid variable")?;
                    let value = self
                        .evaluator
                        .set_variable(name, args["value"].as_str().ok_or("invalid variable")?)?;
                    self.stop
                        .as_mut()
                        .unwrap()
                        .variables
                        .insert(name.into(), value.clone());
                    Ok(json!({"value":value,"variablesReference":0}))
                }
                "source" => {
                    self.supports(command)?;
                    if !number(&args["sourceReference"], 0)
                        || args["source"]["path"]
                            .as_str()
                            .and_then(super::normalized_debug_path)
                            != super::normalized_debug_path(&self.program)
                    {
                        return Err("unavailable request".into());
                    }
                    Ok(
                        json!({"content":self.evaluator.source(&self.source.as_ref().ok_or("unavailable request")?.text)?}),
                    )
                }
                "disconnect" => {
                    self.evaluator.disconnect();
                    self.running = false;
                    self.stop = None;
                    self.closed = true;
                    Ok(Value::Null)
                }
                _ => Err("unsupported request".into()),
            }
        })();
        self.seq += 1;
        let response = match result {
            Ok(body) => {
                json!({"seq":self.seq,"type":"response","request_seq":request_seq,"command":command,"success":true,"body":body})
            }
            Err(message) => {
                json!({"seq":self.seq,"type":"response","request_seq":request_seq,"command":command,"success":false,"message":message})
            }
        };
        // Assign wire sequence numbers after ordering response before events.
        let mut output = vec![response];
        output.extend(events);
        let first = self.seq - output.len() as u64 + 1;
        for (index, value) in output.iter_mut().enumerate() {
            value["seq"] = json!(first + index as u64);
        }
        output
    }
    pub fn tick(&mut self) -> Vec<Value> {
        if !self.running {
            return vec![];
        }
        let result = self.evaluator.tick().and_then(|tick| {
            if let Tick::Stopped(ref stop) = tick {
                self.validate_stop(stop)?;
            }
            Ok(tick)
        });
        match result {
            Ok(Tick::Running) => vec![],
            Ok(Tick::Stopped(stop)) => {
                let line = self
                    .source
                    .as_ref()
                    .unwrap()
                    .lsp(stop.span.start)
                    .unwrap()
                    .line
                    + self.line_base;
                if self.motion == "continue" && !self.breakpoints.contains(&line) {
                    if let Err(message) = self.evaluator.resume("continue") {
                        self.running = false;
                        self.stop = None;
                        self.evaluator.disconnect();
                        return vec![
                            self.event("output", json!({"category":"stderr","output":message})),
                            self.event("terminated", Value::Null),
                            self.event("exited", json!({"exitCode":1})),
                        ];
                    }
                    return vec![];
                }
                self.stop = Some(stop);
                self.running = false;
                vec![self.stopped(if self.breakpoints.contains(&line) {
                    "breakpoint"
                } else {
                    "step"
                })]
            }
            Ok(Tick::Exited) => {
                self.running = false;
                self.stop = None;
                vec![
                    self.event("terminated", Value::Null),
                    self.event("exited", json!({"exitCode":0})),
                ]
            }
            Err(message) => {
                self.running = false;
                self.stop = None;
                self.evaluator.disconnect();
                vec![
                    self.event("output", json!({"category":"stderr","output":message})),
                    self.event("terminated", Value::Null),
                    self.event("exited", json!({"exitCode":1})),
                ]
            }
        }
    }
    pub fn serve_stdio(mut self) -> io::Result<()> {
        let (send, receive) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                match unlaxer_protocol::read_frame(&mut input) {
                    Ok(Some(bytes)) => {
                        if send
                            .send(serde_json::from_slice::<Value>(&bytes).map_err(io::Error::other))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let _ = send.send(Err(error));
                        break;
                    }
                }
            }
        });
        let result = (|| -> io::Result<()> {
            let mut output = io::stdout().lock();
            while !self.closed {
                let messages = match receive.recv_timeout(Duration::from_millis(1)) {
                    Ok(message) => self.request(&message?),
                    Err(mpsc::RecvTimeoutError::Timeout) => self.tick(),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                for message in messages {
                    unlaxer_protocol::write_frame(&mut output, &serde_json::to_vec(&message)?)?;
                }
            }
            Ok(())
        })();
        self.evaluator.disconnect();
        result
    }
}
