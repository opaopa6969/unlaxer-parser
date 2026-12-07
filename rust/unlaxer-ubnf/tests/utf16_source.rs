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
