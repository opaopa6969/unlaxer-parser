use unlaxer_ubnf::{parse, AnnotationKind, RecoveryMode};

#[test]
fn sync_token_lists_use_java_trim_not_unicode_whitespace() {
    for (list, expected) in [
        (" ; , } , ", vec![";", "}"]),
        ("", vec![]),
        (",,", vec![]),
        (" ,\\t", vec![]),
        // A blank entry keeps its line breaks (#1212); elsewhere they are trimmed as before.
        (r"\n", vec!["\n"]),
        (r"\r", vec!["\r"]),
        (r" \t\r\n ", vec!["\r\n"]),
        (r"\n \n", vec!["\n \n"]),
        ("\n", vec!["\n"]),
        (r"\r\n,\n,\r, ,;", vec!["\r\n", "\n", "\r", ";"]),
        (r"\n;\n", vec![";"]),
        ("\u{00a0}", vec!["\u{00a0}"]),
        ("\u{2003}", vec!["\u{2003}"]),
        ("\u{0085},\u{202f}", vec!["\u{0085}", "\u{202f}"]),
    ] {
        let source = format!("grammar G {{ @recovery(sync='{list}') R ::= 'x'; }}");
        let file = parse(&source).unwrap();
        assert_eq!(
            file.grammars[0].rules[0].annotations[0].kind,
            AnnotationKind::Recovery {
                mode: RecoveryMode::Sync,
                sync_tokens: expected.into_iter().map(str::to_owned).collect(),
            }
        );
    }
}
