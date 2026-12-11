//! Completion candidates of keyword parsers (#850): the Rust counterpart of Java's
//! `SuggestableParser`, `Suggest`, `Suggests` and `SuggestsCollectorParser`.
//!
//! A [`Suggestable`] (a [`Parser`]) recognizes the first of its target words at the cursor, as Java's
//! `SuggestableParser.getToken` does: the word is compared exactly or, with `ignore_case`,
//! code point by code point after simple case folding, and leaf inversion does not apply.
//! [`Suggestable::suggests`] is Java's `getSuggests`: it shortens the test text from the end,
//! one UTF-16 unit at a time, and returns the targets that start with the first prefix for
//! which any target does. The prefix comparison is case-sensitive even with `ignore_case`,
//! and the words are ordered as Java's `TreeSet<String>` orders them (by UTF-16 units).
//!
//! Java's collector is a choice alternative that, when reached, succeeds without input,
//! collects the suggestions of its sibling `SuggestableParser`s for the rest of the input
//! after the consumed cursor, and returns the `stopped` status. Rust returns that status as a
//! value: [`ParseContext::parse_suggesting_choice`] answers [`Suggestion::Stopped`], and the
//! caller ends its sequence there (Java `Chain` stops, keeps what it consumed and succeeds) or
//! ends a repetition without counting the stopped round (Java `Occurs`). Parser identity in
//! `suggestedBy` is the explicit [`Suggestable::id`].
use super::{Expr, ParseContext, ParseError, ParseMatch, ParseResult, Parser, Span};

/// Java `SuggestableParser`: a keyword parser with completion candidates.
#[derive(Debug, Clone)]
pub struct Suggestable {
    pub id: &'static str,
    pub ignore_case: bool,
    pub targets: Vec<&'static str>,
}

/// Java `Suggest`: the words that one suggestable offers, and which one offered them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggest {
    pub suggested_by: &'static str,
    pub words: Vec<String>,
}

/// Java `Suggests`: the suggestions that one collector found, in sibling order.
pub type Suggests = Vec<Suggest>;

/// The result of a choice that ends with a Java `SuggestsCollectorParser`.
#[derive(Debug, Clone)]
pub enum Suggestion {
    /// An alternative before the collector matched.
    Matched(ParseMatch),
    /// The collector was reached: nothing was consumed at `span` and the sequence stops.
    Stopped { span: Span, suggests: Suggests },
}

/// One alternative of [`ParseContext::parse_suggesting_choice`], in Java's sibling order.
pub enum Alternative<'a> {
    /// Any other parser; it is tried but offers no suggestions.
    Parser(&'a dyn Parser),
    /// A keyword parser; it is tried and offers suggestions to the collector.
    Suggestable(&'a Suggestable),
    /// Java `SuggestsCollectorParser`. Alternatives after it are never tried, but its
    /// suggestable siblings after it still offer suggestions, as Java's `getSiblings` does.
    Collector,
}

impl Suggestable {
    pub fn new(id: &'static str, ignore_case: bool, targets: &[&'static str]) -> Self {
        Self {
            id,
            ignore_case,
            targets: targets.to_vec(),
        }
    }

    /// One target as a leaf: exact, or code point by code point after simple case folding.
    fn leaf(&self, target: &'static str) -> Expr {
        if self.ignore_case {
            Expr::case_insensitive(target).stop_invert()
        } else {
            Expr::literal(target).stop_invert()
        }
    }

    /// Java `getSuggests(test)`.
    pub fn suggests(&self, test: &str) -> Option<Suggest> {
        let test: Vec<u16> = test.encode_utf16().collect();
        for end in (1..=test.len()).rev() {
            let prefix = &test[..end];
            let mut words: Vec<Vec<u16>> = self
                .targets
                .iter()
                .map(|target| target.encode_utf16().collect::<Vec<u16>>())
                .filter(|target| target.starts_with(prefix))
                .collect();
            if words.is_empty() {
                continue;
            }
            words.sort();
            words.dedup();
            return Some(Suggest {
                suggested_by: self.id,
                words: words
                    .iter()
                    .map(|word| String::from_utf16(word).expect("targets are valid text"))
                    .collect(),
            });
        }
        None
    }

    /// Java `expectedDisplayText`: the first target in single quotes.
    pub fn expected_display_text(&self) -> Option<String> {
        self.targets.first().map(|target| format!("'{target}'"))
    }

    /// Java `expectedDisplayTexts`: every target in single quotes.
    pub fn expected_display_texts(&self) -> Vec<String> {
        self.targets
            .iter()
            .map(|target| format!("'{target}'"))
            .collect()
    }
}

/// A terminal, as in Java: the targets are tried in order at the cursor and the first match
/// wins. It is not an [`Expr::Choice`], which in a Classic match-only sequence would restart
/// from the consumed cursor.
impl Parser for Suggestable {
    fn parse(&self, context: &mut ParseContext<'_>) -> ParseResult {
        let mut last = None;
        for target in &self.targets {
            match context.parse(&self.leaf(target)) {
                Ok(found) => return Ok(found),
                Err(error) if context.raised.is_some() || context.resource_failure.is_some() => {
                    return Err(error)
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| context.error(self.id)))
    }
    fn parse_classic(&self, context: &mut ParseContext<'_>) -> ParseResult {
        self.parse(context)
    }
}

/// The suggestions that `suggestables` offer for `remaining`, in order (Java's collector).
pub fn collect<'s>(
    suggestables: impl IntoIterator<Item = &'s Suggestable>,
    remaining: &str,
) -> Suggests {
    suggestables
        .into_iter()
        .filter_map(|suggestable| suggestable.suggests(remaining))
        .collect()
}

impl ParseContext<'_> {
    /// Java `Choice` whose alternatives include a `SuggestsCollectorParser`: try the
    /// alternatives in order; on reaching the collector, collect the suggestions of every
    /// suggestable alternative for the text after the consumed cursor and stop. A committed,
    /// labeled or resource failure ends the choice as in an ordinary choice. In a Classic
    /// match-only parse, each alternative starts as in [`crate::Expr::Choice`]: at the consumed
    /// cursor unless [`ParseContext::reset_matched_with_consumed`] is false.
    pub fn parse_suggesting_choice(
        &mut self,
        alternatives: &[Alternative<'_>],
    ) -> Result<Suggestion, ParseError> {
        let mut last = None;
        for alternative in alternatives {
            // Java's Choice begins every alternative, the collector included, at the consumed
            // cursor unless its parent (a Chain) asks it to keep the matched cursor (#861).
            if self.match_cursor_policy.reset {
                self.matched_position = self.position;
            }
            let parser: &dyn Parser = match alternative {
                Alternative::Parser(parser) => *parser,
                Alternative::Suggestable(suggestable) => *suggestable,
                Alternative::Collector => {
                    let position = self.position();
                    let suggests = collect(
                        alternatives
                            .iter()
                            .filter_map(|alternative| match alternative {
                                Alternative::Suggestable(suggestable) => Some(*suggestable),
                                _ => None,
                            }),
                        self.remaining(),
                    );
                    return Ok(Suggestion::Stopped {
                        span: Span {
                            start: position,
                            end: position,
                        },
                        suggests,
                    });
                }
            };
            match self.parse(parser) {
                Ok(found) => return Ok(Suggestion::Matched(found)),
                Err(error) if self.raised.is_some() || self.resource_failure.is_some() => {
                    return Err(error)
                }
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| self.error("suggesting choice alternative")))
    }
}
