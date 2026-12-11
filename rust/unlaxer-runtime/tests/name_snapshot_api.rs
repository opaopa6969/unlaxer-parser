//! #854: `unlaxer_runtime::names` validation, binding and context entries against
//! `conformance/name-snapshot-api/cases.tsv`, which Java's `NameSnapshotApiParityTest`
//! measures with `NameSnapshot`.
use std::collections::BTreeMap;
use unlaxer_runtime::names::{self, Kind, Snapshot};
use unlaxer_runtime::{ParseContext, ParseOptions};

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next().unwrap() {
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            '\\' => out.push('\\'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            other => panic!("escape {other}"),
        }
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn names(text: &str) -> BTreeMap<String, Kind> {
    let mut names = BTreeMap::new();
    if text.is_empty() {
        return names;
    }
    for entry in text.split(',') {
        let kind = if entry.starts_with("T:") {
            Kind::Type
        } else {
            Kind::Value
        };
        names.insert(unescape(&entry[2..]), kind);
    }
    names
}

fn snapshots(text: &str) -> Result<Vec<Snapshot>, String> {
    if let Some(count) = text.strip_prefix("many:") {
        return (0..count.parse::<usize>().unwrap())
            .map(|index| Snapshot::new(format!("s{index}"), "1", BTreeMap::new()))
            .collect();
    }
    text.split(';')
        .map(|snapshot| {
            let at = snapshot.find('@').unwrap();
            let equals = snapshot.find('=').unwrap();
            Snapshot::new(
                &snapshot[..at],
                &snapshot[at + 1..equals],
                names(&snapshot[equals + 1..]),
            )
        })
        .collect()
}

fn bindings(text: &str) -> BTreeMap<String, Vec<String>> {
    text.split(';')
        .map(|binding| {
            let (key, values) = binding.split_once('=').unwrap();
            let values = if values.is_empty() {
                vec![]
            } else {
                values.split(',').map(unescape).collect()
            };
            (key.to_owned(), values)
        })
        .collect()
}

fn render_bindings(bindings: &BTreeMap<String, Vec<String>>) -> String {
    bindings
        .iter()
        .map(|(key, values)| format!("{key}={}", values.join(",")))
        .collect::<Vec<_>>()
        .join(";")
}

fn render_snapshot(snapshot: &Snapshot) -> String {
    let names: Vec<String> = snapshot
        .names()
        .iter()
        .map(|(name, kind)| {
            let label = if *kind == Kind::Type { "T:" } else { "V:" };
            format!("{label}{name}")
        })
        .collect();
    format!(
        "{}@{}={}",
        snapshot.id(),
        snapshot.version(),
        names.join(",")
    )
}

fn outcome(result: Result<String, String>) -> String {
    result.unwrap_or_else(|message| format!("!{message}"))
}

#[test]
fn rust_name_snapshot_api_matches_the_java_table() {
    let mut count = 0;
    for row in include_str!("../../../conformance/name-snapshot-api/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let argument = columns[1];
        let actual = outcome(match columns[0] {
            "id" => names::validate_id(&unescape(argument)).map(|()| "ok".to_owned()),
            "prefix" => names::binding_prefix(&unescape(argument)),
            "version" => names::validate_version(&unescape(argument)).map(|()| "ok".to_owned()),
            "name" => names::validate_name(&unescape(argument)).map(|()| "ok".to_owned()),
            "bindings" => snapshots(argument)
                .and_then(|snapshots| names::bindings_of(&snapshots))
                .map(|bindings| escape(&render_bindings(&bindings))),
            "context" => {
                let context =
                    ParseContext::with_bindings("", bindings(argument), ParseOptions::default());
                names::from_context(&context, "a").map(|snapshot| {
                    snapshot.map_or("-".to_owned(), |snapshot| {
                        escape(&render_snapshot(&snapshot))
                    })
                })
            }
            other => panic!("unknown operation {other}"),
        });
        assert_eq!(actual, columns[2], "{row}");
        count += 1;
    }
    assert_eq!(count, 11 * 2 + 10 + 12 + 10 + 10);
}
