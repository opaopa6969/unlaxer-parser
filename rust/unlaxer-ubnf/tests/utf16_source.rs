use unlaxer_ubnf::source::SourceText;

#[test]
fn shared_java_codepoints_positions_and_lossless_slices() {
    for line in include_str!("../../../spec-corpus/package-source-utf16/positions.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        let hex = |s: &str| -> Vec<u32> {
            if s == "-" {
                vec![]
            } else {
                s.split_whitespace()
                    .map(|s| u32::from_str_radix(s, 16).unwrap())
                    .collect()
            }
        };
        let units: Vec<_> = hex(fields[1]).into_iter().map(|u| u as u16).collect();
        let expected = hex(fields[2]);
        let source = SourceText::from_utf16(units.clone());
        assert_eq!(source.utf16(), units, "{}", fields[0]);
        assert_eq!(
            source.points().map(|p| p.value()).collect::<Vec<_>>(),
            expected,
            "{}",
            fields[0]
        );
        let boundaries: Vec<Vec<usize>> = fields[3]
            .split_whitespace()
            .map(|s| s.split(':').map(|n| n.parse().unwrap()).collect())
            .collect();
        assert_eq!(boundaries.len(), expected.len() + 1);
        for (cp, boundary) in boundaries.iter().enumerate() {
            let pos = source.position(cp).unwrap();
            assert_eq!(
                [pos.utf16, pos.line, pos.column],
                boundary.as_slice(),
                "{} CP={cp}",
                fields[0]
            );
            assert_eq!(pos.codepoint, cp);
            for end in cp..boundaries.len() {
                assert_eq!(
                    source.slice(cp..end).unwrap().utf16(),
                    units[boundary[0]..boundaries[end][0]]
                );
            }
        }
        assert!(source.position(boundaries.len()).is_none());
        assert!(source.slice(0..boundaries.len()).is_none());
        assert!(source.slice(std::ops::Range { start: 1, end: 0 }).is_none());
        assert_eq!(
            source.as_str().is_some(),
            String::from_utf16(&units).is_ok()
        );
    }
}

#[test]
fn original_comment_units_survive_frontend_and_snapshot() {
    const GRAMMAR: &str = "grammar G { @root R ::= 'a'; }";
    for line in include_str!("../../../spec-corpus/package-source-utf16/positions.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        if fields[0] == "crlf" {
            continue;
        } // exercised separately as line boundaries
        let units: Vec<u16> = if fields[1] == "-" {
            vec![]
        } else {
            fields[1]
                .split_whitespace()
                .map(|v| u16::from_str_radix(v, 16).unwrap())
                .collect()
        };
        let count = if fields[2] == "-" {
            0
        } else {
            fields[2].split_whitespace().count()
        };
        let source: Vec<u16> = "//"
            .encode_utf16()
            .chain(units)
            .chain("\r\n".encode_utf16())
            .chain(GRAMMAR.encode_utf16())
            .collect();
        let snapshot = unlaxer_ubnf::parse_source(SourceText::from_utf16(source.clone())).unwrap();
        assert_eq!(snapshot.source().utf16(), source);
        let grammar = &snapshot.ast().grammars[0];
        assert_eq!(grammar.name, "G");
        assert_eq!(grammar.span.codepoint_start, count + 4, "{}", fields[0]);
        assert_eq!(grammar.span.codepoint_end, count + 4 + GRAMMAR.len());
        assert_eq!(
            snapshot.slice(grammar.span).unwrap().as_str(),
            Some(GRAMMAR)
        );
        assert_eq!(snapshot.source().position(count + 4).unwrap().line, 2);
    }
}

