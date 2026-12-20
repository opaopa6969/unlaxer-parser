//! #204: prints the counters of the shared cases. Included by the generated probe of
//! `PredictiveChoiceMetricsConformanceTest`.
use unlaxer_runtime::*;

const CASES: &str = include_str!("../../../../conformance/predictive-choice-metrics/cases.tsv");

fn cases() -> impl Iterator<Item = [&'static str; 3]> {
    CASES
        .lines()
        .filter(|row| !row.starts_with('#') && !row.is_empty())
        .map(|row| {
            let cells: Vec<_> = row.split('\t').collect();
            [cells[0], cells[1], cells[2]]
        })
}

/// What one parse shows to its caller, and what was counted.
fn observe(
    input: &str,
    entry: impl Fn(&mut ParseContext<'_>) -> ParseResult,
    options: ParseOptions,
    metrics: bool,
) -> (bool, String, String) {
    let mut context = ParseContext::with_options(input, options);
    if metrics {
        context.enable_predictive_choice_metrics();
    }
    let result = entry(&mut context);
    let accepted = result.is_ok() && context.position() == input.len();
    let counts = context
        .snapshot_predictive_choice_metrics()
        .iter()
        .map(|m| {
            format!(
                "{}:{}/{}/{}/{}/{}/{}",
                m.rule,
                m.evaluations,
                m.alternatives,
                m.selected,
                m.pruned,
                m.fast_path_successes,
                m.full_retries
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let seen = format!("{result:?} {} {:?}", context.position(), context.failure());
    (accepted, seen, counts)
}

pub fn report(parser: &impl Parser) {
    let entry = |context: &mut ParseContext<'_>| parser.parse(context);
    for [input, accepted, _] in cases() {
        let mut reported = None;
        for diagnostics in [
            Diagnostics::Auto,
            Diagnostics::Detailed,
            Diagnostics::DetailedOnFailure,
        ] {
            for memoization in [Memoization::Off, Memoization::SafeFailures] {
                let options =
                    ParseOptions::with_memoization(memoization).with_diagnostics(diagnostics);
                let plain = observe(input, entry, options, false);
                let counted = observe(input, entry, options, true);
                assert_eq!(plain.0, counted.0, "{input} {options:?}");
                assert_eq!(plain.1, counted.1, "{input} {options:?}");
                assert_eq!(plain.2, "", "nothing is counted before enabling");
                assert_eq!(accepted, counted.0.to_string(), "{input} {options:?}");
                // A memo hit evaluates nothing, so only the plain parse has a fixed count.
                if memoization == Memoization::Off {
                    let first = reported.get_or_insert_with(|| counted.2.clone());
                    assert_eq!(*first, counted.2, "{input} {options:?}");
                }
            }
        }
        // Classic token mode tries the whole list at once and counts the same decisions. Only
        // the choices nested in a retried alternative differ: they are evaluated once, not twice.
        let classic = observe(
            input,
            |context| context.parse_with_token_mode(parser, token::TokenKind::Consumed, false),
            ParseOptions::with_memoization(Memoization::Off),
            true,
        );
        let counts = reported.unwrap();
        let retried = |counts: &str| counts.split(' ').any(|c| !c.ends_with("/0"));
        assert_eq!(retried(&counts), retried(&classic.2), "{input} classic");
        if !retried(&counts) {
            assert_eq!(counts, classic.2, "{input} classic");
        }
        println!("{input}\t{accepted}\t{counts}");
    }
}
