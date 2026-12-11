//! Recorded selections (#847): the Rust counterpart of Java's `ChoiceCommitAction` /
//! `MatchedChoiceParser` and `NonOrdered.NonOrderedCommitAction` / `MatchedNonOrderedParser`.
//!
//! Java keys a committed selection by the identity of the `Choice` or `NonOrdered` parser and
//! finds that parser again with a predicate over the parser tree. Rust uses an explicit
//! `&str` ID instead: a custom parser records a selection under an ID with
//! [`ParseContext::parse_recorded_choice`] or [`ParseContext::parse_recorded_non_ordered`],
//! and a later custom parser re-runs it with [`ParseContext::parse_matched_choice`] or
//! [`ParseContext::parse_matched_order`] over the same alternatives.
//!
//! A selection lives in the transactional parse state, so it is rolled back with the
//! transaction that recorded it (a choice loser, an outer failure, a lookahead), and a later
//! recording under the same ID replaces it, as Java's map entry is replaced. Re-running
//! without a selection fails, as Java's matched parsers do. Re-running parses the selected
//! alternative, or the selected children in their recorded order as a sequence (Java
//! `Ordered`), at the current cursor with the inherited Classic arguments; it does not
//! compare text (see [`crate::Expr::Replay`] for that).
use super::{ParseContext, ParseMatch, ParseResult, Parser, Span};

const KEY_PREFIX: &str = "\u{0}unlaxer.selection:";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Selection {
    Choice(usize),
    Order(Vec<usize>),
}

fn key(id: &str) -> String {
    format!("{KEY_PREFIX}{id}")
}

impl ParseContext<'_> {
    /// Java `Choice` with its `ChoiceCommitAction`: try `alternatives` in order, and on the
    /// first success record its index under `id`. A committed or labeled failure, or a
    /// resource failure, ends the choice as in an ordinary choice.
    pub fn parse_recorded_choice<P: Parser>(
        &mut self,
        id: &str,
        alternatives: &[P],
    ) -> ParseResult {
        self.transaction(|context| {
            let mut last = None;
            for (index, alternative) in alternatives.iter().enumerate() {
                match context.parse(alternative) {
                    Ok(found) => {
                        context.set_state(key(id), Selection::Choice(index));
                        return Ok(found);
                    }
                    Err(error) if context.selection_aborted() => return Err(error),
                    Err(error) => last = Some(error),
                }
            }
            Err(last.unwrap_or_else(|| context.error("recorded choice alternative")))
        })
    }

    /// Java `MatchedChoiceParser`: parse the alternative that the choice recorded under `id`
    /// selected. Fails without consuming input when no selection is recorded.
    pub fn parse_matched_choice<P: Parser>(&mut self, id: &str, alternatives: &[P]) -> ParseResult {
        match self.selection(id) {
            Some(Selection::Choice(index)) if index < alternatives.len() => {
                self.parse(&alternatives[index])
            }
            _ => Err(self.error(&format!("selected choice {id}"))),
        }
    }

    /// Java `NonOrdered` with its `NonOrderedCommitAction`: match every child once, each
    /// time taking the first unused child that matches, and record the order under `id`.
    /// Failed candidates roll back; an earlier selection is never revised.
    pub fn parse_recorded_non_ordered<P: Parser>(
        &mut self,
        id: &str,
        children: &[P],
    ) -> ParseResult {
        self.transaction(|context| {
            let start = context.position();
            let mut selected = vec![false; children.len()];
            let mut order = Vec::with_capacity(children.len());
            let mut result = ParseMatch::empty(Span { start, end: start });
            for _ in 0..children.len() {
                let mut last = None;
                for (index, child) in children.iter().enumerate() {
                    if selected[index] {
                        continue;
                    }
                    match context.parse(child) {
                        Ok(found) => {
                            selected[index] = true;
                            order.push(index);
                            append(&mut result, found);
                            last = None;
                            break;
                        }
                        Err(error) if context.selection_aborted() => return Err(error),
                        Err(error) => last = Some(error),
                    }
                }
                if let Some(error) = last {
                    return Err(error);
                }
            }
            result.span.end = context.position();
            context.set_state(key(id), Selection::Order(order));
            Ok(result)
        })
    }

    /// Java `MatchedNonOrderedParser`: parse the children in the order recorded under `id`,
    /// as a sequence. Fails without consuming input when no order is recorded or it is empty.
    pub fn parse_matched_order<P: Parser>(&mut self, id: &str, children: &[P]) -> ParseResult {
        let order = match self.selection(id) {
            Some(Selection::Order(order))
                if !order.is_empty() && order.iter().all(|&index| index < children.len()) =>
            {
                order
            }
            _ => return Err(self.error(&format!("selected order {id}"))),
        };
        self.transaction(|context| {
            let start = context.position();
            let mut result = ParseMatch::empty(Span { start, end: start });
            for index in order {
                let found = context.parse(&children[index])?;
                append(&mut result, found);
            }
            result.span.end = context.position();
            Ok(result)
        })
    }

    /// The alternative index recorded under `id` in the current transactional state.
    pub fn selected_choice(&self, id: &str) -> Option<usize> {
        match self.state::<Selection>(&key(id))? {
            Selection::Choice(index) => Some(*index),
            Selection::Order(_) => None,
        }
    }

    /// The child order recorded under `id` in the current transactional state.
    pub fn selected_order(&self, id: &str) -> Option<&[usize]> {
        match self.state::<Selection>(&key(id))? {
            Selection::Order(order) => Some(order),
            Selection::Choice(_) => None,
        }
    }

    fn selection(&self, id: &str) -> Option<Selection> {
        self.state::<Selection>(&key(id)).cloned()
    }

    /// A committed or labeled failure, or a resource failure, is not caught by a choice.
    fn selection_aborted(&self) -> bool {
        self.raised.is_some() || self.resource_failure.is_some()
    }
}

fn append(result: &mut ParseMatch, found: ParseMatch) {
    result.nodes.extend(found.nodes);
    result.captures.extend(found.captures);
}
