//! An edited document has the CST and diagnostics of a full parse, whatever was reused.
use unlaxer_runtime::incremental::{IncrementalParser, Mode, Outcome};
use unlaxer_runtime::source::Edit;
use unlaxer_runtime::{parse_detailed_shared, share_grammar, Expr, Rule, SharedGrammar, Span};

fn rule(name: &'static str, expression: Expr) -> Rule {
    Rule { name, expression }
}
fn digits() -> Expr {
    Expr::CharRange('0', '9').one_or_more()
}
fn letters() -> Expr {
    Expr::CharRange('a', 'z')
        .or(Expr::literal("😀"))
        .one_or_more()
}
/// Root ::= { Stmt }; a block nests statements, and a goto looks far ahead for its label.
fn statements() -> SharedGrammar {
    share_grammar(vec![
        rule("Root", Expr::Rule(1).zero_or_more()),
        rule(
            "Stmt",
            Expr::choice([
                Expr::literal("{")
                    .then(Expr::Rule(1).zero_or_more())
                    .then(Expr::literal("}")),
                Expr::literal("?")
                    .then(letters().capture("label"))
                    .then(
                        Expr::Except("!")
                            .zero_or_more()
                            .then(Expr::literal("!"))
                            .ahead(),
                    )
                    .then(Expr::literal(";")),
                letters()
                    .capture("name")
                    .then(Expr::literal("="))
                    .then(Expr::Rule(2).capture("value"))
                    .then(Expr::literal(";")),
                letters().capture("name").then(Expr::literal(";")),
                Expr::literal("!"),
            ]),
        ),
        rule(
            "Sum",
            Expr::sequence([
                digits(),
                Expr::literal("+")
                    .then(digits().capture("term"))
                    .zero_or_more(),
            ]),
        ),
    ])
}
fn parser(grammar: &SharedGrammar) -> IncrementalParser {
    IncrementalParser::new(grammar, 0, true, &["Stmt"]).unwrap()
}
fn spans(spans: &[Span]) -> Vec<(usize, usize)> {
    spans.iter().map(|span| (span.start, span.end)).collect()
}
fn edit(start: usize, end: usize, text: &str) -> Edit {
    Edit {
        span: Span { start, end },
        replacement: text.into(),
    }
}
fn check(grammar: &SharedGrammar, text: &str, outcome: &Outcome) {
    let full = parse_detailed_shared(grammar, 0, true, text);
    match (&full, &outcome.result) {
        (Ok(full), Ok(tree)) => {
            assert_eq!(tree.source, text);
            assert_eq!(tree.root, full.root, "{text:?}");
            assert_eq!(
                format!("{:?}", tree.nodes),
                format!("{:?}", full.nodes),
                "{text:?}"
            );
            tree.validate_structure().unwrap();
        }
        (Err(full), Err(error)) => assert_eq!(error, full, "{text:?}"),
        _ => panic!("{text:?}: {full:?} / {:?}", outcome.result),
    }
}

#[test]
fn reuses_the_statements_outside_the_dependency_range() {
    let grammar = statements();
    let mut parser = parser(&grammar);
    let text = "aa=1;\r\nbb=2;\r\ncc=3;\r\n😀=4;\r\nee=5;\r\nff=6;\r\n";
    let outcome = parser.parse(text);
    assert_eq!(outcome.mode, Mode::Initial);
    check(&grammar, text, &outcome);
    // Replace the 3 of `cc=3;` by a longer sum.
    let outcome = parser.edit(&[edit(17, 18, "3 + 44")]).unwrap();
    let edited = parser.document().unwrap().to_owned();
    assert_eq!(edited, text.replace('3', "3 + 44"));
    check(&grammar, &edited, &outcome);
    assert_eq!(outcome.mode, Mode::Incremental);
    // `bb=2;` ends at 14, less than the margin before the edit.
    assert_eq!(
        spans(&outcome.reused),
        [(0, 7), (26, 32), (32, 39), (39, 46)]
    );
    assert_eq!(spans(&outcome.reparsed), [(7, 26)]);
    assert_eq!(outcome.invalidated, 2);
}

#[test]
fn far_lookahead_belongs_to_the_dependency_range() {
    let grammar = statements();
    let mut parser = parser(&grammar);
    let text = "aa=1; ?lab; bb=2; cc=3; dd=4; ee=5; !";
    check(&grammar, text, &parser.parse(text));
    // Without the `!` the goto no longer parses, though it ends long before it.
    let outcome = parser.edit(&[edit(36, 37, "zz;")]).unwrap();
    assert_eq!(outcome.mode, Mode::Failure);
    let failing = parser.document().unwrap().to_owned();
    check(&grammar, &failing, &outcome);
    // The document keeps its edits after a failure, and so do the unaffected subtrees.
    let outcome = parser.edit(&[edit(0, 0, "x;")]).unwrap();
    assert_eq!(outcome.mode, Mode::Failure);
    let outcome = parser.edit(&[edit(38, 41, "!")]).unwrap();
    let text = parser.document().unwrap().to_owned();
    check(&grammar, &text, &outcome);
    assert_eq!(outcome.mode, Mode::Incremental);
    assert!(spans(&outcome.reused).contains(&(2, 8)), "{outcome:?}");
    assert!(
        !spans(&outcome.reused).contains(&(8, 14)),
        "the goto depends on the mark"
    );
}

