//! #854: hand-built recovery against `conformance/recovery-handwritten/cases.tsv`, which
//! Java's `HandwrittenRecoveryParityTest` measures with every public `SyncPointRecoveryParser`
//! constructor, `withMessage` and each mode. Rust builds the same parser with
//! `Expr::recover(mode, tokens, message)`; Java's default message is spelled out, and a token
//! set that Java's constructor rejects (an empty or duplicate token) makes the Rust parse fail
//! without a recovery.
use unlaxer_runtime::{Expr, ParseContext, RecoveryMode};

const DEFAULT_MESSAGE: &str = "syntax error: skipped to sync point";

fn unescape(text: &str) -> String {
    text.replace("\\r", "\r").replace("\\n", "\n")
}

fn leak(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

fn tokens(text: &str) -> Vec<&'static str> {
    if text == "-" {
        return vec![];
    }
    text.split(',').map(leak).collect()
}

fn build(constructor: &str, tokens: Vec<&'static str>) -> Expr {
    let child = Expr::literal("ok");
    match constructor {
        "default" | "named" | "sync" => child.recover(RecoveryMode::Sync, tokens, DEFAULT_MESSAGE),
        "before_sync" => child.recover(RecoveryMode::BeforeSync, tokens, DEFAULT_MESSAGE),
        "skip" => child.recover(RecoveryMode::Skip, tokens, DEFAULT_MESSAGE),
        "message" => child.recover(RecoveryMode::Sync, tokens, "custom"),
        "chain" => Expr::sequence([
            child.recover(RecoveryMode::Sync, tokens, DEFAULT_MESSAGE),
            Expr::literal("tail"),
        ]),
        other => panic!("unknown constructor {other}"),
    }
}

#[test]
fn rust_recovery_matches_the_handwritten_java_table() {
    let mut rows = 0;
    for row in include_str!("../../../conformance/recovery-handwritten/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let expression = build(columns[0], tokens(columns[1]));
        let input = unescape(columns[2]);
        let mut context = ParseContext::new(&input);
        let result = context.parse(&expression);
        let recoveries: Vec<String> = context
            .recoveries()
            .iter()
            .map(|recovery| {
                format!(
                    "{}:{}:{}",
                    recovery.span.start, recovery.span.end, recovery.message
                )
            })
            .collect();
        let recoveries = if recoveries.is_empty() {
            "-".to_owned()
        } else {
            recoveries.join(",")
        };
        if columns[3] == "invalid" {
            assert!(result.is_err(), "{row}");
            assert_eq!(recoveries, "-", "{row}");
        } else {
            let outcome = match result {
                Ok(_) => format!("{}:{}", context.position(), context.matched_position()),
                Err(_) => "x".to_owned(),
            };
            assert_eq!([outcome, recoveries], [columns[3], columns[4]], "{row}");
        }
        rows += 1;
    }
    assert_eq!(rows, 7 * 5 * 9);
}
