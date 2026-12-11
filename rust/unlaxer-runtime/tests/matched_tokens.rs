//! #852: historical replay and word transforms against the shared corpora
//! `conformance/matched-token`, which Java's `MatchedTokenCorpusTest` runs with
//! `MatchedTokenParser`, `Slicer` and `WordParser.slice` / `effect`.
use unlaxer_runtime::{
    matched_tokens::{SliceError, Slicer},
    token::TokenKind,
    Diagnostics, Expr, Memoization, ParseContext, ParseOptions, ParseResult,
};

const TRANSFORMS: [&str; 10] = [
    "id",
    "half",
    "half-reversed",
    "reversed",
    "upper",
    "empty",
    "::-1",
    "::2",
    "1:",
    "-1:",
];

fn transform(name: &str, word: &str) -> String {
    let slicer = Slicer::new(word);
    let half = slicer.len() as i32 / 2;
    match name {
        "id" => return word.to_owned(),
        "half" => slicer.end(half),
        "half-reversed" => slicer.end(half).step(-1),
        "reversed" => return slicer.reversed().unwrap(),
        "upper" => return word.to_uppercase(),
        "empty" => slicer.invalidate(),
        slice => slicer.pythonian(slice).unwrap(),
    }
    .get()
    .unwrap()
}

/// Java's `MatchedTokenParser`, projected with `TRANSFORMS[T]`.
fn matched<const T: usize>(context: &mut ParseContext<'_>) -> ParseResult {
    context.parse_matched_token("word", |word| transform(TRANSFORMS[T], word))
}