#[test]
fn closing_a_comment_reparses_what_scanned_for_its_end() {
    let grammar = statements();
    let mut parser = parser(&grammar);
    let text = "aa=1; bb=2; /* cc=3; dd=4; ee=5;";
    let outcome = parser.parse(text);
    assert_eq!(outcome.mode, Mode::Failure);
    check(&grammar, text, &outcome);
    // The trivia of `bb=2;` now reaches past the comment, so its own span grows.
    let outcome = parser.edit(&[edit(26, 26, "*/")]).unwrap();
    let text = parser.document().unwrap().to_owned();
    check(&grammar, &text, &outcome);
    assert!(outcome.result.is_ok());
}

#[test]
fn invalid_edits_change_nothing() {
    let grammar = statements();
    let mut parser = parser(&grammar);
    assert_eq!(parser.edit(&[edit(0, 0, "a;")]).unwrap_err(), "no document");
    parser.parse("a;b;");
    for edits in [
        vec![edit(0, 5, "")],
        vec![edit(3, 2, "")],
        vec![edit(0, 2, ""), edit(1, 3, "")],
    ] {
        assert!(parser.edit(&edits).is_err());
        assert_eq!(parser.document(), Some("a;b;"));
    }
    let outcome = parser.edit(&[]).unwrap();
    assert_eq!(spans(&outcome.reused), [(0, 2), (2, 4)]);
    // Several edits apply to the same text, whatever their order.
    let outcome = parser.edit(&[edit(0, 1, "xx"), edit(2, 3, "yy")]).unwrap();
    assert_eq!(parser.document(), Some("xx;yy;"));
    check(&grammar, "xx;yy;", &outcome);
    parser.invalidate();
    assert_eq!(parser.parse("xx;yy;").mode, Mode::Initial);
}

#[test]
fn an_unbounded_dependency_is_always_parsed_in_full() {
    for expression in [
        Expr::Until("!"),
        Expr::Grapheme,
        Expr::Custom(|_| {
            Err(unlaxer_runtime::ParseError {
                offset: 0,
                expected: vec![],
            })
        }),
        Expr::predictive_choice([(unlaxer_runtime::Predictor::Any, Expr::literal("a"))]),
        Expr::longest_choice([Expr::literal("a"), Expr::literal("ab")]),
        Expr::literal("a").capture_owned("text"),
    ] {
        let grammar = share_grammar(vec![
            rule("Root", Expr::Rule(1).zero_or_more()),
            rule("Stmt", Expr::literal("a;").or(expression)),
        ]);
        let mut parser = parser(&grammar);
        parser.parse("a;a;a;a;a;a;a;a;");
        let outcome = parser.edit(&[edit(15, 16, "")]).unwrap();
        assert_eq!(outcome.mode, Mode::UnknownDependency);
        assert!(outcome.reused.is_empty());
    }
    let grammar = statements();
    assert!(IncrementalParser::new(&grammar, 0, true, &["Missing"]).is_err());
    assert!(IncrementalParser::new(&grammar, 9, true, &[]).is_err());
}

#[test]
fn random_edits_agree_with_a_full_parse() {
    let grammar = statements();
    let pieces = [
        "a;", "bb=1;", "{", "}", "?lab;", "!", "c=1+2;", "/*", "*/", "//x\n", "\r\n", " ", "😀=7;",
        "x", "1", "=", "",
    ];
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    let (mut accepted, mut reused) = (0, 0);
    for _ in 0..30 {
        let mut parser = IncrementalParser::new(&grammar, 0, true, &["Stmt", "Sum"]).unwrap();
        let text: String = (0..30)
            .map(|_| ["a;", "bb=1+2;\r\n", "{ c=3; d; }", "😀=7; ", "!"][next(5)])
            .collect();
        check(&grammar, &text, &parser.parse(&text));
        let mut previous = None;
        for _ in 0..40 {
            // Half of the edits undo the previous one, so a failure does not last.
            let change = previous.take().unwrap_or_else(|| {
                let length = parser.document().unwrap().chars().count();
                let start = next(length + 1);
                let end = (start + next(4)).min(length);
                (start, end, pieces[next(pieces.len())].to_owned())
            });
            let before: Vec<char> = parser.document().unwrap().chars().collect();
            let removed: String = before[change.0..change.1].iter().collect();
            let outcome = parser.edit(&[edit(change.0, change.1, &change.2)]).unwrap();
            if outcome.result.is_err() {
                previous = Some((change.0, change.0 + change.2.chars().count(), removed));
            }
            let text = parser.document().unwrap().to_owned();
            check(&grammar, &text, &outcome);
            accepted += usize::from(outcome.result.is_ok());
            reused += outcome.reused.len();
        }
    }
    assert!(accepted > 400 && reused > 4000, "{accepted} {reused}");
}
