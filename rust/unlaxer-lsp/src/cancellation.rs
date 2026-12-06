use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};

type Pending = Arc<Mutex<HashMap<String, (Arc<AtomicBool>, bool)>>>;

impl<B: Backend> Server<B> {
    /// Receive cancellation concurrently, retaining ordered execution of all other traffic.
    /// The backend stays on the caller's thread and need not implement Send.
    pub fn serve_cancellable<R: BufRead + Send + 'static, W: Write>(
        &mut self,
        mut input: R,
        output: &mut W,
    ) -> io::Result<()> {
        let pending: Pending = Arc::default();
        let reader_pending = pending.clone();
        let (send, receive) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let result = (|| -> io::Result<()> {
                while let Some(bytes) = read_frame(&mut input)? {
                    let message = serde_json::from_slice::<Value>(&bytes);
                    let mut token = None;
                    let mut exit = false;
                    if let Ok(message) = &message {
                        if message["jsonrpc"] == "2.0"
                            && message["method"] == "$/cancelRequest"
                            && message.get("id").is_none()
                        {
                            let key = message["params"]["id"].to_string();
                            if let Some((flag, _)) = reader_pending.lock().unwrap().get(&key) {
                                flag.store(true, Ordering::Release);
                            }
                            continue;
                        }
                        if let Some(id) = message
                            .get("id")
                            .filter(|id| id.is_string() || id.is_i64() || id.is_u64())
                        {
                            let flag = Arc::new(AtomicBool::new(false));
                            reader_pending.lock().unwrap().insert(
                                id.to_string(),
                                (
                                    flag.clone(),
                                    !matches!(
                                        message["method"].as_str(),
                                        Some("initialize" | "shutdown" | "unlaxer/configure")
                                    ),
                                ),
                            );
                            token = Some((id.clone(), flag));
                        }
                        exit = message["jsonrpc"] == "2.0"
                            && message["method"] == "exit"
                            && message.get("id").is_none();
                    }
                    if send.send(Ok((message, token))).is_err() || exit {
                        break;
                    }
                }
                Ok(())
            })();
            for (flag, cleanup) in reader_pending.lock().unwrap().values() {
                if *cleanup {
                    flag.store(true, Ordering::Release);
                }
            }
            if let Err(error) = result {
                let _ = send.send(Err(error));
            }
        });
        for received in receive {
            let (message, token) = received?;
            let mut responses = match message {
                Ok(message) => match &token {
                    Some((id, flag)) if flag.load(Ordering::Acquire) => {
                        vec![failure(id.clone(), -32800, "Request cancelled")]
                    }
                    Some((_, flag)) => {
                        unlaxer_runtime::cancellation::with_token(flag.clone(), || {
                            self.handle(message)
                        })
                    }
                    None => self.handle(message),
                },
                Err(_) => vec![failure(Value::Null, -32700, "Parse error")],
            };
            if let Some((id, flag)) = token {
                // Completion and cancellation have one linearization point; late cancels are ignored.
                let mut requests = pending.lock().unwrap();
                requests.remove(&id.to_string());
                if flag.load(Ordering::Acquire) {
                    responses = vec![failure(id, -32800, "Request cancelled")];
                    self.invalidate_parse_cache();
                }
            }
            for response in responses {
                write_frame(output, &response)?;
            }
            if self.exited {
                break;
            }
        }
        reader
            .join()
            .map_err(|_| io::Error::other("LSP reader panicked"))?;
        pending.lock().unwrap().clear();
        output.flush()
    }
}
