use serde_json::Value;
use unlaxer_generator::{generate, portability};

#[test]
fn token_declarations_and_rules_keep_their_order_and_outputs() {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../spec-corpus/token-declaration-order.json"
    ))
    .unwrap();
    assert_eq!(cases.len(), 5);
    for case in cases {
        for ending in ["\n", "\r\n"] {
            let source = case["source"].as_str().unwrap().replace('\n', ending);
            let grouped = case["grouped"].as_str().unwrap().replace('\n', ending);
            assert_eq!(generate(&source).unwrap(), generate(&grouped).unwrap());
            for target in [portability::Target::Java, portability::Target::Rust] {
                let actual = portability::check_for(&source, target);
                assert!(actual.portable, "{} {actual:?}", case["id"]);
                assert_eq!(actual, portability::check_for(&grouped, target));
            }
        }
    }
}
