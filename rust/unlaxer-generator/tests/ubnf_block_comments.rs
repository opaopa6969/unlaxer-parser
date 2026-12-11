//! Block comments are trivia (#1069), from the fixture that Java's UBNFBlockCommentTest shares.
use serde_json::Value;

fn corpus() -> Value {
    serde_json::from_str(include_str!(
        "../../../spec-corpus/ubnf-block-comments/cases.json"
    ))
    .unwrap()
}

const SPACES: &str = "    ";

#[test]
fn a_block_comment_is_trivia_wherever_spaces_are() {
    for source in corpus()["accept"].as_array().unwrap() {
        let source = source.as_str().unwrap();
        let expected = unlaxer_ubnf::parse(source).unwrap();
        let positions: Vec<_> = source.match_indices(SPACES).map(|(at, _)| at).collect();
        assert!(positions.len() > 30);
        for comment in ["/**/", "/*/ */", "/*'};*/", "/*\r\n* */"] {
            let spaces = SPACES.len();
            let at_all = source.replace(SPACES, &comment[..]);
            let parsed = unlaxer_ubnf::parse(&at_all);
            assert!(parsed.is_ok(), "{comment}: {parsed:?}");
            if comment.len() != spaces {
                continue;
            }
            assert_eq!(parsed.unwrap(), expected);
            for &at in &positions {
                let text = format!("{}{comment}{}", &source[..at], &source[at + spaces..]);
                let parsed = unlaxer_ubnf::parse(&text);
                assert_eq!(parsed.as_ref(), Ok(&expected), "{at}: {text}");
            }
        }
    }
}

#[test]
fn an_unclosed_block_comment_stops_the_strict_frontend() {
    for case in corpus()["reject"].as_array().unwrap() {
        let error = unlaxer_ubnf::parse(case["source"].as_str().unwrap()).unwrap_err();
        assert_eq!(
            error.span.codepoint_start, case["offset"],
            "{case}: {error}"
        );
    }
}