#[test]
fn literal_source_units_survive_ast_and_snapshot() {
    use unlaxer_ubnf::{AnnotationKind, ElementKind, SettingValue, TokenKind};
    for row in include_str!("../../../spec-corpus/package-source-utf16/positions.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let mut fields = row.split('\t');
        let name = fields.next().unwrap();
        if name == "crlf" {
            continue;
        }
        let value: Vec<_> = fields
            .next()
            .unwrap()
            .split_whitespace()
            .filter(|unit| *unit != "-")
            .map(|unit| u16::from_str_radix(unit, 16).unwrap())
            .collect();
        let units: Vec<_> = "grammar G { @import M from '"
            .encode_utf16()
            .chain(value.iter().copied())
            .chain("' @ubnf: v2 @metadata: { label: '".encode_utf16())
            .chain(value.iter().copied())
            .chain("' } token T ::= '".encode_utf16())
            .chain(value.iter().copied())
            .chain("'; @doc('".encode_utf16())
            .chain(value.iter().copied())
            .chain("') @root R ::= '".encode_utf16())
            .chain(value.iter().copied())
            .chain("'; }".encode_utf16())
            .collect();
        let snapshot = unlaxer_ubnf::parse_source(SourceText::from_utf16(units.clone())).unwrap();
        assert_eq!(snapshot.source().utf16(), units);
        let grammar = &snapshot.ast().grammars[0];
        assert_eq!(grammar.imports[0].path.utf16(), value, "{name}");
        let SettingValue::Block(settings) = &grammar.settings[1].value else {
            panic!("expected a settings block");
        };
        assert_eq!(settings[0].value.utf16(), value, "{name}");
        let TokenKind::Declarative { mut expression } = grammar.tokens[0].kind.clone() else {
            panic!("expected a declarative token");
        };
        while expression.children.len() == 1 {
            expression = expression.children.pop().unwrap();
        }
        assert_eq!(expression.text.utf16(), value, "{name}");
        let rule = &grammar.rules[0];
        let AnnotationKind::Doc { text } = &rule.annotations[0].kind else {
            panic!("expected a documentation annotation");
        };
        assert_eq!(text.utf16(), value, "{name}");
        let atomic = &rule.body.alternatives[0].elements[0].element;
        let ElementKind::Terminal(terminal) = &atomic.kind else {
            panic!("expected a terminal");
        };
        assert_eq!(terminal.utf16(), value);
        let expected_spelling: Vec<_> = [39].into_iter().chain(value).chain([39]).collect();
        assert_eq!(
            snapshot.slice(atomic.span).unwrap().utf16(),
            expected_spelling
        );
    }
}

#[test]
fn unexpected_surrogate_keeps_the_original_diagnostic_position() {
    let prefix = "grammar G { ";
    let units: Vec<_> = prefix.encode_utf16().chain([0xd800, 0x20, 0x7d]).collect();
    let diagnostic = unlaxer_ubnf::parse_source(SourceText::from_utf16(units)).unwrap_err();
    assert_eq!(diagnostic.span.codepoint_start, prefix.len());
    assert_eq!(diagnostic.column, prefix.len() + 1);
}

#[test]
fn shared_trivia_rules_use_original_codepoint_boundaries() {
    for row in include_str!("../../../spec-corpus/package-source-utf16/trivia.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let mut fields = row.splitn(3, '\t');
        let accepted = fields.next().unwrap() == "ok";
        let name = fields.next().unwrap();
        let grammar = fields.next().unwrap();
        let units: Vec<u16> = "//"
            .encode_utf16()
            .chain([0xd800, 0x61, 0xdc00, 0xd83d, 0xde00])
            .chain("\r\n".encode_utf16())
            .chain(grammar.encode_utf16())
            .collect();
        let result = unlaxer_ubnf::parse_source(SourceText::from_utf16(units));
        assert_eq!(result.is_ok(), accepted, "{name}: {result:?}");
        if let Ok(snapshot) = result {
            let decl = &snapshot.ast().grammars[0];
            assert_eq!(decl.span.codepoint_start, 8, "{name}");
            assert_eq!(
                snapshot.slice(decl.span).unwrap().as_str(),
                Some(grammar),
                "{name}"
            );
        }
    }
}

#[test]
fn strict_frontend_reports_unsupported_block_comment_before_its_units() {
    for row in include_str!("../../../spec-corpus/package-source-utf16/block-comment.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let units: Vec<_> = fields[0]
            .encode_utf16()
            .chain(
                fields[1]
                    .split_whitespace()
                    .map(|unit| u16::from_str_radix(unit, 16).unwrap()),
            )
            .chain(fields[2].encode_utf16())
            .collect();
        let error = unlaxer_ubnf::parse_source(SourceText::from_utf16(units)).unwrap_err();
        let start: usize = fields[3].parse().unwrap();
        assert_eq!(error.kind, unlaxer_ubnf::DiagnosticKind::UnsupportedSyntax);
        assert_eq!(error.span.codepoint_start, start);
        assert_eq!((error.line, error.column), (1, start + 1));
    }
}
