//! #854: `unlaxer_runtime::incremental` against `conformance/incremental-api/cases.tsv`, which
//! Java's `IncrementalApiParityTest` measures with `SnapshotParseCache` and
//! `IncrementalParseCache`.
use unlaxer_runtime::incremental::{IncrementalParseCache, Revisions, SnapshotParseCache};
use unlaxer_runtime::source::Snapshot;

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next().unwrap() {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            '\\' => out.push('\\'),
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

fn snapshot(field: &[&str]) -> Snapshot {
    Snapshot::new(field[1], field[2].parse().unwrap(), unescape(field[3])).unwrap()
}

fn revisions(grammar: &str) -> Revisions {
    Revisions {
        grammar: grammar.to_owned(),
        profile: "p".to_owned(),
        state: "s".to_owned(),
    }
}

fn run(kind: &str, max_entries: usize, max_units: usize, script: &str) -> String {
    let mut snapshots = SnapshotParseCache::<String>::new(max_entries, max_units);
    let mut chunks = IncrementalParseCache::<String>::new(max_entries, max_units);
    let mut answers = vec![];
    for operation in script.split('|') {
        let field: Vec<&str> = operation.split(',').collect();
        if kind == "snapshot" {
            let answer = match field[0] {
                "p" => {
                    snapshots.put(
                        &snapshot(&field),
                        &revisions(field[4]),
                        &field[3].to_owned(),
                    );
                    "put"
                }
                "g" => match snapshots.get(&snapshot(&field), &revisions(field[4])) {
                    Some(_) => "hit",
                    None => "miss",
                },
                "i" => {
                    snapshots.invalidate(field[1]);
                    "invalidated"
                }
                "all" => {
                    snapshots.invalidate_all();
                    "invalidated"
                }
                "clear" => {
                    snapshots.clear();
                    "cleared"
                }
                other => panic!("operation {other}"),
            };
            let stats = snapshots.stats();
            answers.push(format!(
                "{answer}/{}/{}/{}/{}",
                stats.entries, stats.source_utf16_units, stats.hits, stats.misses
            ));
        } else {
            let answer = match field[0] {
                "p" => {
                    chunks.put(&unescape(field[1]), None, field[2].parse().unwrap());
                    "put".to_owned()
                }
                "g" => {
                    let hits = chunks.stats().hits;
                    chunks.get_cached(&unescape(field[1]));
                    if chunks.stats().hits > hits {
                        "hit"
                    } else {
                        "miss"
                    }
                    .to_owned()
                }
                "has" => chunks.is_cached(&unescape(field[1])).to_string(),
                "clear" => {
                    chunks.clear();
                    "cleared".to_owned()
                }
                other => panic!("operation {other}"),
            };
            let stats = chunks.stats();
            answers.push(format!(
                "{answer}/{}/{}/{}/{}",
                stats.entries,
                chunks.size(),
                stats.hits,
                stats.misses
            ));
        }
    }
    answers.join(" ")
}

#[test]
fn rust_incremental_api_matches_the_java_table() {
    let mut rows = 0;
    for row in include_str!("../../../conformance/incremental-api/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        if columns[0] == "split" {
            let source = unescape(columns[3]);
            let delimiters: Vec<String> = if columns[4] == "-" {
                vec![]
            } else {
                unescape(columns[4]).chars().map(String::from).collect()
            };
            let delimiters: Vec<&str> = delimiters.iter().map(String::as_str).collect();
            let parts: Vec<String> =
                IncrementalParseCache::<String>::split_into_chunks(&source, &delimiters)
                    .iter()
                    .map(|chunk| escape(chunk))
                    .collect();
            let actual = if parts.is_empty() {
                "-".to_owned()
            } else {
                parts.join("¦")
            };
            assert_eq!(actual, columns[5], "{row}");
        } else {
            let actual = run(
                columns[0],
                columns[1].parse().unwrap(),
                columns[2].parse().unwrap(),
                columns[3],
            );
            assert_eq!(actual, columns[4], "{row}");
        }
        rows += 1;
    }
    assert_eq!(rows, 9 + 12);
}
