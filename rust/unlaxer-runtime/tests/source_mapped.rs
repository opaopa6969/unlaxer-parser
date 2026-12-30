//! `mapping::Context::owned_text` and `SourceMapped` (#1216): the generated
//! `map_with_source_map` looks a text capture up by the AST string itself.
use unlaxer_runtime::capture_tree::Kind;
use unlaxer_runtime::mapping::Context;
use unlaxer_runtime::{Expr, ParseContext, Span, Tree};

fn tree() -> Tree {
    let mut context = ParseContext::new("");
    let parsed = context
        .parse(&Expr::CaptureBoundary(Kind::Value, Box::new(Expr::Eof)))
        .unwrap();
    context.tree(parsed.nodes[0]).unwrap()
}

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn equal_and_empty_texts_keep_their_own_spans() {
    let tree = tree();
    let context = Context::new(&tree, 1).unwrap().with_text_spans();
    let texts = vec![
        context.owned_text("ab", span(0, 2)),
        context.owned_text("ab", span(3, 5)),
        context.owned_text("", span(6, 6)),
        context.owned_text("", span(7, 7)),
    ];
    let mapped = context.source_mapped(texts);
    let texts = mapped.ast();
    assert_eq!(texts, &["ab", "ab", "", ""]);
    let spans: Vec<_> = texts
        .iter()
        .map(|text| mapped.source_span_of(text))
        .collect();
    assert_eq!(
        spans,
        [
            Some(span(0, 2)),
            Some(span(3, 5)),
            Some(span(6, 6)),
            Some(span(7, 7))
        ]
    );
    // By identity: a copy, a literal and a prefix of an owned text are not occurrences.
    assert_eq!(mapped.source_span_of(&texts[0].clone()), None);
    assert_eq!(mapped.source_span_of("ab"), None);
    assert_eq!(mapped.source_span_of(&texts[0][..1]), None);
    assert_eq!(mapped.into_ast(), ["ab", "ab", "", ""]);
}

#[test]
fn ordinary_mapping_records_nothing() {
    let tree = tree();
    let context = Context::new(&tree, 1).unwrap();
    let text = context.owned_text("ab", span(0, 2));
    assert_eq!(text, "ab");
    let mapped = context.source_mapped(text);
    assert_eq!(mapped.source_span_of(mapped.ast()), None);
}

#[test]
fn paused_texts_are_not_recorded() {
    let tree = tree();
    let context = Context::new(&tree, 1).unwrap().with_text_spans();
    let dropped = {
        let _paused = context.pause_text_spans();
        let _nested = context.pause_text_spans();
        context.owned_text("checked", span(0, 7))
    };
    let kept = context.owned_text("kept", span(8, 12));
    let mapped = context.source_mapped((dropped, kept));
    let (dropped, kept) = mapped.ast();
    assert_eq!(mapped.source_span_of(dropped), None);
    assert_eq!(mapped.source_span_of(kept), Some(span(8, 12)));
}
