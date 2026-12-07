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
fn non_scalar_literals_and_non_comment_surrogates_are_not_silently_replaced() {
    for (prefix, suffix) in [("grammar G { R ::= '", "'; }"), ("grammar G { ", " }")] {
        let units: Vec<_> = prefix
            .encode_utf16()
            .chain([0xd800])
            .chain(suffix.encode_utf16())
            .collect();
        let diagnostic = unlaxer_ubnf::parse_source(SourceText::from_utf16(units)).unwrap_err();
        assert_eq!(diagnostic.span.codepoint_start, prefix.len());
        assert_eq!(diagnostic.column, prefix.len() + 1);
    }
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
