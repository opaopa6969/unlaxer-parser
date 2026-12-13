# Engine reuse correctness experiment

[日本語の結論・範囲・再現手順](../../docs/engine-reuse-experiment-ja.md)。

```sh
python3 examples/engine-reuse/run.py
python3 examples/engine-reuse/run.py --ubnfc /path/to/pinned/private/ubnfc
```

The second command requires the clean private checkout at the recorded revision.
Generated private code stays in ignored `target/engine-reuse`; do not publish it.
`driver.rs` and `Driver.java` are the same isolated driver; `run.py` requires identical results (#1059).
Fake-engine fault injections run on a test clock (#1176). The exception is `deadline-before-start`,
whose zero deadline has expired before any request. Under
`ENGINE_REUSE_TEST_CLOCK=<file>`, both drivers read the elapsed milliseconds from that file, and
the fake engines advance it. Process start-up delays on a loaded host therefore cannot move the
deadline into the first request. Without the variable, the drivers use the monotonic clock.
This example does not change an engine default or provide a production facade.
