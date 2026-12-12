//! The `--select` rows of the shared parse-forest corpus, checked through the Rust library.
//! `ParseForestConformanceTest` compares both CLIs byte for byte with the same expectations.
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use unlaxer_generator::forest::{self, Limits, Outcome};
use unlaxer_generator::forest_select::{self, Field, Selection, TypedValue, Value as Typed};

#[test]
fn shared_corpus_selects_the_hand_written_trees() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spec-corpus/parse-forest");
    let corpus: Value =
        serde_json::from_str(&fs::read_to_string(root.join("cases.json")).unwrap()).unwrap();
    let mut checked = 0;
    for case in corpus.as_array().unwrap() {
        let options: Vec<&str> = case["options"]
            .as_array()
            .map(|options| options.iter().map(|o| o.as_str().unwrap()).collect())
            .unwrap_or_default();
        if !options.contains(&"--select") {
            continue;
        }
        let mut limits = Limits::default();
        let mut prefer = vec![];
        let mut rest = options.iter().filter(|option| **option != "--select");
        while let Some(&name) = rest.next() {
            let value = *rest.next().unwrap();
            match name {
                "--prefer" => {
                    let (rule, choice) = value.split_once('=').unwrap();
                    prefer.push((rule.to_owned(), choice.parse().unwrap()));
                }
                "--max-alternatives" => limits.alternatives = value.parse().unwrap(),
                other => panic!("{other}"),
            }
        }
        let grammar = root.join(format!("{}.ubnf", case["grammar"].as_str().unwrap()));
        let file = unlaxer_generator::modules::load(&grammar).unwrap();
        let input = case["input"].as_str().unwrap();
        let outcome = forest::parse(&file, case["entry"].as_str(), input, limits);
        let actual = match (&outcome, forest_select::rules(&file, &prefer)) {
            (Outcome::Unsupported(_) | Outcome::InvalidGrammar, _) => outcome.to_json(),
            (_, Err(subject)) => Outcome::Unsupported(subject).to_json(),
            _ => outcome.to_json(),
        };
        let actual: Value = serde_json::from_str(&actual).unwrap();
        assert_eq!(case["status"], actual["status"], "{case}");
        for key in ["derivations", "furthest", "subject"] {
            if case.get(key).is_some() {
                assert_eq!(case[key], actual[key], "{case}");
            }
        }
        if let (Outcome::Accepted(accepted), Some(expected)) = (&outcome, case.get("selection")) {
            let rules = forest_select::rules(&file, &prefer).unwrap();
            let selection = forest_select::select(&rules, accepted, limits);
            let mut json: Value = serde_json::from_str(&selection.to_json(accepted)).unwrap();
            if let Selection::Selected(picks) = &selection {
                let typed = forest_select::value(&rules, accepted, picks, input);
                json["value"] = Value::String(typed_value(&typed, typed.root));
            }
            assert_eq!(
                expected["status"] == "selected",
                matches!(selection, Selection::Selected(_)),
                "{case}"
            );
            assert_eq!(shown(&json), *expected, "{case}");
        }
        checked += 1;
    }
    assert!(checked >= 30, "{checked}");
}

/// The selection with the selected tree in the corpus notation and ambiguities without node ids.
fn shown(selection: &Value) -> Value {
    match selection["status"].as_str().unwrap() {
        "selected" => json!({
            "status": "selected",
            "tree": tree(&selection["tree"]),
            "value": selection["value"],
        }),
        "ambiguous" => {
            let places: Vec<Value> = selection["ambiguities"]
                .as_array()
                .unwrap()
                .iter()
                .map(|place| {
                    assert_eq!(
                        place["candidates"].as_u64().unwrap() as usize,
                        place["alternatives"].as_array().unwrap().len()
                    );
                    json!({"rule": place["rule"], "start": place["start"], "end": place["end"], "candidates": place["candidates"]})
                })
                .collect();
            json!({"status": "ambiguous", "derivations": selection["derivations"], "ambiguities": places})
        }
        _ => selection.clone(),
    }
}

/// `Type:Rule@start:end(field=value ...)`, `'text'@start:end`, `[a, b]` or `null`, read from the
/// arena so that fields keep their `params` order.
fn typed_value(typed: &TypedValue, id: usize) -> String {
    match &typed.values[id] {
        Typed::Text { text, start, end } => format!("'{text}'@{start}:{end}"),
        Typed::Mapped {
            type_name,
            rule,
            start,
            end,
            fields,
        } => {
            let fields: Vec<String> = fields
                .iter()
                .map(|field| match field {
                    Field::One(name, None) => format!("{name}=null"),
                    Field::One(name, Some(id)) => format!("{name}={}", typed_value(typed, *id)),
                    Field::Many(name, ids) => {
                        let items: Vec<String> =
                            ids.iter().map(|id| typed_value(typed, *id)).collect();
                        format!("{name}=[{}]", items.join(", "))
                    }
                })
                .collect();
            format!("{type_name}:{rule}@{start}:{end}({})", fields.join(" "))
        }
    }
}

fn tree(tree: &Value) -> String {
    let mut row = String::new();
    for child in tree["children"].as_array().unwrap() {
        let mut anonymous = false;
        let mut value = if let Some(subtree) = child.get("tree") {
            anonymous = subtree["kind"] != "rule";
            self::tree(subtree)
        } else if let Some(literal) = child.get("literal") {
            format!("'{}'@{}", literal.as_str().unwrap(), child["start"])
        } else {
            format!("{}@{}", child["token"].as_str().unwrap(), child["start"])
        };
        if let Some(capture) = child["capture"].as_str() {
            value = if anonymous {
                format!("{capture}=[{value}]")
            } else {
                format!("{capture}={value}")
            };
        }
        if !row.is_empty() && !value.is_empty() {
            row.push(' ');
        }
        row.push_str(&value);
    }
    let mut name = tree["rule"].as_str().unwrap().to_owned();
    if let Some(type_name) = tree["type"].as_str() {
        name = format!("{name}:{type_name}");
    }
    if tree["kind"] == "rule" {
        format!("{name}({row})")
    } else {
        row
    }
}