fn matched_expr(name: &str) -> Expr {
    let parsers: [fn(&mut ParseContext<'_>) -> ParseResult; 10] = [
        matched::<0>,
        matched::<1>,
        matched::<2>,
        matched::<3>,
        matched::<4>,
        matched::<5>,
        matched::<6>,
        matched::<7>,
        matched::<8>,
        matched::<9>,
    ];
    Expr::Custom(parsers[TRANSFORMS.iter().position(|t| *t == name).unwrap()])
}

fn letters() -> Expr {
    Expr::choice(["a", "b", "c", "A", "B", "C", "😀", "\r\n", "\n"].map(Expr::Literal))
        .repeat_java(0, None)
}

/// Java's nested chain: its own tokens are tried before those of the chain around it.
fn nested_chain(context: &mut ParseContext<'_>) -> ParseResult {
    context.with_token_frame("word", |context| {
        context.parse(&Expr::sequence([
            letters().capture_owned("word"),
            Expr::Literal("-"),
            Expr::Custom(matched::<0>),
        ]))
    })
}

/// The grammar of a corpus shape and, for `retry`, the parse that fails first.
fn shape(shape: &str, transform: &str, kind: Option<TokenKind>) -> (Option<Expr>, Expr) {
    let dash = || Expr::Literal("-");
    let end = || Expr::Literal("!");
    let recorded = || letters().capture_owned("word");
    let matched = || matched_expr(transform);
    let failing = || Expr::sequence([recorded(), dash(), end()]);
    let unrecorded = || Expr::sequence([letters(), dash(), matched()]);
    match shape {
        "replay" => (None, Expr::sequence([recorded(), dash(), matched()])),
        "reused" => (
            None,
            Expr::sequence([recorded(), dash(), matched(), dash(), matched()]),
        ),
        "twice" => (
            None,
            Expr::sequence([recorded(), dash(), recorded(), dash(), matched()]),
        ),
        "nested" => (
            None,
            Expr::sequence([recorded(), dash(), Expr::Custom(nested_chain)]),
        ),
        "joined" => (
            None,
            Expr::sequence([
                Expr::sequence([recorded(), dash()]),
                recorded(),
                dash(),
                matched(),
            ]),
        ),
        "loser" => (None, Expr::choice([failing(), unrecorded()])),
        "ahead" => (None, Expr::sequence([recorded().ahead(), unrecorded()])),
        // A match-only chain keeps the match-only token, and any other chain drops it. Rust
        // rolls back what a match-only child records, so the capture that stays is outside.
        "match-only" if kind == Some(TokenKind::MatchOnly) => (
            None,
            Expr::sequence([letters().match_only().capture_owned("word"), unrecorded()]),
        ),
        "match-only" => (
            None,
            Expr::sequence([recorded().match_only(), unrecorded()]),
        ),
        "none" => (None, unrecorded()),
        "retry" => (Some(failing()), unrecorded()),
        "inverted" => (
            None,
            Expr::sequence([recorded(), dash(), matched().invert_match()]),
        ),
        "optional" => (
            None,
            Expr::sequence([recorded(), dash(), matched().optional(), end()]),
        ),
        other => panic!("unknown shape {other}"),
    }
}

fn unescape(text: &str) -> String {
    text.replace("\\r", "\r").replace("\\n", "\n")
}

/// The spans of the words in the parsed token, in source order.
fn leaves(context: &mut ParseContext<'_>, node: usize, out: &mut Vec<String>) {
    let current = context.node(node).unwrap().clone();
    let id = context.token_node_id(node).unwrap();
    if context.token_info(id).unwrap().parser_label() == Some("WordParser") {
        out.push(format!("{}-{}", current.span.start, current.span.end));
    }
    for child in current.children {
        leaves(context, child, out);
    }
}

/// `ok consumed/matched leaves` or `fail consumed/matched @failure`, as Java's test writes it.
fn observe(context: &mut ParseContext<'_>, grammar: &Expr, kind: Option<TokenKind>) -> String {
    let result = match kind {
        None => context.parse(grammar),
        Some(kind) => context.parse_with_token_mode(grammar, kind, false),
    };
    let cursors = format!("{}/{}", context.position(), context.matched_position());
    match result {
        Err(_) => format!("fail {cursors} @{}", context.failure().offset),
        Ok(found) => {
            let mut spans = vec![];
            for node in found.nodes {
                leaves(context, node, &mut spans);
            }
            format!("ok {cursors} {}", spans.join(","))
        }
    }
}

#[test]
fn matched_tokens_follow_the_shared_corpus() {
    let mut rows = 0;
    let mut wrong = vec![];
    for row in include_str!("../../../conformance/matched-token/cases.tsv")
        .split('\n')
        .filter(|row| !row.starts_with('#') && !row.is_empty())
    {
        let columns: Vec<_> = row.split('\t').collect();
        let input = unescape(columns[2]);
        for (kind, expected) in [
            (None, columns[3]),
            (Some(TokenKind::Consumed), columns[3]),
            (Some(TokenKind::MatchOnly), columns[4]),
        ] {
            let (first, grammar) = shape(columns[0], columns[1], kind);
            for memoization in [Memoization::Off, Memoization::SafeFailures] {
                for diagnostics in [Diagnostics::Detailed, Diagnostics::DetailedOnFailure] {
                    let options =
                        ParseOptions::with_memoization(memoization).with_diagnostics(diagnostics);
                    let mut context = ParseContext::with_options(&input, options);
                    if let Some(first) = &first {
                        assert!(observe(&mut context, first, kind).starts_with("fail"));
                    }
                    let mut actual = observe(&mut context, &grammar, kind);
                    let mut expected = expected.to_owned();
                    // Only Classic entries publish words, and the first pass of
                    // DetailedOnFailure records no position.
                    if kind.is_none() && expected.starts_with("ok")
                        || diagnostics == Diagnostics::DetailedOnFailure
                            && expected.starts_with("fail")
                    {
                        let cut = |text: &str| {
                            text.rsplit_once(' ')
                                .map(|(head, _)| head.to_owned())
                                .unwrap()
                        };
                        actual = cut(&actual);
                        expected = cut(&expected);
                    }
                    if actual != expected {
                        wrong.push(format!(
                            "{row} {kind:?} {memoization:?} {diagnostics:?}: {actual}"
                        ));
                    }
                    rows += 1;
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(rows, 86 * 3 * 2 * 2);
}

#[test]
fn slices_follow_the_shared_corpus() {
    let mut rows = 0;
    for row in include_str!("../../../conformance/matched-token/slices.tsv")
        .split('\n')
        .filter(|row| !row.starts_with('#') && !row.is_empty())
    {
        let columns: Vec<_> = row.split('\t').collect();
        let sliced = Slicer::new(&unescape(columns[0])).pythonian(columns[1]);
        let show = |result: Result<String, SliceError>| match result {
            Ok(text) => text.replace('\r', "\\r").replace('\n', "\\n"),
            Err(SliceError::OutOfRange { .. }) => "!range".to_owned(),
            Err(SliceError::InvalidNumber(_)) => "!number".to_owned(),
        };
        let forward = sliced.clone().and_then(|slicer| slicer.get());
        if let Ok(word) = &forward {
            // A derived word parser: the host slices while it builds the grammar.
            let upper = word.to_uppercase();
            let accepts = |input: &str, expr: Expr| ParseContext::new(input).parse(&expr).is_ok();
            let name: &'static str = word.clone().leak();
            let literal = || match name {
                "" => Expr::JavaEmptyWord,
                name => Expr::Literal(name),
            };
            assert_eq!(accepts(word, literal()), !word.is_empty(), "{row}");
            assert_eq!(
                accepts(&upper, literal()),
                !word.is_empty() && upper == *word,
                "{row}"
            );
            if !word.is_empty() {
                assert!(accepts(&upper, Expr::CaseInsensitive(name)), "{row}");
            }
        }
        let reversed = sliced.and_then(|slicer| slicer.reversed());
        assert_eq!(show(forward), columns[2], "{row}");
        assert_eq!(show(reversed), columns[3], "{row}");
        rows += 1;
    }
    assert_eq!(rows, 140);
}

/// The projected word and the frames are visible only to the call that made them.
#[test]
fn matched_tokens_leave_only_the_match() {
    let mut context = ParseContext::new("ab-ab-x");
    context.set_state("host", 1u8);
    context.parse(&letters().capture_owned("word")).unwrap();
    context.parse(&Expr::Literal("-")).unwrap();
    let before = context.capture_sources("word").to_vec();
    let failed = context.with_token_frame("word", |context| {
        assert_eq!(context.matched_tokens("word"), ["ab"]);
        let found = context.parse(&letters().capture_owned("word"))?;
        context.set_state("host", 2u8);
        assert_eq!(context.matched_tokens("word"), ["ab", "ab"]);
        assert_eq!(found.span.end, 5);
        context.parse(&Expr::Literal("!"))
    });
    assert!(failed.is_err());
    assert_eq!((context.position(), context.state("host")), (3, Some(&1u8)));
    assert_eq!(context.capture_sources("word"), before);
    let found = context.parse_matched_token("word", str::to_owned).unwrap();
    assert_eq!((found.span.start, found.span.end), (3, 5));
    assert!(found.captures.is_empty());
    assert_eq!(context.capture_sources("word"), before);
    assert_eq!(context.state("host"), Some(&1u8));
    let error = context
        .parse_matched_token("none", str::to_owned)
        .unwrap_err();
    assert_eq!(error.offset, 5);
    assert!(error
        .expected
        .iter()
        .any(|name| name == "matched token none"));
}

/// An inner frame's tokens come first while it is open and join the outer ones after it.
#[test]
fn token_frames_order_the_candidates() {
    let mut context = ParseContext::new("a-b-c-");
    let step = |context: &mut ParseContext<'_>| {
        context.parse(&Expr::sequence([
            letters().capture_owned("word"),
            Expr::Literal("-"),
        ]))
    };
    step(&mut context).unwrap();
    context
        .with_token_frame("word", |context| {
            step(context)?;
            context.with_token_frame("word", |context| {
                step(context)?;
                assert_eq!(context.matched_tokens("word"), ["c", "b", "a"]);
                Ok(())
            })?;
            assert_eq!(context.matched_tokens("word"), ["b", "c", "a"]);
            Ok(())
        })
        .unwrap();
    assert_eq!(context.matched_tokens("word"), ["a", "b", "c"]);
}
