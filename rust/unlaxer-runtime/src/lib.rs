//! Experimental UBNF structural subset. No JVM, unsafe code, or external dependencies.
use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, Hasher};
use std::rc::Rc;
use std::sync::Arc;

pub mod call_inference;
pub mod cancellation;
pub mod capture_tree;
pub mod cst;
pub mod diagnostic_format;
pub mod editor;
pub mod editor_cst;
pub mod editor_queries;
pub mod embedded;
mod first;
pub mod grapheme;
pub mod incremental;
pub mod language_profile;
pub mod language_queries;
mod layout;
pub mod lexical;
pub mod lexing;
mod long_code_fence;
pub mod mapping;
pub mod matched_tokens;
#[cfg(test)]
mod memo_retention_tests;
pub mod names;
pub mod pipeline;
pub mod provider_process;
pub mod provider_protocol;
pub mod recipes;
pub mod rule_names;
mod rule_stack;
mod scope;
pub mod selection;
pub mod semantic;
pub mod semantic_predicates;
pub mod semantic_project;
pub mod semantic_queries;
pub mod semantic_query_cache;
pub mod semantic_rename;
pub mod semantic_rules;
pub mod shared_calls;
pub mod source;
pub mod source_edits;
pub mod suggest;
pub mod token;
pub mod token_trace;
pub mod type_system;
mod unicode_case_data;
mod unicode_grapheme_data;
mod unicode_xid;
pub use first::PredictiveChoiceMetrics;
#[doc(hidden)]
pub use first::{set_candidate_exclusion_for_current_thread, CandidateExclusion};
pub use first::{FirstSet, FirstSets};
pub use rule_names::{RuleNameError, RuleNames};
pub use rule_stack::{RuleFrame, RuleStack, RuleStackDiagnostic, RULE_STACK_LIMIT};
pub use scope::{
    environment, tree as scope_tree, Declaration, ReferenceInfo, RuleEffects, ScopeMode,
    ScopeStore, Severity, SymbolDiagnostic, SymbolInfo,
};

/// Half-open Unicode scalar (code-point) offsets, not UTF-8 bytes or UTF-16 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// Reserved CST rule ID for a text-projection boundary, never an index into grammar rules.
/// The node retains its original children; mappers should project its span as text.
pub const TEXT_VALUE_RULE: usize = usize::MAX;

/// Reserved CST rule ID for a scalar mixed-value capture boundary.
/// A mapper may collapse a nonempty all-text projection to this complete source span.
pub const VALUE_BOUNDARY_RULE: usize = usize::MAX - 1;

/// Reserved CST rule ID for a successfully recovered invalid source region.
/// Recovery nodes are not grammar rules or typed AST values.
pub const RECOVERY_ERROR_RULE: usize = usize::MAX - 2;

/// Reserved rule ID for an explicit Classic terminal, never a grammar-rule index.
pub const TOKEN_LEAF_RULE: usize = usize::MAX - 3;
/// Reserved rule ID for a Classic collecting boundary.
pub const TOKEN_META_RULE: usize = usize::MAX - 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryMode {
    /// Resume after the nearest sync token, consuming that token.
    Sync,
    /// Resume immediately before the nearest known following token.
    BeforeSync,
    /// Resume before a following token, or consume one scalar if none is known.
    Skip,
}

/// A committed recovery event, retained with the CST rather than a fatal parse error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryDiagnostic {
    /// Half-open Unicode-scalar span of the consumed invalid region.
    pub span: Span,
    pub message: &'static str,
    /// CST node carrying `RECOVERY_ERROR_RULE` and this event's span.
    pub node: usize,
}

/// Layout markers of #1113: INDENT, DEDENT and NEWLINE of an `@indentation: enabled` grammar
/// (docs/indentation.md) and ASI of an `@automaticSemicolon: enabled` grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Indentation {
    /// The next line is strictly deeper than the current level; opens that level.
    Indent,
    /// Zero width: the next line (or the end of input) returns to an enclosing level; closes one.
    Dedent,
    /// The next line continues the current level, or the input ends at the base level.
    Newline,
    /// ASI of an `@automaticSemicolon: enabled` grammar (docs/automatic-semicolon.md): the next
    /// token starts a later line, is `}` or is the end of input. Stateless.
    AutomaticSemicolon,
}

impl Indentation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Indent => "INDENT",
            Self::Dedent => "DEDENT",
            Self::Newline => "NEWLINE",
            Self::AutomaticSemicolon => "ASI",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Expr {
    /// An atomic token compiled from a declarative UBNF lexical expression.
    Lexical(&'static str, lexical::LexicalExpression),
    Literal(&'static str),
    /// Java Lexing.LiteralParser: inverted lexical mismatch succeeds without consuming.
    JavaLiteral(&'static str),
    /// Unicode 17.0.0 simple lower(upper(cp)) equality, preserving original text.
    /// No normalization, locale tailoring, or multi-scalar folding. Empty words fail.
    CaseInsensitive(&'static str),
    Number,
    /// Java clang IdentifierParser: ASCII letter/underscore, then ASCII alphanumeric/underscore.
    Identifier,
    /// One Unicode 17 extended grapheme cluster, only at an original-source boundary.
    Grapheme,
    /// tinyexpression CodeStartParser: an atomic line-oriented opening code fence.
    CodeStart,
    /// tinyexpression CodeEndParser: an atomic line-oriented closing code fence.
    CodeEnd,
    /// tinyexpression LongCodeBlockParser: N >= 4 backticks, exact-width closing line.
    LongCodeBlock,
    /// Java single/double-quoted text: backslash followed by any scalar, no escape decoding.
    Quoted(char),
    Rule(usize),
    Sequence(Vec<Expr>),
    /// Match each child occurrence once, greedily choosing the first unused match.
    /// Failed candidates roll back; selected children are never permuted on later failure.
    /// Empty children succeed, nullable children run once, and no trivia is added here.
    NonOrdered(Vec<Expr>),
    Choice(Vec<Expr>),
    /// Try every alternative from the same transactional state and commit the
    /// one that consumes the most input. Equal-length matches keep declaration order.
    LongestChoice(Vec<Expr>),
    /// Choose a nonempty unique maximum; reject ties and counts outside 2..=64.
    UniqueLongestChoice(Vec<Expr>),
    /// Ordered choice that skips alternatives whose conservative FIRST
    /// predictor proves they cannot match. `Any` preserves ordinary choice.
    PredictiveChoice {
        alternatives: Vec<Expr>,
        predictors: Vec<Predictor>,
    },
    Capture(&'static str, Box<Expr>),
    /// CST-only annotation: no binding, source collection, or cursor-policy boundary.
    MetadataCapture(&'static str, Box<Expr>),
    /// Read outer bindings, discard local captures on exit without discarding child results.
    CaptureScope(Box<Expr>),
    /// General owned binding, separate from AST field captures. CST-transparent.
    OwnedCapture(&'static str, Box<Expr>),
    /// Replay a general owned binding at the current input cursor.
    Replay(&'static str),
    /// Classic MatchOnly: publish matched tokens/cursor, restore owned semantic state.
    MatchOnly(Box<Expr>),
    /// Toggle leaf inversion; unlike PEG not_ahead, this can consume input.
    InvertMatch(Box<Expr>),
    /// Preserve token kind and stop inherited leaf inversion.
    StopInvert(Box<Expr>),
    /// Force the exact Consumed kind, preserving inherited leaf inversion.
    StopConsume(Box<Expr>),
    /// Wrap successful child nodes in a text-projection boundary without changing parsing.
    TextValue(Box<Expr>),
    /// Preserve a scalar mixed-value capture span without deciding text versus node.
    ValueBoundary(Box<Expr>),
    /// Explicit nested capture CST boundary; existing flat Capture remains unchanged.
    CaptureBoundary(capture_tree::Kind, Box<Expr>),
    /// AST field boundary: validate input provenance before Classic collection.
    InputCaptureBoundary(capture_tree::Kind, Box<Expr>),
    /// Apply rule-local symbol effects to this child's captures after a successful parse.
    RuleEffects {
        child: Box<Expr>,
        effects: RuleEffects,
    },
    /// Compare completed captures from this child, without changing syntax acceptance.
    /// Syntax predicate over an explicit immutable name snapshot.
    NamePredicate {
        child: Box<Expr>,
        snapshot: &'static str,
        version: &'static str,
        capture: &'static str,
        kind: &'static str,
    },
    /// Entry boundary: unresolved names cannot become discarded-alternative success.
    NameResolutionScope {
        child: Box<Expr>,
        requirements: Vec<names::Requirement>,
    },
    /// Caller-registered pure postcondition over the child's original matched text (#1006).
    /// CST-transparent; `false` is an ordinary failure that rolls the child back.
    SemanticPredicate {
        child: Box<Expr>,
        name: &'static str,
    },
    /// Entry boundary: every declared predicate is registered before any body runs, so a
    /// missing binding or callback error cannot become discarded-alternative success.
    SemanticPredicateScope {
        child: Box<Expr>,
        requirements: Vec<&'static str>,
    },
    CaptureEquality {
        child: Box<Expr>,
        name: &'static str,
    },
    /// Apply a local trivia policy to sequence boundaries, restoring the caller afterwards.
    LexicalTriviaScope {
        child: Box<Expr>,
        definition: lexical::LexicalExpression,
    },
    LexicalContextScope {
        child: Box<Expr>,
        terminals: Arc<[lexing::Terminal]>,
    },
    /// Layout marker of an `@indentation: enabled` grammar (#1113).
    Indentation(Indentation),
    /// Block rule boundary: restores the caller's indentation stack on every exit.
    IndentationScope(Box<Expr>),
    TriviaScope {
        child: Box<Expr>,
        whitespace: bool,
        /// Java `CPPComment` only (`//` up to CR / LF / EOF), a global `@comment` (#712).
        line_comments: bool,
    },
    Optional(Box<Expr>),
    /// Java Occurs retains a failed direct consuming atom's match-cursor reset.
    JavaOptional(Box<Expr>),
    Repeat {
        child: Box<Expr>,
        min: usize,
        max: Option<usize>,
    },
    /// Explicit historical Java Zero/LazyZero: probe once and accept no matches.
    /// Unlike a bounded zero repetition this can inspect and reset the match cursor.
    ZeroMatch(Box<Expr>),
    /// Java Occurs counts a successful zero-consumption child once, then stops.
    JavaRepeat {
        child: Box<Expr>,
        min: usize,
        max: Option<usize>,
    },
    /// Java Occurs with a terminator (`ChildOccursWithTerminator`, `LazyOccurs`). Before
    /// every body attempt the terminator runs in its own transaction with default Classic
    /// arguments (consumed, not inverted). A match ends the repetition and is committed
    /// only under a consuming parent kind; otherwise the terminator is rolled back.
    JavaTerminatedRepeat {
        child: Box<Expr>,
        terminator: Box<Expr>,
        min: usize,
        max: Option<usize>,
    },
    Lookahead {
        child: Box<Expr>,
        positive: bool,
    },
    /// Java `Not(child)`: a negative assertion whose child runs match-only with the inherited
    /// Classic inversion (#853). [`Expr::not_ahead`] is Java `PegLookahead`, which resets it.
    JavaNot(Box<Expr>),
    Any,
    Eof,
    Empty,
    CharRange(char, char),
    /// One scalar recognized by a custom terminal, with inherited Classic arguments.
    /// The callback may read external state, so FIRST and memoization are conservative.
    Character {
        label: &'static str,
        predicate: fn(char) -> bool,
    },
    Except(&'static str),
    Until(&'static str),
    /// UBNF/Java predicates use a separate, advancing match-only cursor.
    JavaLookahead {
        pattern: &'static str,
        positive: bool,
    },
    /// Java EMPTY optionally matches one scalar without consuming it.
    JavaEmpty,
    /// Java `WordParser("")`: never matches, even inverted, and expects the empty word.
    /// Generated for UBNF `''`; unlike PEG `Literal("")`, which always succeeds.
    JavaEmptyWord,
    /// Java lexical `LiteralParser("")`, generated for `''` in token-stream or lexical-context
    /// grammars: zero-width success. Classic adds an empty token; inverted use fails.
    JavaEmptyLiteral,
    /// Java UNTIL succeeds at EOF even if its non-consuming terminator is absent.
    JavaUntil(&'static str),
    Error(&'static str),
    /// Recover after a failed child parse, keeping a CST marker for skipped source.
    Recovery {
        child: Box<Expr>,
        mode: RecoveryMode,
        tokens: Vec<&'static str>,
        message: &'static str,
    },
    /// Cut (#700): the child's ordinary failure becomes a committed error raised at this
    /// operator's start. Only [`Expr::Recovery`] or the outermost parse catches it.
    /// CST-transparent; labeled or committed child failures pass through unchanged.
    Commit {
        child: Box<Expr>,
        message: &'static str,
    },
    /// Labeled failure (#700): the child's ordinary failure becomes a failure labeled
    /// `label`, raised at this operator's start. Only [`Expr::CatchLabels`] naming the
    /// label catches it. CST-transparent; raised child failures pass through unchanged.
    Label {
        child: Box<Expr>,
        label: &'static str,
    },
    /// Catch labeled failures (#700), scomb's `|~`: when `child` raises one of `labels`,
    /// restore the start state and parse `alternative` from the same position.
    CatchLabels {
        child: Box<Expr>,
        alternative: Box<Expr>,
        labels: Vec<&'static str>,
    },
    /// Undeclared custom parser: Auto uses Detailed. For intermediate reads see [`ParseContext::failure`].
    Custom(fn(&mut ParseContext<'_>) -> ParseResult),
    /// Custom parser with a caller-supplied contract for automatic diagnostics.
    /// Deferred diagnostics require `reads_diagnostics: false` and `replayable: true`.
    /// The contract includes nested parsers and external effects: changing diagnostic
    /// recording must not affect acceptance, CST, captures, scopes or user state, and
    /// a fresh-context retry must reproduce the result without harmful repeated effects.
    /// These flags do not declare memoization safety; custom parsers remain memo-unsafe.
    CustomWith {
        parser: fn(&mut ParseContext<'_>) -> ParseResult,
        reads_diagnostics: bool,
        replayable: bool,
    },
    Backreference(&'static str),
}

#[derive(Debug, Clone)]
pub enum Predictor {
    Any,
    Literal(&'static str),
    Number,
    Identifier,
    Quoted(char),
    OneOf(Vec<Predictor>),
}

impl Predictor {
    fn matches(&self, raw: &str, after_trivia: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Literal(value) => raw.starts_with(value) || after_trivia.starts_with(value),
            Self::Number => number_may_start(raw) || number_may_start(after_trivia),
            Self::Identifier => identifier_may_start(raw) || identifier_may_start(after_trivia),
            Self::Quoted(quote) => raw.starts_with(*quote) || after_trivia.starts_with(*quote),
            Self::OneOf(values) => values.iter().any(|value| value.matches(raw, after_trivia)),
        }
    }
}

fn number_may_start(value: &str) -> bool {
    let bytes = value.as_bytes();
    let offset = usize::from(
        bytes
            .first()
            .is_some_and(|byte| matches!(byte, b'+' | b'-')),
    );
    bytes.get(offset).is_some_and(u8::is_ascii_digit)
        || (bytes.get(offset) == Some(&b'.')
            && bytes.get(offset + 1).is_some_and(u8::is_ascii_digit))
}

fn identifier_may_start(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
}

/// Reusable combinators. These build the same rule expressions used by generated parsers.
impl Expr {
    /// A pinned Unicode 17 simple case-insensitive word. Empty words fail to parse.
    pub fn case_insensitive(text: &'static str) -> Self {
        Self::CaseInsensitive(text)
    }

    pub fn literal(text: &'static str) -> Self {
        Self::Literal(text)
    }
    pub fn character(label: &'static str, predicate: fn(char) -> bool) -> Self {
        Self::Character { label, predicate }
    }
    pub fn sequence(elements: impl IntoIterator<Item = Self>) -> Self {
        Self::Sequence(elements.into_iter().collect())
    }
    pub fn choice(alternatives: impl IntoIterator<Item = Self>) -> Self {
        Self::Choice(alternatives.into_iter().collect())
    }
    /// Java NonOrdered semantics; this is unrelated to UBNF trivia `@interleave`.
    pub fn non_ordered(children: impl IntoIterator<Item = Self>) -> Self {
        Self::NonOrdered(children.into_iter().collect())
    }
    pub fn longest_choice(alternatives: impl IntoIterator<Item = Self>) -> Self {
        Self::LongestChoice(alternatives.into_iter().collect())
    }
    pub fn unique_longest_choice(alternatives: impl IntoIterator<Item = Self>) -> Self {
        Self::UniqueLongestChoice(alternatives.into_iter().collect())
    }
    pub fn predictive_choice(alternatives: impl IntoIterator<Item = (Predictor, Self)>) -> Self {
        let (predictors, alternatives) = alternatives.into_iter().unzip();
        Self::PredictiveChoice {
            alternatives,
            predictors,
        }
    }
    /// Match tinyexpression's opening code fence without applying grammar trivia between parts.
    pub fn code_start() -> Self {
        Self::CodeStart
    }
    /// Match tinyexpression's closing code fence without applying grammar trivia between parts.
    pub fn code_end() -> Self {
        Self::CodeEnd
    }

    pub fn long_code_block() -> Self {
        Self::LongCodeBlock
    }
    pub fn then(self, next: Self) -> Self {
        Self::sequence([self, next])
    }
    pub fn or(self, alternative: Self) -> Self {
        Self::choice([self, alternative])
    }
    pub fn optional(self) -> Self {
        Self::Optional(Box::new(self))
    }
    pub fn optional_java(self) -> Self {
        Self::JavaOptional(Box::new(self))
    }
    pub fn repeat(self, min: usize, max: Option<usize>) -> Self {
        Self::Repeat {
            child: Box::new(self),
            min,
            max,
        }
    }
    pub fn zero_or_more(self) -> Self {
        self.repeat(0, None)
    }
    pub fn zero_match(self) -> Self {
        Self::ZeroMatch(Box::new(self))
    }
    pub fn repeat_java(self, min: usize, max: Option<usize>) -> Self {
        Self::JavaRepeat {
            child: Box::new(self),
            min,
            max,
        }
    }
    /// Java `Repeat#newWithTerminator` / `ZeroOrMore(inner, terminator)`: consult
    /// `terminator` before each body attempt, see [`Expr::JavaTerminatedRepeat`].
    /// `WildCardStringTerminatorParser(t)` is `Expr::Any.repeat_java_until(t.match_only(), 0, None)`.
    pub fn repeat_java_until(self, terminator: Self, min: usize, max: Option<usize>) -> Self {
        Self::JavaTerminatedRepeat {
            child: Box::new(self),
            terminator: Box::new(terminator),
            min,
            max,
        }
    }
    pub fn one_or_more(self) -> Self {
        self.repeat(1, None)
    }
    pub fn capture(self, name: &'static str) -> Self {
        Self::Capture(name, Box::new(self))
    }
    /// Capture this child's actual source in the separate general owned binding store.
    pub fn capture_owned(self, name: &'static str) -> Self {
        Self::OwnedCapture(name, Box::new(self))
    }
    /// Read through outer captures and discard definitions made by this child.
    pub fn capture_scope(self) -> Self {
        Self::CaptureScope(Box::new(self))
    }

    /// Preserve this expression's consumed source as one text value, including trivia.
    /// Inner nodes/captures remain available; no quote stripping or text decoding occurs.
    pub fn text_value(self) -> Self {
        Self::TextValue(Box::new(self))
    }
    /// Preserve a mixed scalar/optional capture boundary; parsing remains transparent.
    pub fn value_boundary(self) -> Self {
        Self::ValueBoundary(Box::new(self))
    }
    pub fn lexical_context_scope(self, terminals: Vec<lexing::Terminal>) -> Self {
        Self::LexicalContextScope {
            child: Box::new(self),
            terminals: terminals.into(),
        }
    }

    /// Restore the caller's indentation stack after this block rule body (#1113).
    pub fn indentation_scope(self) -> Self {
        Self::IndentationScope(Box::new(self))
    }

    pub fn lexical_trivia_scope(self, definition: lexical::LexicalExpression) -> Self {
        Self::LexicalTriviaScope {
            child: Box::new(self),
            definition,
        }
    }
    pub fn trivia_scope(self, whitespace: bool) -> Self {
        Self::TriviaScope {
            child: Box::new(self),
            whitespace,
            line_comments: false,
        }
    }
    /// Sequence boundaries skip only Java `CPPComment`s; line terminators stay significant.
    pub fn line_comment_scope(self) -> Self {
        Self::TriviaScope {
            child: Box::new(self),
            whitespace: false,
            line_comments: true,
        }
    }
    pub fn rule_effects(self, effects: RuleEffects) -> Self {
        Self::RuleEffects {
            child: Box::new(self),
            effects,
        }
    }
    /// Compare this child's own named captures after parsing, retaining semantic errors.
    pub fn compare_captures(name: &'static str, child: Self) -> Self {
        Self::CaptureEquality {
            child: Box::new(child),
            name,
        }
    }
    /// Wrap an expression with an error-recovery strategy. Empty tokens fail closed at parse time.
    pub fn recover(
        self,
        mode: RecoveryMode,
        tokens: impl IntoIterator<Item = &'static str>,
        message: &'static str,
    ) -> Self {
        Self::Recovery {
            child: Box::new(self),
            mode,
            tokens: tokens.into_iter().collect(),
            message,
        }
    }
    pub fn ahead(self) -> Self {
        Self::Lookahead {
            child: Box::new(self),
            positive: true,
        }
    }
    pub fn match_only(self) -> Self {
        Self::MatchOnly(Box::new(self))
    }
    pub fn invert_match(self) -> Self {
        Self::InvertMatch(Box::new(self))
    }
    pub fn stop_invert(self) -> Self {
        Self::StopInvert(Box::new(self))
    }
    pub fn stop_consume(self) -> Self {
        Self::StopConsume(Box::new(self))
    }
    pub fn not_ahead(self) -> Self {
        Self::Lookahead {
            child: Box::new(self),
            positive: false,
        }
    }
    /// Java `Not(child)`, see [`Expr::JavaNot`].
    pub fn java_not(self) -> Self {
        Self::JavaNot(Box::new(self))
    }
    /// Cut with the default message, see [`Expr::Commit`].
    pub fn commit(self) -> Self {
        self.commit_with(DEFAULT_COMMIT_MESSAGE)
    }
    /// Cut with an explicit message, see [`Expr::Commit`].
    pub fn commit_with(self, message: &'static str) -> Self {
        Self::Commit {
            child: Box::new(self),
            message,
        }
    }
    /// Labeled failure, see [`Expr::Label`].
    pub fn label(self, label: &'static str) -> Self {
        Self::Label {
            child: Box::new(self),
            label,
        }
    }
    /// Catch labeled failures, see [`Expr::CatchLabels`].
    pub fn catch_labels(
        self,
        alternative: Self,
        labels: impl IntoIterator<Item = &'static str>,
    ) -> Self {
        Self::CatchLabels {
            child: Box::new(self),
            alternative: Box::new(alternative),
            labels: labels.into_iter().collect(),
        }
    }
    pub fn separated_by(self, separator: Self) -> Self {
        Self::sequence([self.clone(), separator.then(self).zero_or_more()])
    }
    /// Classic separated list: require the first item, then count a successful
    /// no-progress separator/item tail once and stop, matching Java Occurs.
    /// The existing [`Self::separated_by`] retains its pure PEG repeat contract.
    pub fn separated_by_java(self, separator: Self) -> Self {
        Self::sequence([self.clone(), separator.then(self).repeat_java(0, None)])
    }
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub name: &'static str,
    pub expression: Expr,
}

/// Immutable grammar graph shared across parses.
///
/// Generated parsers keep one of these in a `OnceLock`. Cloning this value only
/// increments the `Arc` reference count; parser cursors, captures, CST nodes,
/// diagnostics, scopes and user state remain owned by each [`ParseContext`].
pub type SharedGrammar = Arc<[Rule]>;

/// Parse-local memoization policy. The default preserves the historical behavior.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Memoization {
    #[default]
    Off,
    /// Cache failures for context-independent rules and successes for their statically
    /// pure subset. The historical variant name is retained for compatibility.
    /// Explicit Classic modes retain their kind/inversion in the key. Opt-in
    /// token tracing does not replay successes.
    SafeFailures,
}

/// Syntax-failure recording policy, independent of semantic diagnostics and memoization.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Diagnostics {
    /// Resolve once when preparing a full-input parse: use `DetailedOnFailure` if
    /// every custom parser declares diagnostic independence and replayability,
    /// otherwise `Detailed`. Direct [`ParseContext`] construction uses `Detailed`.
    #[default]
    Auto,
    /// Record speculative failures throughout parsing, including successful parses.
    Detailed,
    /// Skip syntax-failure recording on the first pass. Full-input parsing functions
    /// retry failures with `Detailed` in a fresh context and return that diagnostic.
    /// Direct [`ParseContext`] operations do not retry and retain empty diagnostics.
    ///
    /// Only use with parsers whose acceptance does not depend on diagnostics and
    /// which can safely run again: custom callbacks and external effects may run twice.
    DetailedOnFailure,
}

/// Default for [`ParseOptions::longest_choice_attempt_limit`], equal to Java's
/// `ParseOptions.DEFAULT_LONGEST_CHOICE_ATTEMPT_LIMIT` (#1029, #1030).
pub const DEFAULT_LONGEST_CHOICE_ATTEMPT_LIMIT: u32 = 1 << 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParseOptions {
    pub memoization: Memoization,
    pub diagnostics: Diagnostics,
    /// Explicit debugging metadata; ordinary parsing retains no terminal trace.
    pub token_trace: Option<token_trace::Limits>,
    /// Classic token-mode longest choices re-run the winner like Java. Trials and that
    /// replay of one choice at one start offset within an outermost call are limited;
    /// `None` uses [`DEFAULT_LONGEST_CHOICE_ATTEMPT_LIMIT`]. Full-input entries keep the
    /// winner's state instead of re-running it and are not charged (#1030).
    pub longest_choice_attempt_limit: Option<std::num::NonZeroU32>,
    /// Records `token_trace` for editor coloring instead of Java trace parity: terminals
    /// without a trace contract are left out rather than failing the trace, and a lexical
    /// literal has its own label, `LiteralParser` (#1063).
    pub editor_token_trace: bool,
}

impl ParseOptions {
    pub const fn with_memoization(memoization: Memoization) -> Self {
        Self {
            memoization,
            diagnostics: Diagnostics::Auto,
            token_trace: None,
            longest_choice_attempt_limit: None,
            editor_token_trace: false,
        }
    }

    /// Sets the per-choice, per-offset limit of Classic longest-choice trials and replays.
    pub const fn with_longest_choice_attempt_limit(mut self, limit: std::num::NonZeroU32) -> Self {
        self.longest_choice_attempt_limit = Some(limit);
        self
    }

    /// The effective Classic longest-choice attempt limit.
    pub const fn longest_choice_attempt_limit(&self) -> u32 {
        match self.longest_choice_attempt_limit {
            Some(limit) => limit.get(),
            None => DEFAULT_LONGEST_CHOICE_ATTEMPT_LIMIT,
        }
    }

    /// Opts into bounded committed terminal metadata without changing the CST.
    pub const fn with_token_trace(mut self, limits: token_trace::Limits) -> Self {
        self.token_trace = Some(limits);
        self
    }

    /// Opts into the terminal trace used for editor coloring; see [`Self::editor_token_trace`].
    pub const fn with_editor_token_trace(mut self, limits: token_trace::Limits) -> Self {
        self.token_trace = Some(limits);
        self.editor_token_trace = true;
        self
    }

    /// Selects syntax diagnostics without changing the memoization policy.
    pub const fn with_diagnostics(mut self, diagnostics: Diagnostics) -> Self {
        self.diagnostics = diagnostics;
        self
    }
}

/// Converts an owned rule graph into the representation accepted by the shared
/// parsing APIs. This allocation is intended to happen once per generated grammar.
pub fn share_grammar(rules: Vec<Rule>) -> SharedGrammar {
    Arc::from(rules)
}

#[derive(Debug, Clone)]
pub struct Capture {
    pub name: &'static str,
    pub span: Span,
    pub nodes: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct Node {
    /// Grammar-local rule index or a reserved CST boundary/terminal constant:
    /// [`TEXT_VALUE_RULE`], [`VALUE_BOUNDARY_RULE`], [`RECOVERY_ERROR_RULE`],
    /// [`TOKEN_LEAF_RULE`] or [`TOKEN_META_RULE`].
    pub rule: usize,
    pub span: Span,
    pub children: Vec<usize>,
    pub captures: Vec<Capture>,
}

/// Owns the input and a flat CST arena; retained trees have no global mutable state.
#[derive(Debug, Clone)]
pub struct Tree {
    pub source: String,
    pub nodes: Vec<Node>,
    pub root: usize,
    byte_offsets: Vec<usize>,
    scopes: ScopeStore,
    recoveries: Vec<RecoveryDiagnostic>,
    tokens: token::Store,
}

impl Tree {
    /// Validate public CST fields against the owned source before traversing a caller-supplied tree.
    /// Parser-produced arenas are postorder; rejecting forward references also rejects cycles.
    pub fn validate_structure(&self) -> Result<(), &'static str> {
        if self.root >= self.nodes.len()
            || self.byte_offsets.iter().copied().ne(self
                .source
                .char_indices()
                .map(|(offset, _)| offset)
                .chain(std::iter::once(self.source.len())))
        {
            return Err("invalid CST source or root");
        }
        let length = self.byte_offsets.len() - 1;
        let valid_span = |span: Span| span.start <= span.end && span.end <= length;
        for (id, node) in self.nodes.iter().enumerate() {
            if !valid_span(node.span)
                || node.children.iter().any(|&child| child >= id)
                || node.captures.iter().any(|capture| {
                    !valid_span(capture.span) || capture.nodes.iter().any(|&child| child >= id)
                })
            {
                return Err("invalid CST span, edge or cycle");
            }
        }
        Ok(())
    }
    /// Recovery events reachable from this tree's selected root only.
    pub fn recoveries(&self) -> &[RecoveryDiagnostic] {
        &self.recoveries
    }
    /// Owned semantic metadata as of tree creation, independent of subsequent context changes.
    pub fn scopes(&self) -> &ScopeStore {
        &self.scopes
    }
    pub fn text(&self, span: Span) -> &str {
        &self.source[self.byte_offsets[span.start]..self.byte_offsets[span.end]]
    }
}

/// Default message of a committed error declared without one.
pub const DEFAULT_COMMIT_MESSAGE: &str = "unexpected input";

/// The two non-ordinary failure kinds (#700).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RaisedKind {
    /// Committed (cut) error: no choice, optional, repetition or assertion catches it.
    Commit,
    /// Labeled failure: only [`Expr::CatchLabels`] naming the label catches it.
    Label,
}

/// A committed error or labeled failure raised by [`Expr::Commit`] / [`Expr::Label`].
/// Position and message are structural; memoization and diagnostics policy never change them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RaisedFailure {
    pub kind: RaisedKind,
    /// The label of a labeled failure; `None` for a committed error.
    pub label: Option<&'static str>,
    /// Reported message; a labeled failure reports its label.
    pub message: &'static str,
    /// Code-point offset of the active cursor where the raising operator started.
    pub offset: usize,
}

impl RaisedFailure {
    /// The final parse error: this failure's offset and message.
    pub fn error(&self) -> ParseError {
        ParseError {
            offset: self.offset,
            expected: vec![self.message.to_owned()],
        }
    }
    /// Stable [`ParseDiagnostic::kind`] for an uncaught raised failure.
    pub fn diagnostic_kind(&self) -> &'static str {
        match self.kind {
            RaisedKind::Commit => "commit",
            RaisedKind::Label => "label",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub offset: usize,
    pub expected: Vec<String>,
}

/// Human-readable expected candidates (#750): the empty literal `''` (Java's `WordParser("")`)
/// is shown as `''`, as Java displays it; the stored value stays `""`. Other candidates as is.
pub fn display_expected(expected: &[String], separator: &str) -> String {
    expected
        .iter()
        .map(|candidate| {
            if candidate.is_empty() {
                "''"
            } else {
                candidate.as_str()
            }
        })
        .collect::<Vec<_>>()
        .join(separator)
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "at code point {}: expected {}",
            self.offset,
            display_expected(&self.expected, ", ")
        )
    }
}
impl std::error::Error for ParseError {}

/// Full-input validation with a stable category and backend-native farthest-failure hints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseDiagnostic {
    pub kind: &'static str,
    pub offset: usize,
    pub expected: Vec<String>,
    /// The farthest syntax failure. With kind `resource_limit` it is the farthest syntax
    /// failure found before the limit when that lies past the limit's `offset`, and otherwise
    /// the limit itself (#1194).
    pub farthest: ParseError,
}

impl ParseDiagnostic {
    /// The single error of the [`ParseError`] entry points such as [`parse`]: the farthest
    /// failure, except that a resource limit or a cancellation is never replaced by one.
    pub fn into_error(self) -> ParseError {
        if matches!(self.kind, "resource_limit" | "cancelled") {
            return ParseError {
                offset: self.offset,
                expected: self.expected,
            };
        }
        self.farthest
    }

    pub fn canonical_json(&self) -> String {
        let expected = self
            .expected
            .iter()
            .map(|s| json_string(s))
            .collect::<Vec<_>>()
            .join(",");
        let farthest = self
            .farthest
            .expected
            .iter()
            .map(|s| json_string(s))
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"kind\":{},\"offset\":{},\"expected\":[{}],\"farthestOffset\":{},\"farthestExpected\":[{}]}}",
            json_string(self.kind), self.offset, expected, self.farthest.offset, farthest)
    }
}

impl std::fmt::Display for ParseDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} at code point {}: expected {}",
            self.kind,
            self.offset,
            display_expected(&self.expected, ", ")
        )
    }
}
impl std::error::Error for ParseDiagnostic {}

/// Matches Java String.strip / Character.isWhitespace (not Rust's broader trim set).
pub fn strip_capture(text: &str) -> &str {
    text.trim_matches(|c| {
        matches!(c,
            '\u{0009}'..='\u{000d}' | '\u{001c}'..='\u{0020}' | '\u{1680}' |
            '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}' | '\u{2028}' | '\u{2029}' |
            '\u{205f}' | '\u{3000}'
        )
    })
}

/// Java generated mapper's String.strip followed by single-quote removal.
/// Double quotes and backslash escapes stay literal; CST/capture text stays untouched.
pub fn java_capture_text(text: &str) -> &str {
    let text = strip_capture(text);
    if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

#[derive(Default)]
struct Fragment {
    nodes: Vec<usize>,
    captures: Vec<Capture>,
    source: Option<Box<FragmentSource>>,
}

#[derive(Debug, Clone)]
struct FragmentSource {
    // owned capture の値と @f の入力由来検査に使う、commit 済み原文と異なる Parsed 原文。
    parsed_source: Option<Box<FragmentSource>>,
    span: Span,
    kind: token::TokenKind,
    classic: bool,
    generated: bool,
    // 投影原文のときだけ間接化し、通常 source の allocation も master と同じ40 Bに保つ。
    text: Option<Box<Arc<str>>>,
}

/// Moves `from` to the end of `to`, taking over its allocation when `to` is empty. Most lists of a
/// tree hold one element: growing an empty `Vec` would reserve four and copy (#211).
fn append_exact<T>(to: &mut Vec<T>, from: &mut Vec<T>) {
    if to.is_empty() {
        *to = std::mem::take(from);
    } else {
        to.append(from);
    }
}

impl Fragment {
    fn parsed_source(&self) -> Option<&FragmentSource> {
        self.source
            .as_ref()
            .map(|source| source.parsed_source.as_deref().unwrap_or(source))
    }

    fn clear_parsed_source(&mut self) {
        if let Some(source) = self.source.as_mut() {
            source.parsed_source = None;
        }
    }
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Fragment>() == 56);
    assert!(std::mem::size_of::<FragmentSource>() == 40);
};

/// Shared entry point for handwritten and generated parsers. Use context.parse(parser)
/// when calling a custom implementation so failed calls roll back transactional state.
/// Inside a grammar callback, success diagnostics can lag Java until the enclosing entry
/// returns; see [`ParseContext::failure`]. Reading diagnostics itself has no parse effects.
pub trait Parser {
    fn parse(&self, context: &mut ParseContext<'_>) -> ParseResult;
    /// Classic entry. Existing custom parsers retain transactional failure cleanup;
    /// mode-aware implementations may override this to reproduce leaf cursor effects.
    fn parse_classic(&self, context: &mut ParseContext<'_>) -> ParseResult {
        context.transaction(|context| self.parse(context))
    }
}

pub type ParseResult = Result<ParseMatch, ParseError>;

#[derive(Debug, Clone)]
pub struct ParseMatch {
    pub span: Span,
    pub nodes: Vec<usize>,
    pub captures: Vec<Capture>,
}

impl ParseMatch {
    pub fn empty(span: Span) -> Self {
        Self {
            span,
            nodes: vec![],
            captures: vec![],
        }
    }
    pub fn root_node(&self) -> Option<usize> {
        if self.nodes.len() == 1 {
            Some(self.nodes[0])
        } else {
            None
        }
    }
}

impl Parser for Expr {
    fn parse(&self, context: &mut ParseContext<'_>) -> ParseResult {
        context.parse_expression(self)
    }
    fn parse_classic(&self, context: &mut ParseContext<'_>) -> ParseResult {
        context.parse_expression(self)
    }
}

trait StateValue {
    fn copy_value(&self) -> Box<dyn StateValue>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}
impl<T: Any + Clone> StateValue for T {
    fn copy_value(&self) -> Box<dyn StateValue> {
        Box::new(self.clone())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Default)]
struct StateMap(HashMap<String, Box<dyn StateValue>>);

impl Clone for StateMap {
    fn clone(&self) -> Self {
        Self(
            self.0
                .iter()
                .map(|(key, value)| (key.clone(), value.as_ref().copy_value()))
                .collect(),
        )
    }
}

#[derive(Debug, Clone, Default)]
struct CaptureStore {
    values: HashMap<&'static str, Vec<Span>>,
    journal: Vec<&'static str>,
    checkpoint_depth: usize,
}

impl CaptureStore {
    fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn get(&self, name: &str) -> Option<&Vec<Span>> {
        self.values.get(name)
    }

    fn push(&mut self, name: &'static str, span: Span) {
        if self.checkpoint_depth > 0 {
            self.journal.push(name);
        }
        self.values.entry(name).or_default().push(span);
    }

    fn checkpoint(&mut self) -> usize {
        let mark = self.journal.len();
        self.checkpoint_depth += 1;
        mark
    }

    fn commit_checkpoint(&mut self) {
        debug_assert!(self.checkpoint_depth > 0);
        self.checkpoint_depth -= 1;
        if self.checkpoint_depth == 0 {
            self.journal.clear();
        }
    }

    fn rollback_checkpoint(&mut self, mark: usize) {
        debug_assert!(self.checkpoint_depth > 0);
        debug_assert!(mark <= self.journal.len());
        while self.journal.len() > mark {
            let name = self.journal.pop().expect("journal length checked");
            let remove = {
                let spans = self
                    .values
                    .get_mut(name)
                    .expect("journaled capture must exist");
                spans.pop().expect("journaled capture must have a span");
                spans.is_empty()
            };
            if remove {
                self.values.remove(name);
            }
        }
        self.checkpoint_depth -= 1;
        if self.checkpoint_depth == 0 {
            self.journal.clear();
        }
    }
}

#[derive(Debug, Clone, Default)]
struct OwnedCaptureStore {
    values: HashMap<&'static str, Vec<token::TokenSource>>,
    journal: Vec<&'static str>,
    checkpoint_depth: usize,
}

impl OwnedCaptureStore {
    fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn get(&self, name: &str) -> Option<&Vec<token::TokenSource>> {
        self.values.get(name)
    }

    fn push(&mut self, name: &'static str, source: token::TokenSource) {
        if self.checkpoint_depth > 0 {
            self.journal.push(name);
        }
        self.values.entry(name).or_default().push(source);
    }

    fn checkpoint(&mut self) -> usize {
        let mark = self.journal.len();
        self.checkpoint_depth += 1;
        mark
    }

    fn commit_checkpoint(&mut self) {
        debug_assert!(self.checkpoint_depth > 0);
        self.checkpoint_depth -= 1;
        if self.checkpoint_depth == 0 {
            self.journal.clear();
        }
    }

    fn rollback_checkpoint(&mut self, mark: usize) {
        debug_assert!(self.checkpoint_depth > 0);
        debug_assert!(mark <= self.journal.len());
        while self.journal.len() > mark {
            let name = self.journal.pop().expect("journal length checked");
            let remove = {
                let spans = self
                    .values
                    .get_mut(name)
                    .expect("journaled capture must exist");
                spans.pop().expect("journaled capture must have a source");
                spans.is_empty()
            };
            if remove {
                self.values.remove(name);
            }
        }
        self.checkpoint_depth -= 1;
        if self.checkpoint_depth == 0 {
            self.journal.clear();
        }
    }
}

/// Opt-in counters for ParseContext checkpoint behavior. Payload counters exclude
/// cursor and CST-length scalars, which are always copied inline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CheckpointMetrics {
    pub opened: u64,
    pub committed: u64,
    pub rolled_back: u64,
    pub nonempty_payload_snapshots: u64,
    pub empty_payload_checkpoints: u64,
    /// Deep copies caused by COW payload mutation.
    pub copy_on_write_deep_copies: u64,
    /// Scope undo records created since metrics were enabled, including rolled-back records.
    pub scope_journal_entries: u64,
}

struct Checkpoint {
    match_cursor_policy: MatchCursorPolicy,
    position: usize,
    matched_position: usize,
    nodes: usize,
    metrics_counted: bool,
    captures_journal_mark: usize,
    owned_captures_journal_mark: usize,
    state: Option<Rc<StateMap>>,
    scopes_journal_mark: scope::Checkpoint,
    recoveries: usize,
    tokens: Rc<token::Store>,
    token_trace: token_trace::Mark,
}

struct ChoiceWinner {
    position: usize,
    matched_position: usize,
    node_start: usize,
    nodes: Vec<Node>,
    captures: CaptureStore,
    owned_captures: OwnedCaptureStore,
    state: Rc<StateMap>,
    scopes: ScopeStore,
    recoveries: Vec<RecoveryDiagnostic>,
    fragment: Fragment,
    tokens: Rc<token::Store>,
    token_trace: Option<token_trace::Trace>,
}

/// IDs belong to one context and survive rollback and temporary grammar sessions.
/// Keep the first name inline so a single distinct failure needs no table allocation.
#[derive(Default)]
struct ExpectedNames {
    first: Option<Rc<str>>,
    remaining: Vec<Rc<str>>,
    ids: HashMap<Rc<str>, u32>,
}

impl ExpectedNames {
    fn intern(&mut self, name: &str) -> u32 {
        let Some(first) = &self.first else {
            self.first = Some(Rc::from(name));
            return 0;
        };
        if first.as_ref() == name {
            return 0;
        }
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = u32::try_from(self.remaining.len() + 1).expect("too many expected names");
        let name: Rc<str> = Rc::from(name);
        self.remaining.push(Rc::clone(&name));
        self.ids.insert(name, id);
        id
    }

    fn name(&self, id: u32) -> &str {
        if id == 0 {
            self.first.as_deref().expect("expected name was interned")
        } else {
            &self.remaining[id as usize - 1]
        }
    }

    fn strings(&self, expected: &[u32]) -> Vec<String> {
        let mut expected: Vec<_> = expected
            .iter()
            .map(|&id| self.name(id).to_owned())
            .collect();
        expected.sort_unstable();
        expected.dedup();
        expected
    }
}

#[derive(Debug, Clone, Default)]
enum ExpectedIds {
    #[default]
    Empty,
    Single(u32),
    /// The first `.0` of `.1`: a set this small needs no allocation of its own.
    Few(u8, [u32; FEW_EXPECTED]),
    Multiple(Rc<Vec<u32>>),
}

/// A successful detailed Number records four names at its end (#795).
const FEW_EXPECTED: usize = 4;

/// Nesting at the start of a memoized rule, and the deepest nesting its evaluation reached,
/// replayed results included (#1188). Rule references and expressions have separate limits.
#[derive(Debug, Clone, Copy, Default)]
struct MemoDepth {
    rule: usize,
    expression: usize,
    deepest_rule: usize,
    deepest_expression: usize,
}

#[derive(Debug, Clone, Default)]
struct FailureDiagnostic {
    // Only memo entries use this field; diagnostic merging does not change it.
    memo_depth: MemoDepth,
    memo_expected_text_bytes: usize,
    farthest: Option<usize>,
    expected: ExpectedIds,
    classic_max_reached: Option<usize>,
    // Historical name: any syntax failure (Classic or native) overrides a success watermark.
    classic_failure_seen: bool,
    // Only failure memo entries: replay owner policy even outside Classic mode (#809).
    failure_end: Option<(usize, MatchCursorPolicy)>,
    // Only failure memo entries set this: an ordinary (None) versus raised failure (#700).
    raised: Option<Rc<rule_stack::RaisedMemo>>,
    // Selected failed rule invocation inside this frame (#703), absolute; detailed only.
    rules: Option<rule_stack::RuleCandidate>,
    // Active rule depth when this memo frame was opened; deeper frames are rule-local.
    rules_base: usize,
}

impl FailureDiagnostic {
    fn record_position(&mut self, position: usize) {
        if self.farthest.is_none_or(|farthest| position > farthest) {
            self.farthest = Some(position);
            self.expected = ExpectedIds::Empty;
        }
    }

    fn record(&mut self, position: usize, expected: u32) {
        if self.farthest.is_none_or(|farthest| position > farthest) {
            self.farthest = Some(position);
            self.expected = ExpectedIds::Single(expected);
            return;
        }
        if self.farthest == Some(position) && !self.expected_values().contains(&expected) {
            match &mut self.expected {
                ExpectedIds::Empty => self.expected = ExpectedIds::Single(expected),
                ExpectedIds::Single(first) => {
                    let mut ids = [0; FEW_EXPECTED];
                    ids[..2].copy_from_slice(&[*first, expected]);
                    self.expected = ExpectedIds::Few(2, ids);
                }
                ExpectedIds::Few(length, ids) if usize::from(*length) < FEW_EXPECTED => {
                    ids[usize::from(*length)] = expected;
                    *length += 1;
                }
                ExpectedIds::Few(_, ids) => {
                    let mut values = Vec::with_capacity(FEW_EXPECTED * 2);
                    values.extend_from_slice(ids);
                    values.push(expected);
                    self.expected = ExpectedIds::Multiple(Rc::new(values));
                }
                ExpectedIds::Multiple(values) => Rc::make_mut(values).push(expected),
            }
        }
    }

    fn expected_values(&self) -> &[u32] {
        match &self.expected {
            ExpectedIds::Empty => &[],
            ExpectedIds::Single(expected) => std::slice::from_ref(expected),
            ExpectedIds::Few(length, ids) => &ids[..usize::from(*length)],
            ExpectedIds::Multiple(values) => values,
        }
    }

    fn merge(&mut self, other: &Self) {
        self.classic_failure_seen |= other.classic_failure_seen;
        if let Some(reached) = other.classic_max_reached {
            self.classic_max_reached = Some(self.classic_max_reached.unwrap_or(0).max(reached));
        }
        rule_stack::RuleCandidate::merge_into(&mut self.rules, other.rules.as_ref());
        let Some(position) = other.farthest else {
            return;
        };
        if self.farthest.is_none_or(|farthest| position > farthest) {
            self.farthest = Some(position);
            self.expected.clone_from(&other.expected);
            return;
        }
        if self.farthest == Some(position) {
            if matches!(self.expected, ExpectedIds::Empty) {
                self.expected.clone_from(&other.expected);
                return;
            }
            if let (ExpectedIds::Multiple(expected), ExpectedIds::Multiple(other)) =
                (&self.expected, &other.expected)
            {
                if Rc::ptr_eq(expected, other) {
                    return;
                }
            }
            for &expected in other.expected_values() {
                self.record(position, expected);
            }
        }
    }
}

fn append_missing_expected(target: &mut Vec<u32>, source: &[u32]) {
    for expected in source {
        if !target.contains(expected) {
            target.push(*expected);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FailureMemoKey {
    rule: usize,
    position: usize,
    matched_position: usize,
    modes: usize,
    state_version: usize,
}

impl FailureMemoKey {
    fn new(rule: usize, position: usize, matched_position: usize, whitespace: bool) -> Self {
        Self {
            rule,
            position,
            matched_position,
            modes: 4 + usize::from(whitespace),
            state_version: 0,
        }
    }
    fn with_state_version(mut self, version: usize) -> Self {
        self.state_version = version;
        self
    }
    fn with_token_mode(mut self, mode: Option<token::ParseMode>) -> Self {
        if let Some(mode) = mode {
            let kind = match mode.kind {
                token::TokenKind::Consumed => 1,
                token::TokenKind::MatchOnly => 2,
                token::TokenKind::VirtualConsumed => 3,
                token::TokenKind::VirtualMatchOnly => 4,
            };
            // Bits3..10 are unused; the rule depth is checked per entry, not keyed (#1188).
            self.modes |= (kind << 11) | (usize::from(mode.invert) << 14);
        }
        self
    }
    fn with_owned_source(mut self, enabled: bool) -> Self {
        self.modes |= usize::from(enabled) << 15;
        self
    }
    /// The comment-only trivia of a global `@comment` (#712) is a policy of its own: a rule's
    /// result under it is not its result with whitespace on or off, for failures and successes.
    fn with_line_comments(mut self, enabled: bool) -> Self {
        self.modes |= usize::from(enabled) << 16;
        self
    }
    /// Grammar and explicit native expression entries can share rules and cursors,
    /// but retain different failure frontiers, including inside successful memos.
    fn with_grammar_frontier(mut self, enabled: bool) -> Self {
        self.modes |= usize::from(enabled) << 17;
        self
    }
    /// Named whitespace (`@whitespace: NAME`) decides where the next element starts, so a result
    /// under one definition is not a result under another. The number fits above the mode bits
    /// on 32-bit targets too ([`MAX_NAMED_TRIVIA`]).
    fn with_named_trivia(mut self, number: usize) -> Self {
        self.modes |= number << 18;
        self
    }
    fn with_match_policy(mut self, policy: MatchCursorPolicy) -> Self {
        self.modes = (self.modes & !6)
            | (usize::from(policy.reset) << 2)
            | (usize::from(policy.non_ordered) << 1);
        self
    }
}

/// Definitions numbered in one context. Rules under a further definition are not memoized.
const MAX_NAMED_TRIVIA: usize = 1023;

/// The active named whitespace. Equal definitions share one number within a context, so a memo
/// key holds the number instead of the definition. Number 0 is a definition beyond the limit.
#[derive(Clone, Debug, PartialEq)]
struct NamedTrivia {
    number: usize,
    definition: lexical::LexicalExpression,
    /// What a nonempty whitespace can start with, for candidate exclusion.
    first: FirstSet,
}

/// The named whitespace each rule body of `grammar` starts with, filled in as rules are entered.
/// Holding the grammar keeps its rules' addresses meaningful.
#[derive(Debug)]
struct RuleTrivia {
    grammar: SharedGrammar,
    by_rule: Vec<Option<Rc<NamedTrivia>>>,
}

#[derive(Debug, Clone, Copy, Default)]
struct FailureMemoBuildHasher;

impl BuildHasher for FailureMemoBuildHasher {
    type Hasher = FailureMemoHasher;

    fn build_hasher(&self) -> Self::Hasher {
        FailureMemoHasher::default()
    }
}

#[derive(Debug, Default)]
struct FailureMemoHasher(u64);

impl FailureMemoHasher {
    fn mix(&mut self, value: u64) {
        const HASH_MULTIPLIER: u64 = 0x517c_c1b7_2722_0a95;
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(HASH_MULTIPLIER);
    }
}

impl Hasher for FailureMemoHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(std::mem::size_of::<u64>()) {
            let mut word = [0; std::mem::size_of::<u64>()];
            word[..chunk.len()].copy_from_slice(chunk);
            self.mix(u64::from_ne_bytes(word));
        }
    }

    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }
}

// Only this compact call record lives across recursive execution. Probe/replay
// and snapshot construction use separate non-recursive frames.
struct MemoCall {
    key: FailureMemoKey,
    position: usize,
    count: usize,
    capture_mark: usize,
    detailed: bool,
    success: bool,
    start_depth: (usize, usize),
    outer_deepest: (usize, usize),
}

type MemoMap<V> = HashMap<FailureMemoKey, V, FailureMemoBuildHasher>;
type FailureMemoBuckets = MemoBuckets<FailureDiagnostic>;
type SuccessMemoBuckets = MemoBuckets<Rc<SuccessMemo>>;

const MAX_SUCCESS_MEMO_BYTES: usize = 2 * 1024 * 1024;
const MAX_RETAINED_SUCCESS_MEMO_BYTES: usize = 16 * 1024 * 1024;

trait MemoValue {
    fn retained_bytes(&self) -> usize;
    fn failure_budget() -> bool {
        false
    }
}
impl MemoValue for FailureDiagnostic {
    fn retained_bytes(&self) -> usize {
        // Structural charge, not an RSS estimate. Include key/map overhead and
        // conservatively charge shared expected data once per retained entry.
        let ids = match &self.expected {
            ExpectedIds::Multiple(values) => values.capacity().saturating_mul(4).saturating_add(32),
            _ => 0,
        };
        256_usize
            .saturating_add(ids)
            .saturating_add(self.memo_expected_text_bytes)
    }
    fn failure_budget() -> bool {
        true
    }
}

/// No arena IDs or caller-owned metadata escape into the memo. Node edges are
/// relative to this snapshot; spans remain absolute original-source CP offsets.
struct SuccessMemo {
    result_source: Option<Box<FragmentSource>>,
    nodes: Vec<Node>,
    tokens: token::MemoTokens,
    root: usize,
    captures: Vec<(&'static str, Span)>,
    consumed: usize,
    matched: usize,
    policy: MatchCursorPolicy,
    diagnostic: FailureDiagnostic,
    bytes: usize,
}
impl MemoValue for Rc<SuccessMemo> {
    fn retained_bytes(&self) -> usize {
        self.bytes
    }
}

/// Active rule references evaluated below (`ParseContext::rule`).
const RULE_NESTING: usize = 256;
const FAILURE_MEMO_BUCKET_SIZE: usize = 256;
const DEFAULT_FAILURE_MEMO_ENTRIES: usize = 65_536;
const DEFAULT_FAILURE_MEMO_BYTES: usize = 32 * 1024 * 1024;
const DEFAULT_FAILURE_MEMO_ENTRY_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy)]
struct FailureMemoBudget {
    entries: usize,
    bytes: usize,
    entry_bytes: usize,
}
fn parse_failure_budget(value: Option<&str>, default: usize, ceiling: usize) -> usize {
    value
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n <= ceiling)
        .unwrap_or(default)
}
fn configured_failure_budget(name: &str, default: usize, ceiling: usize) -> usize {
    parse_failure_budget(std::env::var(name).ok().as_deref(), default, ceiling)
}
fn failure_memo_budget() -> FailureMemoBudget {
    static BUDGET: std::sync::OnceLock<FailureMemoBudget> = std::sync::OnceLock::new();
    *BUDGET.get_or_init(|| FailureMemoBudget {
        entries: configured_failure_budget(
            "UNLAXER_FAILURE_MEMO_MAX_ENTRIES",
            DEFAULT_FAILURE_MEMO_ENTRIES,
            1_048_576,
        ),
        bytes: configured_failure_budget(
            "UNLAXER_FAILURE_MEMO_MAX_BYTES",
            DEFAULT_FAILURE_MEMO_BYTES,
            1024 * 1024 * 1024,
        ),
        entry_bytes: configured_failure_budget(
            "UNLAXER_FAILURE_MEMO_MAX_ENTRY_BYTES",
            DEFAULT_FAILURE_MEMO_ENTRY_BYTES,
            64 * 1024 * 1024,
        ),
    })
}

fn success_memo_budget() -> FailureMemoBudget {
    static BUDGET: std::sync::OnceLock<FailureMemoBudget> = std::sync::OnceLock::new();
    *BUDGET.get_or_init(|| FailureMemoBudget {
        entries: configured_failure_budget("UNLAXER_SUCCESS_MEMO_MAX_ENTRIES", 65_536, 1_048_576),
        bytes: configured_failure_budget(
            "UNLAXER_SUCCESS_MEMO_MAX_BYTES",
            MAX_RETAINED_SUCCESS_MEMO_BYTES,
            1024 * 1024 * 1024,
        ),
        entry_bytes: configured_failure_budget(
            "UNLAXER_SUCCESS_MEMO_MAX_ENTRY_BYTES",
            MAX_SUCCESS_MEMO_BYTES,
            64 * 1024 * 1024,
        ),
    })
}

/// Keep nearby outcomes together for lookup and destruction. The first bucket is
/// inline so inputs shorter than one bucket need no additional allocation.
struct MemoBuckets<V> {
    first: MemoMap<V>,
    remaining: Vec<MemoMap<V>>,
    retained_bytes: usize,
    max_bytes: usize,
    entries: usize,
    max_entries: usize,
    max_entry_bytes: usize,
    budget_misses: usize,
    window: Option<usize>,
    high_water: usize,
    evicted_buckets: usize,
    eviction_underruns: usize,
    #[cfg(test)]
    evicted_entries: usize,
}

impl<V: MemoValue> Default for MemoBuckets<V> {
    fn default() -> Self {
        // Like Java's system properties, read process-level tuning only once.
        static WINDOW: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        Self::with_window(*WINDOW.get_or_init(|| {
            if std::env::var("UNLAXER_MEMO_EVICT_BELOW_FRONTIER").as_deref() == Ok("false") {
                None
            } else {
                Some(
                    std::env::var("UNLAXER_MEMO_WINDOW")
                        .ok()
                        .and_then(|value| value.parse::<usize>().ok())
                        .filter(|&value| value > 0)
                        .unwrap_or(1024),
                )
            }
        }))
    }
}

impl<V: MemoValue> MemoBuckets<V> {
    fn with_window(window: Option<usize>) -> Self {
        let budget = if V::failure_budget() {
            failure_memo_budget()
        } else {
            success_memo_budget()
        };
        Self {
            first: MemoMap::default(),
            remaining: vec![],
            retained_bytes: 0,
            max_bytes: budget.bytes,
            entries: 0,
            max_entries: budget.entries,
            max_entry_bytes: budget.entry_bytes,
            budget_misses: 0,
            window,
            high_water: 0,
            evicted_buckets: 0,
            eviction_underruns: 0,
            #[cfg(test)]
            evicted_entries: 0,
        }
    }

    fn observe_cursor(&mut self, position: usize) {
        self.high_water = self.high_water.max(position);
        let Some(window) = self.window else { return };
        // Only whole buckets strictly behind the retained scalar-position window.
        let target = self.high_water.saturating_sub(window) / FAILURE_MEMO_BUCKET_SIZE;
        if target <= self.evicted_buckets {
            return;
        }
        for bucket in self.evicted_buckets..target.min(self.remaining.len() + 1) {
            let map = if bucket == 0 {
                &mut self.first
            } else {
                &mut self.remaining[bucket - 1]
            };
            #[cfg(test)]
            {
                self.evicted_entries += map.len();
            }
            self.retained_bytes -= map.values().map(MemoValue::retained_bytes).sum::<usize>();
            self.entries -= map.len();
            // clear() would keep the allocation alive. Drop the hash table itself.
            *map = MemoMap::default();
        }
        self.evicted_buckets = target;
    }

    fn probe(&mut self, position: usize, key: &FailureMemoKey) -> Option<&V> {
        self.observe_cursor(position);
        let bucket = position / FAILURE_MEMO_BUCKET_SIZE;
        if bucket < self.evicted_buckets {
            self.eviction_underruns += 1;
            let lookback = self.high_water.saturating_sub(position);
            let window = self.window.unwrap_or(0).max(lookback).saturating_mul(2);
            self.window = Some(window);
            // Already evicted entries cannot be recovered, but the re-parse must be
            // allowed to memoize here again. Growing only the window is insufficient.
            self.evicted_buckets =
                self.high_water.saturating_sub(window) / FAILURE_MEMO_BUCKET_SIZE;
        }
        self.get(bucket, key)
    }

    fn get(&self, bucket: usize, key: &FailureMemoKey) -> Option<&V> {
        if bucket == 0 {
            self.first.get(key)
        } else {
            self.remaining.get(bucket - 1)?.get(key)
        }
    }

    /// Success snapshot construction consults this before cloning any payload.
    fn snapshot_room(&self, bucket: usize, key: &FailureMemoKey) -> usize {
        let old = self.get(bucket, key);
        if bucket < self.evicted_buckets
            || old.is_none() && self.entries >= self.max_entries
            || bucket > self.remaining.len()
                && bucket > self.max_bytes / std::mem::size_of::<MemoMap<V>>()
        {
            return 0;
        }
        let retained = self.retained_bytes - old.map_or(0, MemoValue::retained_bytes);
        self.max_entry_bytes
            .min(self.max_bytes.saturating_sub(retained))
    }

    fn insert(&mut self, bucket: usize, key: FailureMemoKey, value: V) {
        // An enclosing rule can finish after traversal has passed its start.
        // A later probe below this frontier widens the window and re-evaluates it.
        if bucket < self.evicted_buckets {
            return;
        }
        let bytes = value.retained_bytes();
        let old = self.get(bucket, &key);
        let replacing = old.is_some();
        let old_bytes = old.map_or(0, MemoValue::retained_bytes);
        let retained = self.retained_bytes - old_bytes;
        // A distant first insertion must not allocate an unbounded empty bucket
        // index. The inline first bucket requires no such allocation.
        let index_too_large = bucket > self.remaining.len()
            && bucket > self.max_bytes / std::mem::size_of::<MemoMap<V>>();
        if bytes > self.max_entry_bytes
            || bytes > self.max_bytes.saturating_sub(retained)
            || !replacing && self.entries >= self.max_entries
            || index_too_large
        {
            self.budget_misses = self.budget_misses.saturating_add(1);
            return; // A full cache is a safe miss, never a parse/resource failure.
        }
        let map = if bucket == 0 {
            &mut self.first
        } else {
            if self.remaining.len() < bucket {
                // Empty maps allocate no entry storage, including skipped buckets.
                self.remaining.reserve_exact(bucket - self.remaining.len());
                self.remaining.resize_with(bucket, MemoMap::default);
            }
            &mut self.remaining[bucket - 1]
        };
        map.insert(key, value);
        if !replacing {
            self.entries += 1;
        }
        self.retained_bytes = retained + bytes;
    }
}

// Java Chain switches its current transaction to an advancing matched cursor.
// NonOrdered inherits that policy; its Java children otherwise reset on begin.
// `non_ordered` confines the compatibility policy to the new combinator.
#[derive(Clone, Copy, Debug)]
struct MatchCursorPolicy {
    reset: bool,
    non_ordered: bool,
}
/// Java Chain implementations, which set `resetMatchedWithConsumed=false` on their owner
/// before the memo lookup and their own transaction. These built-in lexical parsers are
/// Chain implementations in Java too.
#[inline(always)]
fn java_chain_disables_owner_reset(expression: &Expr) -> bool {
    matches!(
        expression,
        Expr::Sequence(_)
            | Expr::Number
            | Expr::Identifier
            | Expr::Quoted(_)
            | Expr::CodeStart
            | Expr::CodeEnd
            | Expr::Capture(_, _)
            | Expr::CaptureBoundary(_, _)
            | Expr::InputCaptureBoundary(_, _)
    )
}

/// Projection-only wrappers and wrappers that share their child's Java owner.
/// Keep memo-key normalization and failure propagation on the same list;
/// MetadataCapture is dispatched early.
#[inline(always)]
fn java_owner_transparent_child(expression: &Expr) -> Option<&Expr> {
    match expression {
        Expr::MetadataCapture(_, child)
        | Expr::TriviaScope { child, .. }
        | Expr::LexicalTriviaScope { child, .. }
        | Expr::LexicalContextScope { child, .. }
        | Expr::IndentationScope(child)
        | Expr::RuleEffects { child, .. }
        | Expr::CaptureEquality { child, .. }
        | Expr::Commit { child, .. }
        | Expr::Label { child, .. }
        | Expr::StopConsume(child)
        | Expr::StopInvert(child)
        | Expr::TextValue(child)
        | Expr::ValueBoundary(child) => Some(child),
        _ => None,
    }
}

impl Default for MatchCursorPolicy {
    fn default() -> Self {
        Self {
            reset: true,
            non_ordered: false,
        }
    }
}

/// Per-parse state, shared by generated rules and custom parsers. Transactions restore
/// cursors, CST nodes, captures and cloneable user values, but retain failure diagnostics.
/// Clone must isolate mutable values: external effects and shared interior state are not rolled back.
/// Rollback applies to Result::Err, not to panic unwinding. Discard the context after a panic.
/// Capture names are context-wide, and backreferences use the most recent successful capture.
/// Lexical symbols and semantic diagnostics use a separate, owned transactional ScopeStore.
///
/// With [`Diagnostics::DetailedOnFailure`], all direct context operations (including
/// `parse`, `parse_grammar`, `parse_shared_grammar`, `transaction` and `with_scope`)
/// run once, without collecting syntax diagnostics or automatically retrying.
/// [`Self::failure`] and [`Self::error`] then return offset zero and an empty expected
/// list; errors supplied by custom parsers are still returned unchanged.
/// Use the free full-input parsing functions for automatic diagnostic retries.
/// Checkpoint counters and memoized-rule hit counts describe only this context's
/// first pass, not any separate diagnostic retry; semantic diagnostics are unaffected.
pub struct ParseContext<'a> {
    token_mode: Option<token::ParseMode>,
    classic_max_reached: Option<usize>,
    // Historical name: any syntax failure (Classic or native) overrides a success watermark.
    classic_failure_seen: bool,
    // True while a grammar is invoked (full-input entries and parse_grammar /
    // parse_shared_grammar): failures and rule frames are measured at
    // max(consumed, matched), as Java's parse frames are (#706). The innermost
    // public entry decides; expression entries (parse, parse_with_token_mode,
    // parse_token) clear it for their duration. Not applied in a token-stream session.
    grammar_frontier: bool,
    // Java Number's empty-display terminals inherit the enclosing negative PEG assertion's hint.
    number_negative_hint: bool,
    // Expected-name ids of NumberName, interned on first use (u32::MAX = not yet), so a
    // detailed Number records its internal failures without hashing their names (#752).
    number_names: [u32; NUMBER_NAMES.len()],
    match_cursor_policy: MatchCursorPolicy,
    bindings: BTreeMap<String, Vec<String>>,
    input: &'a str,
    grapheme_boundaries: Option<grapheme::Boundaries>,
    lexing: Option<lexing::Session<'a>>,
    // grammar 呼び出しが lexing を退避しても、session 内という状態を引き継ぐ (#734)。
    // shared call の境界では子のために一時的に解除する。
    token_stream_scope: bool,
    rules: Arc<[Rule]>,
    whitespace: bool,
    line_comments: bool,
    lexical_trivia: Option<Rc<NamedTrivia>>,
    named_trivia: Vec<Rc<NamedTrivia>>,
    rule_trivia: Option<RuleTrivia>,
    lexical_context: Option<Arc<[lexing::Terminal]>>,
    /// Open indentation levels, innermost last; empty is the base level (#1113).
    indentation: Vec<Box<str>>,
    position: usize,
    matched_position: usize,
    nodes: Vec<Node>,
    farthest: usize,
    expected: Vec<u32>,
    expected_names: ExpectedNames,
    byte_offsets: Vec<usize>,
    // Empty for ASCII, where byte and scalar offsets are identical. Otherwise
    // non-boundary bytes contain usize::MAX to retain code_point's rejection.
    code_point_offsets: Vec<usize>,
    captures: CaptureStore,
    owned_captures: OwnedCaptureStore,
    state: Rc<StateMap>,
    scopes: ScopeStore,
    recoveries: Vec<RecoveryDiagnostic>,
    call_depth: usize,
    /// Deepest (rule, expression) nesting since the innermost open memo frame started.
    deepest: (usize, usize),
    /// [`memoizable_body_nesting`] of the active grammar, once a deeper memo hit needs it.
    rule_body_nesting: Option<usize>,
    /// Classic longest-choice trials and replays by (choice, start byte) in this outer call.
    longest_choice_attempts: HashMap<(usize, usize), u32>,
    expression_depth: usize,
    resource_failure: Option<ParseError>,
    /// Farthest syntax failure past `resource_failure`, taken when the limit stopped the parse.
    resource_syntax: Option<ParseError>,
    options: ParseOptions,
    grammar_session: u64,
    next_grammar_session: u64,
    memo_safe_rules: Vec<bool>,
    success_memo_safe_rules: Vec<bool>,
    failure_memo: FailureMemoBuckets,
    success_memo: SuccessMemoBuckets,
    diagnostic_frames: Vec<FailureDiagnostic>,
    memoized_failure_hits: usize,
    memoized_success_hits: usize,
    checkpoint_metrics: Option<CheckpointMetrics>,
    checkpoint_metrics_scope_journal_base: u64,
    // FIRST sets of `rules` (#300) while candidate exclusion is active, i.e. only
    // with DetailedOnFailure, where a failed candidate records no diagnostics.
    first_sets: Option<Arc<[first::FirstSet]>>,
    exclusion_audit: bool,
    predictive_choice_counts: Option<Box<first::PredictiveChoiceCounts>>,
    // rule() の直近の成功結果。呼出元が直ちに取り出し、CST/transaction 状態には含めない。
    rule_result_source: Option<Box<FragmentSource>>,
    // 文法/式の入口でだけ決定し、入れ子の owned capture へ引き継ぐ。
    track_owned_source: bool,
    tokens: Rc<token::Store>,
    next_token_generation: u64,
    unique_choice_failure_seen: bool,
    names_state: names::State,
    token_trace: Option<token_trace::Trace>,
    trace_custom_contracts: Vec<bool>,
    // Committed or labeled failure (#700) propagating towards its catcher; None on every
    // ordinary path. Cleared whenever a new expression attempt starts.
    raised: Option<RaisedFailure>,
    // Rule stacks of the final error (#703); untouched unless diagnostics are detailed.
    rule_stacks: rule_stack::RuleStacks,
    // Subtrees of the previous edit of this document (#1062); only an incremental parse sets it.
    reuse: Option<Box<incremental::Reuse>>,
}

/// Ordered choice with rollback and full-input acceptance. Rule nesting is bounded
/// at 256 and active expression frames (including wrappers) at 1024.
pub fn parse(
    rules: &[Rule],
    root: usize,
    whitespace: bool,
    input: &str,
) -> Result<Tree, ParseError> {
    parse_detailed(rules, root, whitespace, input).map_err(ParseDiagnostic::into_error)
}

/// Full-input parsing; [`Diagnostics::Auto`] resolves from the grammar at preparation.
/// [`Diagnostics::DetailedOnFailure`] retries failures with
/// detailed diagnostics in a fresh context using the same input and memoization policy.
pub fn parse_with_options(
    rules: &[Rule],
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
) -> Result<Tree, ParseError> {
    parse_detailed_with_options(rules, root, whitespace, input, options)
        .map_err(ParseDiagnostic::into_error)
}

/// Full-input parsing over an immutable grammar graph shared across calls.
/// Unlike [`parse`], this does not clone every rule and expression for each parse.
pub fn parse_shared(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
) -> Result<Tree, ParseError> {
    parse_detailed_shared(grammar, root, whitespace, input).map_err(ParseDiagnostic::into_error)
}

/// Shared-grammar version of [`parse_with_options`], including diagnostic retries.
pub fn parse_shared_with_options(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
) -> Result<Tree, ParseError> {
    parse_detailed_shared_with_options(grammar, root, whitespace, input, options)
        .map_err(ParseDiagnostic::into_error)
}

/// Adds a primary trailing-input diagnostic without discarding speculative farthest failures.
/// Syntax hints and rule-limit failures remain backend-native, not a language-independent oracle.
pub fn parse_detailed(
    rules: &[Rule],
    root: usize,
    whitespace: bool,
    input: &str,
) -> Result<Tree, ParseDiagnostic> {
    parse_detailed_with_options(rules, root, whitespace, input, ParseOptions::default())
}

/// Full-input parsing with a categorized diagnostic. [`Diagnostics::Auto`] resolves
/// from the grammar once before parsing. Resource exhaustion has kind
/// `resource_limit` and cannot be recovered as a syntax mismatch; its `farthest` keeps a
/// syntax failure already found past the limit (#1194). With
/// [`Diagnostics::DetailedOnFailure`], failure (including trailing input) triggers
/// a fresh detailed parse and returns its complete [`ParseDiagnostic`].
pub fn parse_detailed_with_options(
    rules: &[Rule],
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
) -> Result<Tree, ParseDiagnostic> {
    parse_detailed_owned(
        Arc::from(rules),
        root,
        whitespace,
        input,
        options,
        BTreeMap::new(),
    )
}

/// Detailed full-input parsing over an immutable grammar graph shared across calls.
/// All mutable parsing data is initialized afresh for this invocation.
pub fn parse_detailed_shared(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
) -> Result<Tree, ParseDiagnostic> {
    parse_detailed_shared_with_options(grammar, root, whitespace, input, ParseOptions::default())
}

/// Shared-grammar version of [`parse_detailed_with_options`], including diagnostic retries.
pub fn parse_detailed_shared_with_options(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
) -> Result<Tree, ParseDiagnostic> {
    parse_detailed_owned(
        Arc::clone(grammar),
        root,
        whitespace,
        input,
        options,
        BTreeMap::new(),
    )
}

/// Full-input parsing with caller-owned immutable name snapshots; no external name provider.
pub fn parse_detailed_shared_with_name_snapshots(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
    snapshots: &[names::Snapshot],
) -> Result<Tree, ParseDiagnostic> {
    let bindings = names::bindings_of(snapshots).map_err(|_| ParseDiagnostic {
        kind: "name_snapshot_invalid",
        offset: 0,
        expected: vec!["valid immutable name snapshots".into()],
        farthest: ParseError {
            offset: 0,
            expected: vec!["valid immutable name snapshots".into()],
        },
    })?;
    parse_detailed_owned(
        Arc::clone(grammar),
        root,
        whitespace,
        input,
        options,
        bindings,
    )
}

fn parse_detailed_owned(
    rules: SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
    bindings: BTreeMap<String, Vec<String>>,
) -> Result<Tree, ParseDiagnostic> {
    parse_detailed_stacked(rules, root, whitespace, input, options, bindings, (), false)
        .map_err(|failure| failure.diagnostic)
}

/// Full-input parsing with a caller-owned immutable registry of pure named predicates.
/// Diagnostic retries reuse the same registry; `predicate_missing`, `predicate_error`,
/// `predicate_source`, `predicate_limit` and `predicate_scope_missing` are sticky entry
/// failures, distinct from a `false` condition that lets another alternative match.
pub fn parse_detailed_shared_with_semantic_predicates(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
    predicates: &semantic_predicates::Bindings,
) -> Result<Tree, ParseDiagnostic> {
    parse_detailed_stacked(
        Arc::clone(grammar),
        root,
        whitespace,
        input,
        options,
        BTreeMap::new(),
        predicates,
        false,
    )
    .map_err(|failure| failure.diagnostic)
}

/// Full-input parsing that also returns the rule stack of the failure (#703).
///
/// The stack is recorded by a [`Diagnostics::Detailed`] pass. With
/// [`Diagnostics::DetailedOnFailure`] every failure, a committed or labeled one
/// included, is therefore parsed again in a fresh detailed context, as the diagnostic
/// retry of that policy already does for ordinary failures. The diagnostic itself is
/// the one [`parse_detailed_shared_with_options`] returns.
pub fn parse_detailed_shared_with_rule_stack(
    grammar: &SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
) -> Result<Tree, RuleStackDiagnostic> {
    parse_detailed_stacked(
        Arc::clone(grammar),
        root,
        whitespace,
        input,
        options,
        BTreeMap::new(),
        (),
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn parse_detailed_stacked<P: semantic_predicates::Entry>(
    rules: SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
    bindings: BTreeMap<String, Vec<String>>,
    predicates: P,
    stacked: bool,
) -> Result<Tree, RuleStackDiagnostic> {
    let options = if options.diagnostics == Diagnostics::Auto {
        options.with_diagnostics(if grammar_allows_deferred_diagnostics(&rules) {
            Diagnostics::DetailedOnFailure
        } else {
            Diagnostics::Detailed
        })
    } else {
        options
    };
    // The first pass returns before the retry starts: its frame and context, including the
    // empty-diagnostic memo entries, are gone, so both passes have the same native stack.
    let mut result = parse_pass(
        Arc::clone(&rules),
        root,
        whitespace,
        input,
        options,
        bindings,
        predicates,
        stacked,
    );
    if let Err(PassFailure::Retry(bindings)) = result {
        result = parse_pass(
            rules,
            root,
            whitespace,
            input,
            options.with_diagnostics(Diagnostics::Detailed),
            bindings,
            predicates,
            stacked,
        );
    }
    result.map_err(|failure| match failure {
        PassFailure::Final(failure) => *failure,
        PassFailure::Retry(_) => unreachable!("a detailed pass is final"),
    })
}

/// How one full-input pass failed.
enum PassFailure {
    Final(Box<RuleStackDiagnostic>),
    /// A [`Diagnostics::DetailedOnFailure`] pass: parse again with detailed diagnostics.
    Retry(BTreeMap<String, Vec<String>>),
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn parse_pass<P: semantic_predicates::Entry>(
    rules: SharedGrammar,
    root: usize,
    whitespace: bool,
    input: &str,
    options: ParseOptions,
    bindings: BTreeMap<String, Vec<String>>,
    predicates: P,
    stacked: bool,
) -> Result<Tree, PassFailure> {
    let unstacked = |diagnostic| {
        PassFailure::Final(Box::new(RuleStackDiagnostic {
            diagnostic,
            rule_stack: None,
        }))
    };
    let mut parser = ParseContext::with_bindings(input, bindings, options);
    predicates.prepare(&mut parser);
    parser.track_owned_source = shared_grammar_needs_owned_source(&rules);
    parser.rules = rules;
    parser.whitespace = whitespace;
    parser.grammar_frontier = true;
    if parser.first_sets.is_some() {
        parser.first_sets = Some(first::table(&parser.rules, parser.first_budget()));
    }
    if options.memoization == Memoization::SafeFailures {
        parser.memo_safe_rules = memo_safe_rules(&parser.rules);
    }
    let mut trailing_offset = None;
    if let Some(root) = parser.rule(root, 0) {
        if parser.position == input.len() {
            let recoveries = parser.selected_recoveries(root);
            let tokens = parser.retained_tokens();
            return Ok(Tree {
                source: input.to_owned(),
                nodes: parser.nodes,
                root,
                byte_offsets: parser.byte_offsets,
                scopes: parser.scopes,
                recoveries,
                tokens,
            });
        }
        trailing_offset = Some(parser.code_point(parser.position));
        parser.fail_trailing_input();
    }
    if let Some(error) = parser.resource_failure.take() {
        let cancelled = cancellation::is_cancelled();
        if !cancelled && options.diagnostics == Diagnostics::DetailedOnFailure {
            // Only a detailed pass knows the syntax failures found before the limit (#1194).
            return Err(PassFailure::Retry(parser.bindings.clone()));
        }
        let farthest = parser
            .resource_syntax
            .take()
            .filter(|_| !cancelled)
            .unwrap_or_else(|| error.clone());
        return Err(unstacked(ParseDiagnostic {
            kind: if cancelled {
                "cancelled"
            } else {
                "resource_limit"
            },
            offset: error.offset,
            expected: error.expected,
            farthest,
        }));
    }
    if let Some(failure) = predicates.failure(&parser, root) {
        return Err(unstacked(ParseDiagnostic {
            kind: failure.kind,
            offset: failure.span.start,
            expected: vec![failure.expected.clone()],
            farthest: failure.error(),
        }));
    }
    if let Some(failure) = parser.name_failure() {
        return Err(unstacked(ParseDiagnostic {
            kind: failure.kind,
            offset: failure.span.start,
            expected: vec![failure.expected.clone()],
            farthest: failure.error(),
        }));
    }
    // Only a detailed pass records the stack of a raised failure.
    let retry_raised = stacked && options.diagnostics == Diagnostics::DetailedOnFailure;
    if let Some(raised) = parser.raised.filter(|_| !retry_raised) {
        // Structural position and message: no detailed retry can change them.
        return Err(PassFailure::Final(Box::new(RuleStackDiagnostic {
            rule_stack: if stacked {
                parser.final_rule_stack()
            } else {
                None
            },
            diagnostic: ParseDiagnostic {
                kind: raised.diagnostic_kind(),
                offset: raised.offset,
                expected: vec![raised.message.to_owned()],
                farthest: raised.error(),
            },
        })));
    }
    if options.diagnostics == Diagnostics::DetailedOnFailure {
        return Err(PassFailure::Retry(parser.bindings.clone()));
    }
    let rule_stack = if stacked {
        parser.final_rule_stack()
    } else {
        None
    };
    let farthest = ParseError {
        offset: parser.code_point(parser.farthest),
        expected: parser.expected_names.strings(&parser.expected),
    };
    Err(PassFailure::Final(Box::new(RuleStackDiagnostic {
        rule_stack,
        diagnostic: ParseDiagnostic {
            kind: if trailing_offset.is_some() {
                "trailing_input"
            } else if parser.unique_choice_failure_seen
                && farthest
                    .expected
                    .iter()
                    .any(|hint| hint == "unique longest alternative")
            {
                "ambiguity"
            } else if parser.unique_choice_failure_seen
                && farthest
                    .expected
                    .iter()
                    .any(|hint| hint == "nonempty unique longest alternative")
            {
                "empty_choice"
            } else if parser.unique_choice_failure_seen
                && farthest
                    .expected
                    .iter()
                    .any(|hint| hint == "2 to 64 unique longest alternatives")
            {
                "choice_limit"
            } else {
                "syntax"
            },
            offset: trailing_offset.unwrap_or(farthest.offset),
            expected: if trailing_offset.is_some() {
                vec!["end of input".to_owned()]
            } else {
                farthest.expected.clone()
            },
            farthest,
        },
    })))
}

impl<'a> ParseContext<'a> {
    pub fn new(input: &'a str) -> Self {
        Self::with_options(input, ParseOptions::default())
    }

    /// Creates a low-level context. [`Diagnostics::Auto`] resolves to `Detailed`,
    /// preserving diagnostics for callers of [`Self::failure`] and [`Self::error`].
    /// [`Diagnostics::DetailedOnFailure`] disables
    /// syntax diagnostics here and does not automatically retry failed operations.
    pub fn with_options(input: &'a str, options: ParseOptions) -> Self {
        Self::with_bindings(input, BTreeMap::new(), options)
    }

    /// Takes ownership of a parse-local snapshot. Values retain order and duplicates.
    /// No binding can be replaced during this context's lifetime.
    pub fn with_bindings(
        input: &'a str,
        bindings: BTreeMap<String, Vec<String>>,
        options: ParseOptions,
    ) -> Self {
        let options = if options.diagnostics == Diagnostics::Auto {
            options.with_diagnostics(Diagnostics::Detailed)
        } else {
            options
        };
        let byte_offsets: Vec<_> = input
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(input.len()))
            .collect();
        let code_point_offsets = if input.is_ascii() {
            vec![]
        } else {
            let mut offsets = vec![usize::MAX; input.len() + 1];
            for (code_point, &byte) in byte_offsets.iter().enumerate() {
                offsets[byte] = code_point;
            }
            offsets
        };
        Self {
            bindings,
            input,
            lexing: None,
            token_stream_scope: false,
            rules: Arc::from([]),
            token_mode: None,
            classic_max_reached: None,
            classic_failure_seen: false,
            grammar_frontier: false,
            number_negative_hint: false,
            number_names: [u32::MAX; NUMBER_NAMES.len()],
            match_cursor_policy: MatchCursorPolicy::default(),
            whitespace: false,
            line_comments: false,
            lexical_trivia: None,
            named_trivia: vec![],
            rule_trivia: None,
            lexical_context: None,
            indentation: vec![],
            position: 0,
            matched_position: 0,
            nodes: vec![],
            farthest: 0,
            expected: vec![],
            expected_names: ExpectedNames::default(),
            byte_offsets,
            code_point_offsets,
            captures: CaptureStore::default(),
            owned_captures: OwnedCaptureStore::default(),
            state: Rc::new(StateMap::default()),
            scopes: ScopeStore::default(),
            recoveries: Vec::new(),
            call_depth: 0,
            deepest: (0, 0),
            rule_body_nesting: None,
            longest_choice_attempts: HashMap::new(),
            grapheme_boundaries: None,
            expression_depth: 0,
            resource_failure: None,
            resource_syntax: None,
            options,
            grammar_session: 0,
            next_grammar_session: 1,
            memo_safe_rules: vec![],
            success_memo_safe_rules: vec![],
            failure_memo: FailureMemoBuckets::default(),
            success_memo: SuccessMemoBuckets::default(),
            diagnostic_frames: vec![],
            memoized_failure_hits: 0,
            memoized_success_hits: 0,
            checkpoint_metrics: None,
            checkpoint_metrics_scope_journal_base: 0,
            first_sets: None,
            predictive_choice_counts: None,
            exclusion_audit: false,
            rule_result_source: None,
            track_owned_source: false,
            tokens: Rc::new(token::Store::new()),
            next_token_generation: 1,
            unique_choice_failure_seen: false,
            names_state: names::State::default(),
            token_trace: options
                .token_trace
                .map(|limits| token_trace::Trace::new(limits, options.editor_token_trace)),
            trace_custom_contracts: Vec::new(),
            raised: None,
            rule_stacks: rule_stack::RuleStacks::default(),
            reuse: None,
        }
        .with_candidate_exclusion()
    }

    fn with_candidate_exclusion(mut self) -> Self {
        let mode = first::mode();
        if self.options.diagnostics == Diagnostics::DetailedOnFailure
            && mode != CandidateExclusion::Off
        {
            // Rule references into the empty initial grammar fail, as in the empty table.
            self.first_sets = Some(Arc::from([]));
            self.exclusion_audit = mode == CandidateExclusion::Audit;
        }
        self
    }

    /// Returns the resolved options; `diagnostics` is never [`Diagnostics::Auto`].
    pub fn options(&self) -> ParseOptions {
        self.options
    }

    /// Enables parse-local checkpoint counters, initially reset to zero.
    pub fn enable_checkpoint_metrics(&mut self) {
        self.checkpoint_metrics = Some(CheckpointMetrics::default());
        self.checkpoint_metrics_scope_journal_base = self.scopes.journal_entries_created();
    }

    /// Returns a stable snapshot without disabling collection. Before enabling,
    /// every counter is zero.
    pub fn snapshot_checkpoint_metrics(&self) -> CheckpointMetrics {
        let mut metrics = self.checkpoint_metrics.unwrap_or_default();
        if self.checkpoint_metrics.is_some() {
            metrics.scope_journal_entries = self
                .scopes
                .journal_entries_created()
                .saturating_sub(self.checkpoint_metrics_scope_journal_base);
        }
        metrics
    }

    /// Enables and resets the counters of [`PredictiveChoiceMetrics`]. Call before parsing.
    /// Every evaluated candidate has to be seen, so FIRST-set candidate exclusion is off from
    /// then on. Results, CST, captures, scopes and diagnostics do not change.
    pub fn enable_predictive_choice_metrics(&mut self) {
        self.predictive_choice_counts = Some(Box::default());
        self.first_sets = None;
    }

    /// One entry per evaluated predictive choice rule, by name; empty before enabling.
    pub fn snapshot_predictive_choice_metrics(&self) -> Vec<PredictiveChoiceMetrics> {
        self.predictive_choice_counts
            .as_ref()
            .map_or_else(Vec::new, |counts| counts.snapshot())
    }

    /// Hits in this context's pass only, excluding a separate detailed retry. Host-dependent (#827).
    pub fn memoized_failure_hits(&self) -> usize {
        self.memoized_failure_hits
    }

    /// Retained failures in the active grammar session; successes have their own budget.
    pub fn failure_memo_entries(&self) -> usize {
        self.failure_memo.entries
    }
    /// Conservative cache-owned failure payload charge, not process RSS.
    pub fn failure_memo_retained_bytes(&self) -> usize {
        self.failure_memo.retained_bytes
    }
    /// Insertions refused by a finite failure budget in the active grammar session.
    pub fn failure_memo_budget_misses(&self) -> usize {
        self.failure_memo.budget_misses
    }

    /// Success snapshot payload charge in the active grammar session, not process RSS.
    pub fn success_memo_retained_bytes(&self) -> usize {
        self.success_memo.retained_bytes
    }
    pub fn success_memo_entries(&self) -> usize {
        self.success_memo.entries
    }
    pub fn success_memo_budget_misses(&self) -> usize {
        self.success_memo.budget_misses
    }

    /// Actual successful rule replays in this context's pass (host-dependent, not comparable with
    /// Java, #827). Tracing, unsafe rules and snapshots exceeding the memo budgets are misses.
    pub fn memoized_success_hits(&self) -> usize {
        self.memoized_success_hits
    }

    /// Read-only external data, independent of captures and transactional state.
    /// An absent key returns an empty slice.
    pub fn binding_values(&self, name: &str) -> &[String] {
        self.bindings.get(name).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn source(&self) -> &'a str {
        self.input
    }
    pub fn remaining(&self) -> &'a str {
        &self.input[self.position..]
    }
    pub fn position(&self) -> usize {
        self.code_point(self.position)
    }
    /// Unicode code-point position of the UBNF match-only cursor. Consuming a
    /// character resets this cursor to the consumed position; PEG `ahead` restores it.
    pub fn matched_position(&self) -> usize {
        self.code_point(self.matched_position)
    }
    pub fn node(&self, id: usize) -> Option<&Node> {
        self.nodes.get(id)
    }
    pub fn tree(&self, root: usize) -> Option<Tree> {
        self.nodes.get(root)?;
        Some(Tree {
            source: self.input.to_owned(),
            nodes: self.nodes.clone(),
            root,
            byte_offsets: self.byte_offsets.clone(),
            scopes: self.scopes.clone(),
            recoveries: self.selected_recoveries(root),
            tokens: self.retained_tokens(),
        })
    }

    /// Committed recovery events in this context; rollback removes failed branches.
    pub fn recoveries(&self) -> &[RecoveryDiagnostic] {
        &self.recoveries
    }

    fn selected_recoveries(&self, root: usize) -> Vec<RecoveryDiagnostic> {
        if self.recoveries.is_empty() {
            return Vec::new();
        }
        let mut reachable = vec![false; self.nodes.len()];
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            if id >= self.nodes.len() || reachable[id] {
                continue;
            }
            reachable[id] = true;
            pending.extend(&self.nodes[id].children);
        }
        self.recoveries
            .iter()
            .filter(|event| reachable.get(event.node).copied().unwrap_or(false))
            .cloned()
            .collect()
    }
    pub fn text(&self, span: Span) -> Option<&'a str> {
        if span.start > span.end {
            return None;
        }
        self.input
            .get(*self.byte_offsets.get(span.start)?..*self.byte_offsets.get(span.end)?)
    }
    pub fn advance(&mut self, code_points: usize) -> bool {
        let Some(end) = self
            .position()
            .checked_add(code_points)
            .and_then(|end| self.byte_offsets.get(end))
        else {
            return false;
        };
        self.position = *end;
        self.matched_position = self.position;
        true
    }
    pub fn captured(&self, name: &str) -> Option<&'a str> {
        self.text(*self.captures.get(name)?.last()?)
    }
    /// Latest general owned binding; independent of AST field captures.
    pub fn captured_source(&self, name: &str) -> Option<&token::TokenSource> {
        self.owned_captures.get(name)?.last()
    }
    /// The actual captured text, including projected/generated values.
    pub fn captured_text(&self, name: &str) -> Option<&str> {
        match self.captured_source(name)? {
            token::TokenSource::Input(span) => self.text(*span),
            token::TokenSource::Projected { text, .. } => Some(text),
            token::TokenSource::Generated { text, .. } => Some(text),
        }
    }
    /// What a failed replay of `name` expected: a matched token is a word, not a binding.
    fn replay_expected(&self, name: &str) -> String {
        if name == matched_tokens::MATCHED_WORD {
            self.captured_text(name).unwrap_or_default().to_owned()
        } else {
            format!("SAME_AS({name})")
        }
    }
    /// General binding history, including owned projected/generated sources.
    pub fn capture_sources(&self, name: &str) -> &[token::TokenSource] {
        self.owned_captures
            .get(name)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
    /// Legacy input-backed AST capture history.
    pub fn capture_spans(&self, name: &str) -> &[Span] {
        self.captures.get(name).map(Vec::as_slice).unwrap_or(&[])
    }
    /// Read outer bindings and discard local definitions on exit. Controlled errors
    /// roll back child effects; a panic still requires discarding this context.
    pub fn with_capture_scope<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.transaction(|context| {
            let mark = context.owned_captures.checkpoint();
            let result = operation(context);
            context.owned_captures.rollback_checkpoint(mark);
            result
        })
    }
    pub fn set_state<T: Any + Clone>(&mut self, name: impl Into<String>, value: T) {
        self.state_mut_map().0.insert(name.into(), Box::new(value));
    }
    pub fn state<T: Any>(&self, name: &str) -> Option<&T> {
        self.state.0.get(name)?.as_ref().as_any().downcast_ref()
    }
    pub fn state_mut<T: Any>(&mut self, name: &str) -> Option<&mut T> {
        self.state
            .0
            .get(name)?
            .as_ref()
            .as_any()
            .downcast_ref::<T>()?;
        self.state_mut_map()
            .0
            .get_mut(name)?
            .as_mut()
            .as_any_mut()
            .downcast_mut()
    }
    pub fn remove_state(&mut self, name: &str) {
        if self.state.0.contains_key(name) {
            self.state_mut_map().0.remove(name);
        }
    }

    pub fn scopes(&self) -> &ScopeStore {
        &self.scopes
    }

    /// Current parse-visible state epoch. Rollback restores it; later mutations
    /// never reuse a prior branch's epoch. None means the allocator is exhausted
    /// and all memo lookups/inserts are permanently disabled for this context.
    pub fn memoization_state_version(&self) -> Option<usize> {
        self.scopes.memo_version()
    }

    /// Notify memoization before retrying a rule whose result can observe a
    /// caller-owned state mutation. This does not make opaque custom parsers safe
    /// or permit replay of stateful successes. Scope mutations do this internally.
    pub fn mark_memoization_state_changed(&mut self) {
        self.scopes.mark_memo_changed();
    }

    /// Changes participate in all parser checkpoints, independently of named user state.
    pub fn scopes_mut(&mut self) -> &mut ScopeStore {
        self.scopes_mut_store()
    }

    /// Runs in a lexical child scope. On success, names leave scope but source events remain.
    /// On error, cursors and all transactional values return to their state before entry.
    /// Manual enter/leave calls inside the operation must be balanced.
    /// As with transaction(), a panicking operation requires discarding the context.
    pub fn with_scope<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.transaction(|context| {
            context.scopes_mut().enter();
            let result = operation(context);
            context.scopes_mut().leave();
            result
        })
    }
    /// Records an expected name and returns [`Self::failure`]. With
    /// [`Diagnostics::DetailedOnFailure`], records nothing and returns an empty diagnostic.
    pub fn error(&mut self, expected: &str) -> ParseError {
        self.fail(expected);
        self.failure()
    }
    /// Current syntax diagnostic; offset zero and no expected names with
    /// [`Diagnostics::DetailedOnFailure`]. Does not trigger a detailed retry.
    pub fn name_failure(&self) -> Option<&names::Failure> {
        self.names_state.failure()
    }

    /// The committed error or labeled failure that ended the last failed parse, if any.
    /// It takes precedence over the farthest failure in [`Self::failure`].
    pub fn raised_failure(&self) -> Option<RaisedFailure> {
        self.raised
    }

    /// Returns a snapshot of the current syntax diagnostic in code-point offsets.
    /// Reading it does not advance cursors, reset state, replay parsing or change memo hits.
    /// Actual syntax failures take precedence over the successful-reach fallback; resource,
    /// name and raised failures retain their own precedence.
    ///
    /// In the Java-compatible grammar path, a custom parser reading this **before the
    /// enclosing public entry returns** sees only reach already recorded by completed
    /// transaction frames / nested entries and actual failures. Unlike Java's per-consume
    /// tracking, unrecorded successful consumption is absent: the intermediate success
    /// offset is a lower bound (Rust <= Java), not a live cursor or a final diagnostic.
    /// Once an actual syntax failure has been recorded, its offset agrees with Java even
    /// during parsing. After the public grammar entry returns, the final offset agrees.
    /// This intentional observation-time difference (#881) avoids per-node work under #197.
    /// It does not extend the grammar contract to the native PEG [`Self::parse`] entry,
    /// lexing sessions, or arbitrary custom code that changes acceptance based on the value.
    /// [`Diagnostics::DetailedOnFailure`] on a low-level context keeps empty diagnostics
    /// (offset zero) and this accessor never triggers a detailed retry.
    pub fn failure(&self) -> ParseError {
        if let Some(error) = &self.resource_failure {
            return error.clone();
        }
        if let Some(failure) = self.name_failure() {
            return failure.error();
        }
        if let Some(raised) = &self.raised {
            return raised.error();
        }
        ParseError {
            offset: self.code_point(if !self.classic_failure_seen {
                self.classic_max_reached.unwrap_or(self.farthest)
            } else {
                self.farthest
            }),
            expected: self.expected_names.strings(&self.expected),
        }
    }

    /// Starts a parser call; an outermost call resets the per-call work budgets.
    fn enter_call(&mut self) {
        if self.call_depth == 0 {
            self.longest_choice_attempts.clear();
        }
        self.call_depth += 1;
    }

    fn resource_error(&mut self, expected: &str) -> ParseError {
        let error = ParseError {
            offset: self.position(),
            expected: vec![expected.to_owned()],
        };
        self.stop_at_resource(error)
    }

    /// Keeps the first resource failure, and the farthest syntax failure found before it when
    /// that lies past it (#1194). Later unwinding records no further syntax failure here.
    fn stop_at_resource(&mut self, error: ParseError) -> ParseError {
        if let Some(first) = &self.resource_failure {
            return first.clone();
        }
        let result = self.resource_failure.insert(error).clone();
        let expected = std::mem::take(&mut self.expected);
        self.keep_syntax_before_limit(self.farthest, &expected);
        self.expected = expected;
        result
    }

    /// Offers a syntax failure (byte position) recorded before the limit that stopped the parse.
    fn keep_syntax_before_limit(&mut self, position: usize, expected: &[u32]) {
        let Some(limit) = &self.resource_failure else {
            return;
        };
        let offset = self.code_point(position);
        let known = self
            .resource_syntax
            .as_ref()
            .map_or(0, |known| known.offset);
        if offset <= limit.offset || offset < known {
            return;
        }
        let mut names = self.expected_names.strings(expected);
        if let Some(known) = self.resource_syntax.take().filter(|_| offset == known) {
            for name in known.expected {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        self.resource_syntax = Some(ParseError {
            offset,
            expected: names,
        });
    }

    /// The farthest syntax failure found before a resource limit stopped this context, when it
    /// lies past the limit that [`Self::failure`] returns (#1194). Always `None` with
    /// [`Diagnostics::DetailedOnFailure`], which records no syntax failure.
    pub fn syntax_failure_before_limit(&self) -> Option<&ParseError> {
        self.resource_syntax.as_ref()
    }

    pub fn parse<P: Parser + ?Sized>(&mut self, parser: &P) -> ParseResult {
        if let Some(error) = &self.resource_failure {
            return Err(error.clone());
        }
        if self.call_depth >= 256 {
            return Err(self.resource_error("parser calls below 256"));
        }
        self.enter_call();
        // An expression entry keeps the native source frontier, also inside a grammar.
        let frontier = std::mem::replace(&mut self.grammar_frontier, false);
        let result = self.transaction(|context| parser.parse(context));
        self.grammar_frontier = frontier;
        self.call_depth -= 1;
        self.finish_outermost_parse(result.is_ok());
        result
    }

    pub fn transaction<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        if let Some(error) = &self.resource_failure {
            return Err(error.clone());
        }
        let checkpoint = self.checkpoint();
        let result = operation(self);
        let result = match &self.resource_failure {
            Some(error) => Err(error.clone()),
            None => result,
        };
        if let Err(error) = &result {
            if let Some(&byte) = self
                .byte_offsets
                .get(error.offset)
                .filter(|_| self.options.diagnostics == Diagnostics::Detailed)
            {
                self.note_failure_reach(byte);
                if byte > self.farthest {
                    self.farthest = byte;
                    self.expected.clear();
                }
                if byte == self.farthest {
                    for expected in &error.expected {
                        let expected = self.expected_names.intern(expected);
                        if !self.expected.contains(&expected) {
                            self.expected.push(expected);
                        }
                    }
                }
            }
            self.restore(checkpoint);
        } else {
            self.commit_checkpoint(checkpoint);
        }
        result
    }

    /// Temporarily installs grammar rules/trivia policy; user state and input are shared.
    /// This accepts a prefix. Use an EOF parser or parse_detailed for full-input acceptance.
    /// Node rule IDs are local to this grammar; map each returned root with its own mapper.
    /// Custom callbacks observe intermediate success diagnostics until this entry returns;
    /// see [`Self::failure`] for the Java/Rust observation-time contract.
    pub fn parse_grammar(
        &mut self,
        rules: Vec<Rule>,
        root: usize,
        whitespace: bool,
    ) -> ParseResult {
        let grammar = share_grammar(rules);
        self.parse_shared_grammar(&grammar, root, whitespace)
    }

    /// Temporarily installs an immutable shared grammar while retaining this
    /// context's parse-local cursor, captures, nodes, scopes and user state.
    /// The previous grammar and trivia policy are restored on both success and
    /// ordinary parse failure. Reentrant parser/grammar calls share the 256-call
    /// budget; child grammars do not reset active expression nesting.
    pub fn parse_shared_grammar(
        &mut self,
        grammar: &SharedGrammar,
        root: usize,
        whitespace: bool,
    ) -> ParseResult {
        if let Some(error) = &self.resource_failure {
            return Err(error.clone());
        }
        if self.call_depth >= 256 {
            return Err(self.resource_error("parser calls below 256"));
        }
        self.enter_call();
        let previous_definition = self.lexical_trivia.take();
        let previous_goal = self.lexical_context.take();
        let outer_entry = self.rules.is_empty();
        let in_token_stream = self.token_stream_scope || self.lexing.is_some();
        let previous_token_stream_scope =
            std::mem::replace(&mut self.token_stream_scope, in_token_stream);
        let previous_lexing = if outer_entry {
            None
        } else {
            self.lexing.take()
        };
        let previous_owned_source = self.track_owned_source;
        let previous_rules = std::mem::replace(&mut self.rules, Arc::clone(grammar));
        let previous_rule_trivia = self.rule_trivia.take();
        self.track_owned_source |= shared_grammar_needs_owned_source(&self.rules);
        let previous_whitespace = std::mem::replace(&mut self.whitespace, whitespace);
        let previous_line_comments = std::mem::take(&mut self.line_comments);
        let safe_rules = if self.options.memoization == Memoization::SafeFailures {
            memo_safe_rules(grammar)
        } else {
            vec![]
        };
        let previous_safe_rules = std::mem::replace(&mut self.memo_safe_rules, safe_rules);
        let previous_body_nesting = self.rule_body_nesting.take();
        let previous_success_safe_rules = std::mem::take(&mut self.success_memo_safe_rules);
        let first_budget = self.first_budget();
        let first_sets = self
            .first_sets
            .as_ref()
            .map(|_| first::table(grammar, first_budget));
        let previous_first_sets = std::mem::replace(&mut self.first_sets, first_sets);
        let previous_failure_memo = std::mem::take(&mut self.failure_memo);
        let previous_success_memo = std::mem::take(&mut self.success_memo);
        let previous_session = self.grammar_session;
        let active_session = self.next_grammar_session;
        self.next_grammar_session = self.next_grammar_session.wrapping_add(1);
        self.grammar_session = active_session;
        // session を外した後も、何段入れ子になっても consumed の frontier を保つ。
        let previous_frontier = std::mem::replace(&mut self.grammar_frontier, !in_token_stream);
        let result = self.parse_expression(&Expr::Rule(root));
        self.grammar_frontier = previous_frontier;
        self.token_stream_scope = previous_token_stream_scope;
        self.failure_memo = previous_failure_memo;
        self.success_memo = previous_success_memo;
        self.rules = previous_rules;
        self.rule_trivia = previous_rule_trivia;
        self.track_owned_source = previous_owned_source;
        self.lexical_context = previous_goal;
        if !outer_entry {
            self.lexing = previous_lexing;
        }
        self.whitespace = previous_whitespace;
        self.line_comments = previous_line_comments;
        self.lexical_trivia = previous_definition;
        self.memo_safe_rules = previous_safe_rules;
        self.rule_body_nesting = previous_body_nesting;
        self.success_memo_safe_rules = previous_success_safe_rules;
        self.first_sets = previous_first_sets;
        self.grammar_session = previous_session;
        self.call_depth -= 1;
        self.finish_outermost_parse(result.is_ok());
        result
    }

    /// Temporarily changes sequence trivia handling, on both success and failure.
    /// Atomic parsers still consume only their own token syntax.
    pub fn with_trivia<T>(
        &mut self,
        whitespace: bool,
        operation: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.with_trivia_policy(whitespace, false, operation)
    }

    fn with_trivia_policy<T>(
        &mut self,
        whitespace: bool,
        line_comments: bool,
        operation: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous_definition = self.lexical_trivia.take();
        let previous = std::mem::replace(&mut self.whitespace, whitespace);
        let previous_line_comments = std::mem::replace(&mut self.line_comments, line_comments);
        let result = operation(self);
        self.whitespace = previous;
        self.line_comments = previous_line_comments;
        self.lexical_trivia = previous_definition;
        result
    }

    fn parse_expression(&mut self, expression: &Expr) -> ParseResult {
        let previous_owned_source = self.track_owned_source;
        self.track_owned_source |= expression_needs_owned_source(expression);
        let previous = self.token_mode;
        if previous.is_none() && requires_classic_mode(expression, &self.rules) {
            self.token_mode = Some(token::ParseMode::default());
            // Like parse_with_token_mode: Java's startParse of the outer frame (e.g.
            // MatchOnly around a successful Not) records its reach before begin (#838).
            if self.options.diagnostics == Diagnostics::Detailed {
                self.note_classic_entry();
            }
        }
        let start = self.position();
        let result = match self.expression(expression, self.call_depth) {
            Some(fragment) => {
                // Once per caller entry, never per expression node (#878). The successful
                // tail can consume beyond the last Java transaction frame.
                if self.options.diagnostics == Diagnostics::Detailed {
                    self.note_success_entry(expression);
                }
                Ok(ParseMatch {
                    span: fragment
                        .source
                        .as_deref()
                        .filter(|source| source.classic)
                        .map_or(
                            Span {
                                start,
                                end: self.position(),
                            },
                            |source| source.span,
                        ),
                    nodes: fragment.nodes,
                    captures: fragment.captures,
                })
            }
            None => Err(self.failure()),
        };
        self.token_mode = previous;
        self.track_owned_source = previous_owned_source;
        result
    }

    fn checkpoint(&mut self) -> Checkpoint {
        self.checkpoint_entering(None)
    }

    /// An expression entry also enters its Classic collector scope when tracing.
    fn checkpoint_entering(&mut self, expression: Option<&Expr>) -> Checkpoint {
        if self.options.memoization == Memoization::SafeFailures {
            self.failure_memo
                .observe_cursor(self.code_point(self.position));
            self.success_memo
                .observe_cursor(self.code_point(self.position));
        }
        let captures_nonempty = !self.captures.is_empty() || !self.owned_captures.is_empty();
        let captures_journal_mark = self.captures.checkpoint();
        let owned_captures_journal_mark = self.owned_captures.checkpoint();
        let state = (!self.state.0.is_empty()).then(|| Rc::clone(&self.state));
        let scopes_nonempty = !self.scopes.is_empty();
        let scopes_journal_mark = self.scopes.checkpoint();
        let metrics_counted = self.checkpoint_metrics.is_some();
        if let Some(metrics) = &mut self.checkpoint_metrics {
            metrics.opened += 1;
            if captures_nonempty || state.is_some() || scopes_nonempty {
                metrics.nonempty_payload_snapshots += 1;
            } else {
                metrics.empty_payload_checkpoints += 1;
            }
        }
        Checkpoint {
            match_cursor_policy: self.match_cursor_policy,
            position: self.position,
            matched_position: self.matched_position,
            nodes: self.nodes.len(),
            metrics_counted,
            captures_journal_mark,
            owned_captures_journal_mark,
            scopes_journal_mark,
            recoveries: self.recoveries.len(),
            tokens: Rc::clone(&self.tokens),
            token_trace: token_trace::Mark::enter(
                self.token_trace.as_mut(),
                expression,
                self.token_mode,
                !self.rules.is_empty(),
            ),
            state,
        }
    }

    fn commit_checkpoint(&mut self, checkpoint: Checkpoint) {
        self.captures.commit_checkpoint();
        self.owned_captures.commit_checkpoint();
        self.scopes.commit_checkpoint();
        if checkpoint.metrics_counted {
            if let Some(metrics) = &mut self.checkpoint_metrics {
                metrics.committed += 1;
            }
        }
    }

    fn restore(&mut self, checkpoint: Checkpoint) {
        if checkpoint.metrics_counted {
            if let Some(metrics) = &mut self.checkpoint_metrics {
                metrics.rolled_back += 1;
            }
        }
        if let Some(reuse) = &mut self.reuse {
            reuse.observe(self.position.max(self.matched_position));
        }
        self.match_cursor_policy = checkpoint.match_cursor_policy;
        self.position = checkpoint.position;
        self.matched_position = checkpoint.matched_position;
        self.nodes.truncate(checkpoint.nodes);
        self.tokens = checkpoint.tokens;
        checkpoint.token_trace.restore(self.token_trace.as_mut());
        self.recoveries.truncate(checkpoint.recoveries);
        self.captures
            .rollback_checkpoint(checkpoint.captures_journal_mark);
        self.owned_captures
            .rollback_checkpoint(checkpoint.owned_captures_journal_mark);
        if let Some(state) = checkpoint.state {
            self.state = state;
        } else if !self.state.0.is_empty() {
            if let Some(state) = Rc::get_mut(&mut self.state) {
                state.0.clear();
            } else {
                self.state = Rc::new(StateMap::default());
            }
        }
        self.scopes
            .rollback_checkpoint(checkpoint.scopes_journal_mark);
    }

    // Optional mode-only boundaries stay boxed across recursive parsing. Moving
    // Checkpoint values after recursion must not enlarge every native frame.
    #[inline(never)]
    fn finish_classic_candidate(&mut self, checkpoint: Option<Box<Checkpoint>>, commit: bool) {
        if let Some(checkpoint) = checkpoint {
            if commit {
                self.commit_checkpoint(*checkpoint);
            } else {
                self.restore(*checkpoint);
            }
        }
    }

    fn record_cow_copy(&mut self) {
        if let Some(metrics) = &mut self.checkpoint_metrics {
            metrics.copy_on_write_deep_copies += 1;
        }
    }

    fn state_mut_map(&mut self) -> &mut StateMap {
        if Rc::strong_count(&self.state) > 1 {
            self.record_cow_copy();
        }
        Rc::make_mut(&mut self.state)
    }

    fn scopes_mut_store(&mut self) -> &mut ScopeStore {
        &mut self.scopes
    }
    fn code_point(&self, byte: usize) -> usize {
        if self.code_point_offsets.is_empty() {
            assert!(
                byte <= self.input.len(),
                "parser maintains UTF-8 boundaries"
            );
            return byte;
        }
        self.code_point_offsets
            .get(byte)
            .copied()
            .filter(|&offset| offset != usize::MAX)
            .expect("parser maintains UTF-8 boundaries")
    }

    fn span(&self, start: usize) -> Span {
        Span {
            start: self.code_point(start),
            end: self.code_point(self.position),
        }
    }

    fn fail(&mut self, expected: &str) {
        self.fail_at(self.position, expected);
    }

    fn fail_without_expected(&mut self) {
        // The successful Classic watermark is only a fallback when neither entry
        // has failed. Native PEG failures must also select the real failure frontier.
        if self.options.diagnostics == Diagnostics::Detailed {
            self.classic_failure_seen = true;
            if let Some(frame) = self.diagnostic_frames.last_mut() {
                frame.classic_failure_seen = true;
            }
        }
        if self.options.diagnostics == Diagnostics::DetailedOnFailure {
            return;
        }
        let position = self.frontier(self.position);
        self.note_failure_reach(position);
        if let Some(frame) = self.diagnostic_frames.last_mut() {
            frame.record_position(position);
        }
        if position > self.farthest {
            self.farthest = position;
            self.expected.clear();
        }
    }

    fn fail_at(&mut self, position: usize, expected: &str) {
        if let Some(position) = self.failure_frontier(position) {
            let expected = self.expected_names.intern(expected);
            self.record_failure(position, expected);
        }
    }

    /// [`Self::fail_at`] for a Java Number internal parser, without hashing its name.
    fn fail_number_at(&mut self, position: usize, name: NumberName) {
        if let Some(position) = self.failure_frontier(position) {
            let expected = match self.number_names[name as usize] {
                u32::MAX => {
                    let id = self.expected_names.intern(NUMBER_NAMES[name as usize]);
                    self.number_names[name as usize] = id;
                    id
                }
                id => id,
            };
            self.record_failure(position, expected);
        }
    }

    /// The position a failure at `position` is recorded at, or `None` when it cannot
    /// contribute a name.
    #[inline]
    fn failure_frontier(&mut self, position: usize) -> Option<usize> {
        // The successful Classic watermark is only a fallback when neither entry
        // has failed. Native PEG failures must also select the real failure frontier.
        if self.options.diagnostics == Diagnostics::Detailed {
            self.classic_failure_seen = true;
            if let Some(frame) = self.diagnostic_frames.last_mut() {
                frame.classic_failure_seen = true;
            }
        }
        if self.options.diagnostics == Diagnostics::DetailedOnFailure {
            return None;
        }
        let position = self.frontier(position);
        // Failures behind both farthest positions cannot contribute a name.
        if position < self.farthest
            && self
                .diagnostic_frames
                .last()
                .is_none_or(|frame| frame.farthest.is_some_and(|farthest| position < farthest))
        {
            return None;
        }
        Some(position)
    }

    fn record_failure(&mut self, position: usize, expected: u32) {
        self.note_failure_reach(position);
        if let Some(diagnostic) = self.diagnostic_frames.last_mut() {
            diagnostic.record(position, expected);
        }
        if position > self.farthest {
            self.farthest = position;
            self.expected.clear();
        }
        if position == self.farthest && !self.expected.contains(&expected) {
            self.expected.push(expected);
        }
    }

    /// Where a failure at `position` (bytes) is recorded. Inside a grammar invocation
    /// this includes the matched reach, as a Java parse frame does (#706); expression
    /// entries such as [`Self::parse`] keep the source position. Classic token mode
    /// already passes the Java Classic position at each failure site.
    #[inline]
    pub(crate) fn frontier(&self, position: usize) -> usize {
        if self.token_mode.is_none() {
            self.frame_start(position)
        } else {
            position
        }
    }

    /// Where a rule invocation at `position` (bytes) starts: inside a grammar invocation
    /// at max(consumed, matched), Java's `ParseFrame` start, in Classic token mode too.
    /// A token-stream session keeps the consumed position: there the Java match-only
    /// terminals (`EMPTY`) see lexemes and Rust's matched cursor is not Java's. A grammar
    /// called inside a session clears `grammar_frontier` even after taking the session.
    #[inline]
    pub(crate) fn frame_start(&self, position: usize) -> usize {
        if self.grammar_frontier && self.lexing.is_none() {
            position.max(self.matched_position)
        } else {
            position
        }
    }

    fn replay_failure(&mut self, diagnostic: &FailureDiagnostic) {
        if self.options.diagnostics == Diagnostics::DetailedOnFailure {
            return;
        }
        self.classic_failure_seen |= diagnostic.classic_failure_seen;
        if let Some(reached) = diagnostic.classic_max_reached {
            self.classic_max_reached = Some(self.classic_max_reached.unwrap_or(0).max(reached));
        }
        if let Some(frame) = self.diagnostic_frames.last_mut() {
            frame.classic_failure_seen |= diagnostic.classic_failure_seen;
            if let Some(reached) = diagnostic.classic_max_reached {
                frame.classic_max_reached =
                    Some(frame.classic_max_reached.unwrap_or(0).max(reached));
            }
        }
        let Some(position) = diagnostic.farthest else {
            return;
        };
        self.replay_rule_failure(diagnostic);
        if let Some(frame) = self.diagnostic_frames.last_mut() {
            // The memoized stack was rebased onto the active rules above.
            let rules = std::mem::take(&mut frame.rules);
            frame.merge(diagnostic);
            frame.rules = rules;
        }
        match position.cmp(&self.farthest) {
            std::cmp::Ordering::Greater => {
                self.farthest = position;
                self.expected.clear();
                self.expected
                    .extend_from_slice(diagnostic.expected_values());
            }
            std::cmp::Ordering::Equal => {
                append_missing_expected(&mut self.expected, diagnostic.expected_values());
            }
            std::cmp::Ordering::Less => {}
        }
    }

    fn rule(&mut self, id: usize, depth: usize) -> Option<usize> {
        if cancellation::is_cancelled() {
            self.resource_error("request cancelled");
            return None;
        }
        if self.resource_failure.is_some() {
            return None;
        }
        if depth >= RULE_NESTING {
            self.resource_error("rule nesting below 256");
            return None;
        }
        self.deepest.0 = self.deepest.0.max(depth);
        if id >= self.rules.len() {
            self.fail("valid rule reference");
            return None;
        }
        let tracked = self.rule_stack_tracked();
        if tracked {
            self.enter_rule_frame(id);
        }
        let result = if self.reuse.is_some() {
            self.reusable_rule(id, depth)
        } else if self.options.memoization == Memoization::SafeFailures
            && self.names_state.frames.is_empty()
            && self
                .lexical_trivia
                .as_ref()
                .is_none_or(|trivia| trivia.number != 0)
            && self.lexical_context.is_none()
            // A result inside a block depends on the open levels, which the key omits.
            && self.indentation.is_empty()
            && self.scopes.memo_version().is_some()
            && self.memo_safe_rules.get(id).copied().unwrap_or(false)
        {
            self.memoized_rule(id, depth)
        } else {
            self.execute_rule(id, depth)
        };
        if tracked {
            self.leave_rule_frame(result.is_none());
        }
        result
    }

    /// Java registers a failed parser's `ParseFrame` as a failure candidate at its start,
    /// max(consumed, matched) (#753, #793). A failure site inside only sees the live
    /// matched cursor, which trivia or consumption lowers below a preceding LOOKAHEAD's
    /// reach. Call after restoring the entry checkpoint to record its start. It adds no expected
    /// name, which keeps memo replay and re-execution equal when a failure inside already
    /// reached the start. The matched cursor is not raised: LOOKAHEAD / UNTIL / EMPTY read
    /// it as Java's transaction cursor. Classic token mode records its failed frames itself,
    /// and the frontier keeps the consumed position in a token-stream session (#734).
    #[cold]
    #[inline(never)]
    fn fail_parser_frame(&mut self) {
        if self.token_mode.is_none()
            && self.resource_failure.is_none()
            && self.frontier(self.position) > self.position
        {
            self.fail_without_expected();
        }
    }

    /// Input remains after the root (#1118): a failure at the consumed cursor, outside every
    /// rule. As in Java, the matched reach (an `EMPTY` or a lookahead passed it) counts only
    /// when no failure was recorded or one got that far.
    #[cold]
    fn fail_trailing_input(&mut self) {
        let frontier = self.grammar_frontier;
        self.grammar_frontier &=
            !self.classic_failure_seen || self.farthest >= self.frontier(self.position);
        self.fail("end of input");
        self.grammar_frontier = frontier;
    }

    /// The successful Classic watermark at an implicit Classic entry (#838).
    #[cold]
    #[inline(never)]
    fn note_classic_entry(&mut self) {
        let reached = self.position.max(self.matched_position);
        self.classic_max_reached = Some(self.classic_max_reached.unwrap_or(0).max(reached));
    }

    /// Java also tracks consumption outside transaction frames. Record the final reach
    /// at the public expression/grammar entry, preserving Classic and native PEG contracts.
    /// Actual failures still take precedence over this fallback in failure().
    #[cold]
    #[inline(never)]
    fn note_success_entry(&mut self, expression: &Expr) {
        if self.token_mode.is_some()
            || !self.grammar_frontier
            || self.lexing.is_some()
            || matches!(expression, Expr::CatchLabels { .. })
        {
            return;
        }
        let reached = self.position.max(self.matched_position);
        self.classic_max_reached = Some(self.classic_max_reached.unwrap_or(0).max(reached));
        if let Some(frame) = self.diagnostic_frames.last_mut() {
            frame.classic_max_reached = Some(frame.classic_max_reached.unwrap_or(0).max(reached));
        }
    }

    /// Java's fallback reach after a successful parser frame (#826, #838, #872, #876): startParse
    /// max(consumed, matched), recorded before begin reset matched, and that of every
    /// enclosing frame (e.g. a Choice that reset before the Not or a MatchOnly around it).
    /// This is not a failure: a later real failure behind it still wins. The successful
    /// Classic watermark and memo diagnostics carry this reach in existing fields. A Not
    /// directly under MatchOnly runs in token mode and starts the fallback there. Native
    /// transaction frames also start it without a prior lookahead; token streams keep
    /// the consumed frontier, and explicit native PEG expression entries keep their contract.
    #[cold]
    #[inline(never)]
    fn note_success_frame_start(&mut self, expression: &Expr, checkpoint: &Checkpoint) {
        if matches!(expression, Expr::CatchLabels { .. })
            || !self.grammar_frontier
            || self.lexing.is_some()
        {
            return;
        }
        if let Expr::JavaUntil(terminator) = expression {
            self.note_until_failures(terminator, checkpoint);
        }
        let reached = checkpoint
            .position
            .max(checkpoint.matched_position)
            .max(self.position)
            .max(self.matched_position);
        self.classic_max_reached = Some(self.classic_max_reached.unwrap_or(0).max(reached));
        if let Some(frame) = self.diagnostic_frames.last_mut() {
            frame.classic_max_reached = Some(frame.classic_max_reached.unwrap_or(0).max(reached));
        }
    }

    /// Summarize native UNTIL's rejected MatchOnly probes in the existing Detailed
    /// recorder, without adding work to its scan loop or diagnostics-off path (#826).
    /// After consuming, the last rejection precedes a matched terminator by one CP;
    /// without a terminator the EOF probe itself failed. An immediate match rejects
    /// nothing. Record the historical offset directly, not the current matched frontier.
    #[cold]
    #[inline(never)]
    fn note_until_failures(&mut self, terminator: &str, checkpoint: &Checkpoint) {
        let failed_at = if self.matched_position == self.position {
            self.position
        } else if self.position > checkpoint.position {
            self.byte_offsets[self.position() - 1]
        } else {
            return;
        };
        // The first rejected probe can be ahead of every later one when owner reset
        // is false and a preceding lookahead passed the eventual terminator.
        let first = if checkpoint.match_cursor_policy.reset {
            checkpoint.position
        } else {
            checkpoint.position.max(checkpoint.matched_position)
        };
        self.classic_failure_seen = true;
        if let Some(frame) = self.diagnostic_frames.last_mut() {
            frame.classic_failure_seen = true;
        }
        let expected = self.expected_names.intern(terminator);
        self.record_failure(failed_at.max(first), expected);
    }

    // A no-cache recursive rule must not retain the large memo snapshot/key
    // frame. In particular name-resolution rules still reach their depth guard
    // on the default 2 MiB thread stack after the state-version key was added.
    #[inline(never)]
    fn execute_rule(&mut self, id: usize, depth: usize) -> Option<usize> {
        let rules = Arc::clone(&self.rules);
        let start = self.position;
        let count = self.nodes.len();
        match self.expression(&rules[id].expression, depth + 1) {
            Some(fragment) => Some(self.build_rule_node(id, start, fragment)),
            None => {
                self.position = start;
                self.nodes.truncate(count);
                None
            }
        }
    }

    #[inline(never)]
    fn memoized_rule(&mut self, id: usize, depth: usize) -> Option<usize> {
        // Java's Chain disables matched-cursor reset before memo lookup. expression()
        // does the same for every Chain counterpart, but waiting until a miss gives
        // (!Num 'x') | Num two different keys (#794). Metadata, lexical policy scopes,
        // rule effects, back-reference checks and COMMIT/LABEL add no parser frame (#809).
        // Rule/expression depth guards stay intact.
        let parent_reset = self.match_cursor_policy.reset;
        let mut expression = &self.rules[id].expression;
        while let Some(child) = java_owner_transparent_child(expression) {
            expression = child;
        }
        if java_chain_disables_owner_reset(expression) {
            self.match_cursor_policy.reset = false;
        }
        let key = FailureMemoKey::new(id, self.position, self.matched_position, self.whitespace)
            .with_match_policy(self.match_cursor_policy)
            .with_token_mode(self.token_mode)
            .with_owned_source(self.track_owned_source)
            .with_line_comments(self.line_comments)
            .with_grammar_frontier(self.grammar_frontier)
            .with_named_trivia(
                self.lexical_trivia
                    .as_ref()
                    .map_or(0, |trivia| trivia.number),
            )
            .with_state_version(self.scopes.memo_version().expect("memo version checked"));
        let position = self.code_point(self.position);
        if let Some(result) = self.probe_rule_memo(position, &key, depth) {
            return result;
        }
        let success = self.token_trace.is_none();
        let capture_mark = if success {
            self.captures.checkpoint()
        } else {
            self.captures.journal.len()
        };
        let detailed = self.options.diagnostics == Diagnostics::Detailed;
        if detailed {
            self.diagnostic_frames.push(FailureDiagnostic {
                rules_base: self.active_rule_depth(),
                ..FailureDiagnostic::default()
            });
        }
        let call = MemoCall {
            key,
            position,
            count: self.nodes.len(),
            capture_mark,
            detailed,
            success,
            start_depth: (depth, self.expression_depth),
            outer_deepest: self.deepest,
        };
        self.deepest = call.start_depth;
        let result = self.execute_rule(id, depth);
        self.finish_rule_memo(call, result);
        // Ordinary Chain failure retains the owner's false policy in both modes (#809).
        // Resource failure still restores the state from before lookup normalization.
        if result.is_none() && self.resource_failure.is_some() {
            self.match_cursor_policy.reset = parent_reset;
        }
        result
    }

    #[inline(never)]
    fn probe_rule_memo(
        &mut self,
        position: usize,
        key: &FailureMemoKey,
        depth: usize,
    ) -> Option<Option<usize>> {
        let diagnostic = self.failure_memo.probe(position, key).cloned();
        if let Some(diagnostic) =
            diagnostic.filter(|entry| self.replay_fits_nesting(entry.memo_depth, depth))
        {
            self.memoized_failure_hits += 1;
            self.replay_failure(&diagnostic);
            // The entry distinguishes ordinary from committed / labeled failures (#700).
            self.raised = diagnostic.raised.as_deref().map(|raised| raised.failure);
            if let Some(raised) = diagnostic.raised.as_deref() {
                self.rule_stacks.raised.clear();
                self.rule_stacks.raised.extend_from_slice(&raised.rules);
            }
            if let Some((matched, policy)) = diagnostic.failure_end {
                self.matched_position = matched;
                self.match_cursor_policy = policy;
            }
            return Some(None);
        }
        if self.token_trace.is_none() {
            if let Some(entry) = self.success_memo.probe(position, key).cloned() {
                if self.replay_fits_nesting(entry.diagnostic.memo_depth, depth) {
                    self.memoized_success_hits += 1;
                    return Some(Some(self.replay_success(&entry)));
                }
            }
        }
        None
    }

    /// Whether evaluating the recorded rule from here stays within both nesting limits, so a
    /// replay never hides the resource failure an evaluation would report. Refusing every deeper
    /// retry instead re-evaluated nested rules exponentially (#1188). The enclosing memo frame
    /// inherits the replayed nesting.
    fn replay_fits_nesting(&mut self, memo: MemoDepth, depth: usize) -> bool {
        let rule = depth + memo.deepest_rule - memo.rule;
        let expression = self.expression_depth + memo.deepest_expression - memo.expression;
        // FIRST-set exclusion depends on the remaining nesting: deeper, the bounded walk may
        // answer `unknown` and the candidate is evaluated. Reserve the grammar's own nesting.
        let fits = depth <= memo.rule && self.expression_depth <= memo.expression
            || rule < RULE_NESTING
                && expression <= first::EXPRESSION_NESTING
                && (self.first_sets.is_none()
                    || expression + self.rule_body_nesting() <= first::EXPRESSION_NESTING);
        if fits {
            self.deepest = (self.deepest.0.max(rule), self.deepest.1.max(expression));
        }
        fits
    }

    /// Deepest expression nesting written in a memoizable rule body, computed on first use.
    fn rule_body_nesting(&mut self) -> usize {
        if self.rule_body_nesting.is_none() {
            let nesting = memoizable_body_nesting(&self.rules, &self.memo_safe_rules);
            self.rule_body_nesting = Some(nesting);
        }
        self.rule_body_nesting.unwrap_or(first::EXPRESSION_NESTING)
    }

    #[inline(never)]
    fn finish_rule_memo(&mut self, call: MemoCall, result: Option<usize>) {
        let mut diagnostic = if call.detailed {
            let diagnostic = self
                .diagnostic_frames
                .pop()
                .expect("memoized rule installed a diagnostic frame");
            if let Some(parent) = self.diagnostic_frames.last_mut() {
                parent.merge(&diagnostic);
            }
            diagnostic
        } else {
            FailureDiagnostic::default()
        };
        diagnostic.memo_depth = MemoDepth {
            rule: call.start_depth.0,
            expression: call.start_depth.1,
            deepest_rule: self.deepest.0,
            deepest_expression: self.deepest.1,
        };
        self.deepest = (
            self.deepest.0.max(call.outer_deepest.0),
            self.deepest.1.max(call.outer_deepest.1),
        );
        if result.is_none() {
            diagnostic.failure_end = Some((self.matched_position, self.match_cursor_policy));
        }
        // Resource exhaustion and epoch exhaustion are never cacheable failures.
        if self.resource_failure.is_none() && self.scopes.memo_version().is_some() {
            if let Some(root) = result {
                if call.success {
                    self.memoize_success(
                        call.position,
                        call.key,
                        call.count,
                        root,
                        call.capture_mark,
                        diagnostic,
                    );
                }
            } else {
                diagnostic.raised = self.raised.map(|failure| {
                    Rc::new(rule_stack::RaisedMemo {
                        failure,
                        rules: self.rule_stacks.raised.as_slice().into(),
                    })
                });
                diagnostic.memo_expected_text_bytes =
                    diagnostic
                        .expected_values()
                        .iter()
                        .fold(0_usize, |bytes, &id| {
                            bytes
                                .saturating_add(self.expected_names.name(id).len())
                                .saturating_add(32)
                        });
                self.failure_memo.insert(
                    call.position / FAILURE_MEMO_BUCKET_SIZE,
                    call.key,
                    diagnostic,
                );
            }
        }
        if call.success {
            self.captures.commit_checkpoint();
        }
    }

    /// Snapshot only the newly appended pure arena. No public NodeId, mutable
    /// TokenInfo, scope, owned binding, or user value can be retained here.
    #[inline(never)]
    fn memoize_success(
        &mut self,
        position: usize,
        key: FailureMemoKey,
        start: usize,
        root: usize,
        capture_mark: usize,
        mut diagnostic: FailureDiagnostic,
    ) {
        // Failure-only parses keep their historical zero-extra-allocation path.
        // Compute the stronger proof lazily on the first completed safe rule.
        if self.success_memo_safe_rules.len() != self.rules.len() {
            self.success_memo_safe_rules = memo_success_safe_rules(&self.rules);
        }
        if !self
            .success_memo_safe_rules
            .get(key.rule)
            .copied()
            .unwrap_or(false)
        {
            return;
        }
        let limit = self
            .success_memo
            .snapshot_room(position / FAILURE_MEMO_BUCKET_SIZE, &key);
        if diagnostic.retained_bytes() > limit {
            self.success_memo.budget_misses = self.success_memo.budget_misses.saturating_add(1);
            return;
        }
        let mut text_bytes = 0_usize;
        for &id in diagnostic.expected_values() {
            text_bytes = text_bytes
                .saturating_add(self.expected_names.name(id).len())
                .saturating_add(32);
            if text_bytes > limit {
                break;
            }
        }
        diagnostic.memo_expected_text_bytes = text_bytes;
        let nodes = &self.nodes[start..];
        let journal = &self.captures.journal[capture_mark..];
        let mut bytes = std::mem::size_of::<SuccessMemo>()
            .saturating_add(std::mem::size_of_val(nodes))
            .saturating_add(std::mem::size_of_val(journal))
            .saturating_add(journal.len().saturating_mul(std::mem::size_of::<Span>()))
            .saturating_add(diagnostic.retained_bytes());
        if let Some(source) = &self.rule_result_source {
            bytes = bytes
                .saturating_add(std::mem::size_of::<FragmentSource>())
                .saturating_add(source.text.as_ref().map_or(0, |text| {
                    text.len().saturating_add(std::mem::size_of::<Arc<str>>())
                }));
        }
        if bytes > limit {
            self.success_memo.budget_misses = self.success_memo.budget_misses.saturating_add(1);
            return;
        }
        for node in nodes {
            bytes = bytes
                .saturating_add(std::mem::size_of_val(node.children.as_slice()))
                .saturating_add(std::mem::size_of_val(node.captures.as_slice()));
            for capture in &node.captures {
                bytes = bytes.saturating_add(std::mem::size_of_val(capture.nodes.as_slice()));
            }
            if bytes > limit {
                self.success_memo.budget_misses = self.success_memo.budget_misses.saturating_add(1);
                return;
            }
            // Fail closed if a future pure expression introduces foreign edges.
            if node
                .children
                .iter()
                .chain(node.captures.iter().flat_map(|c| &c.nodes))
                .any(|&id| id < start || id >= self.nodes.len())
            {
                self.success_memo.budget_misses = self.success_memo.budget_misses.saturating_add(1);
                return;
            }
        }
        let Some(token_bytes) = token::MemoTokens::measure_bounded(
            &self.tokens,
            start,
            self.nodes.len(),
            limit.saturating_sub(bytes),
        ) else {
            self.success_memo.budget_misses = self.success_memo.budget_misses.saturating_add(1);
            return;
        };
        bytes = bytes.saturating_add(token_bytes);
        if bytes > limit || self.tokens.calls.range(start..).next().is_some() {
            self.success_memo.budget_misses = self.success_memo.budget_misses.saturating_add(1);
            return;
        }
        let mut nodes = nodes.to_vec();
        for node in &mut nodes {
            for child in node
                .children
                .iter_mut()
                .chain(node.captures.iter_mut().flat_map(|c| &mut c.nodes))
            {
                *child -= start;
            }
        }
        // Journal order matters for repeated names. Values themselves are immutable
        // input spans; record only this successful branch's appended occurrences.
        let mut counts = HashMap::new();
        let mut captures = Vec::with_capacity(journal.len());
        for &name in journal.iter().rev() {
            let count = counts.entry(name).or_insert(0);
            let spans = &self.captures.values[name];
            *count += 1;
            captures.push((name, spans[spans.len() - *count]));
        }
        captures.reverse();
        self.success_memo.insert(
            position / FAILURE_MEMO_BUCKET_SIZE,
            key,
            Rc::new(SuccessMemo {
                result_source: self.rule_result_source.clone(),
                nodes,
                tokens: token::MemoTokens::capture(&self.tokens, start, self.nodes.len()),
                root: root - start,
                captures,
                consumed: self.position,
                matched: self.matched_position,
                policy: self.match_cursor_policy,
                diagnostic,
                bytes,
            }),
        );
    }

    #[inline(never)]
    fn replay_success(&mut self, entry: &SuccessMemo) -> usize {
        let start = self.nodes.len();
        for node in &entry.nodes {
            let mut node = node.clone();
            for child in node
                .children
                .iter_mut()
                .chain(node.captures.iter_mut().flat_map(|c| &mut c.nodes))
            {
                *child += start;
            }
            self.nodes.push(node);
        }
        entry.tokens.replay(self, start);
        for &(name, span) in &entry.captures {
            self.captures.push(name, span);
        }
        self.position = entry.consumed;
        self.matched_position = entry.matched;
        self.match_cursor_policy = entry.policy;
        self.replay_failure(&entry.diagnostic);
        self.rule_result_source = entry.result_source.clone();
        start + entry.root
    }

    #[inline(never)]
    fn build_rule_node(&mut self, id: usize, start: usize, fragment: Fragment) -> usize {
        // Choice が返す Parsed の原文は、commit した CST の原文と区別する。
        // Classic の他の本体は Java LazyChain と同じく、rule 自身の収集 token を返す。
        // virtual 種別では rule の収集が生成 "" になり得るので、本体が Choice の rule（Java LazyChoice）は
        // classic_meta_node と同じく入力由来の選択も返す（@f / InputCaptureBoundary の入力判定、#1023 C）。
        // rule 参照だけの本体は Java の 1 要素 LazyChain なので、内側の rule が返した原文（選択した子・生成
        // text）ではなく自身の収集を返す。本体が Sequence[rule 参照]（UBNF の形）の rule と同じ値になる（#1023）。
        let reference_only =
            self.token_mode.is_some() && matches!(self.rules[id].expression, Expr::Rule(_));
        self.rule_result_source = fragment
            .source
            .as_deref()
            .filter(|_| !reference_only)
            .and_then(|source| match source.parsed_source.as_deref() {
                Some(parsed) => Some(parsed),
                None => self.token_mode.is_none().then_some(source),
            })
            .filter(|source| {
                self.track_owned_source
                    || source.text.is_some()
                    || source.generated
                    || (self.token_mode().kind.is_virtual()
                        && matches!(fragment.nodes.as_slice(), [node] if matches!(
                            self.tokens.values.get(node).and_then(|info| info.parser_label()),
                            Some("Choice" | "LongestChoice" | "UniqueLongestChoice")
                        )))
            })
            .map(|source| Box::new(source.clone()));
        if self.token_mode.is_none()
            && self
                .rule_result_source
                .as_deref()
                .is_some_and(token::other_kind_classic)
        {
            self.collect_native_rule_result(id);
        }
        let fragment = self.collect_rule_fragment(fragment, start);
        let classic = fragment
            .source
            .as_deref()
            .filter(|source| source.classic)
            .cloned();
        let node_id = self.nodes.len();
        self.nodes.push(Node {
            rule: id,
            span: classic
                .as_ref()
                .map_or_else(|| self.span(start), |source| source.span),
            children: fragment.nodes,
            captures: fragment.captures,
        });
        if let Some(source) = classic {
            self.mark_classic_node(node_id, &source);
        }
        node_id
    }

    /// The rule's collected fragment: the Classic collection under a token mode. A non-Classic
    /// rule whose body returned a Classic source is a Java consumed collector of its body
    /// (LazyChain, LazyChoice), so its committed token is what
    /// a one-child collector collects from that body (`collect_native_child`): the body's
    /// collection, including plain input that has no CST node. Only the CST keeps the Classic
    /// contract: nodes of another kind leave the rule node as before.
    #[inline(never)]
    fn collect_rule_fragment(&self, mut fragment: Fragment, start: usize) -> Fragment {
        if self.token_mode.is_some()
            || !fragment
                .source
                .as_deref()
                .is_some_and(|source| source.classic)
        {
            return self.collect_classic_fragment(fragment, self.token_mode().kind);
        }
        // Without the nodes, the collection moves no Vec.
        let mut body = Fragment {
            source: fragment.source.take(),
            ..Fragment::default()
        };
        self.collect_native_child(&mut body, start);
        fragment.source = body.source;
        self.retain_kind_nodes(&mut fragment, token::TokenKind::Consumed);
        fragment
    }

    /// A non-Choice rule is a Java LazyChain, a consumed collector: a Classic child of another
    /// kind (a low-level MatchOnly) contributes nothing, so the non-Classic rule returns "" at
    /// the consumed cursor as a Sequence of that child does (#1023 A).
    #[inline(never)]
    fn collect_native_rule_result(&mut self, id: usize) {
        if matches!(
            self.rules[id].expression,
            Expr::Choice(_)
                | Expr::LongestChoice(_)
                | Expr::UniqueLongestChoice(_)
                | Expr::PredictiveChoice { .. }
        ) {
            return;
        }
        let at = self.code_point(self.position);
        if let Some(source) = self.rule_result_source.as_deref_mut() {
            *source = FragmentSource {
                parsed_source: None,
                span: Span { start: at, end: at },
                kind: token::TokenKind::Consumed,
                classic: true,
                generated: false,
                text: None,
            };
        }
    }

    // Every nesting level of every combinator holds this frame, and on a debug build each
    // temporary and match binding takes its own slot. Keep only the checkpoint and the
    // result here; the entry checks, the transaction setup and the dispatch are separate
    // non-inline functions whose frames are released before the child runs (#1205).
    fn expression(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        if !self.enter_expression() {
            return None;
        }
        // Metadata has no Java parser/transaction counterpart. In particular, a failed
        // child must retain its own cursor policy exactly as without this wrapper.
        if let Expr::MetadataCapture(name, child) = expression {
            return self.expression_metadata_capture(name, child, depth);
        }
        // Transfer the checkpoint in the non-recursive helper. Moving it by value here
        // reserves another full checkpoint in debug frames (notably on stable Rust).
        let mut checkpoint = self.expression_checkpoint(expression);
        let parent_policy = self.match_cursor_policy;
        let java_transaction = self.begin_expression_transaction(expression);
        let result = self.expression_dispatch(expression, depth);
        self.finish_expression(
            expression,
            result,
            &mut checkpoint,
            parent_policy,
            java_transaction,
        )
    }

    /// Admits one more active expression frame, or records why not. Kept out of the
    /// recursive `expression` frame (#1205).
    #[inline(never)]
    fn enter_expression(&mut self) -> bool {
        if cancellation::is_cancelled() {
            self.resource_error("request cancelled");
            return false;
        }
        // Wrappers do not increase rule depth. Bound their active frames separately,
        // including frames retained across a custom callback or child grammar entry.
        if self.resource_failure.is_some() {
            return false;
        }
        if self.expression_depth >= first::EXPRESSION_NESTING {
            self.resource_error("expression nesting below 1024");
            return false;
        }
        // A new attempt: every combinator observes a raised failure before it starts
        // another one, so anything still pending here was caught.
        self.raised = None;
        self.expression_depth += 1;
        self.deepest.1 = self.deepest.1.max(self.expression_depth);
        true
    }

    /// Java Chain / Transaction.begin effects of entering `expression`; returns whether it
    /// is a Java transaction. Kept out of the recursive `expression` frame (#1205).
    #[inline(never)]
    fn begin_expression_transaction(&mut self, expression: &Expr) -> bool {
        // Chain sets the policy before beginning its own transaction, so a Sequence
        // changes the policy for following siblings even when it fails (#809).
        // These built-in lexical parsers are also Chain implementations in Java.
        if java_chain_disables_owner_reset(expression) {
            self.match_cursor_policy.reset = false;
        }
        let java_transaction = matches!(
            expression,
            Expr::NonOrdered(_)
                | Expr::OwnedCapture(_, _)
                | Expr::CaptureScope(_)
                | Expr::MatchOnly(_)
                | Expr::InvertMatch(_)
                | Expr::JavaEmpty
                | Expr::JavaLookahead { .. }
                | Expr::JavaUntil(_)
                | Expr::JavaOptional(_)
                | Expr::JavaRepeat { .. }
                | Expr::JavaTerminatedRepeat { .. }
                | Expr::ZeroMatch(_)
                | Expr::Choice(_)
                | Expr::LongestChoice(_)
                | Expr::UniqueLongestChoice(_)
                | Expr::PredictiveChoice { .. }
                | Expr::Recovery { .. }
                | Expr::CatchLabels { .. }
                | Expr::NameResolutionScope { .. }
                | Expr::SemanticPredicateScope { .. }
                | Expr::NamePredicate { .. }
                | Expr::SemanticPredicate { .. }
        );
        let no_repeat_attempt = matches!(expression,
            Expr::Repeat { min, max: Some(max), .. }
            | Expr::JavaRepeat { min, max: Some(max), .. }
            | Expr::JavaTerminatedRepeat { min, max: Some(max), .. }
                if *max == 0 || *max < *min);
        if java_transaction {
            // Transaction.begin resets every Java frame, including ordinary calls (#829).
            // Chain has already disabled reset above; zero-attempt Occurs preserves matched.
            // Choice families start each candidate separately below (and in token.rs).
            if !no_repeat_attempt
                && self.match_cursor_policy.reset
                && !matches!(
                    expression,
                    Expr::Choice(_)
                        | Expr::PredictiveChoice { .. }
                        | Expr::LongestChoice(_)
                        | Expr::UniqueLongestChoice(_)
                )
            {
                self.matched_position = self.position;
            }
            if matches!(expression, Expr::NonOrdered(_)) {
                self.match_cursor_policy.non_ordered = true;
            }
        }
        java_transaction
    }

    /// Dispatch on the variant. Kept out of the recursive `expression` frame (#1205).
    /// No arm binds a field: each binding would take a slot of this frame, which every
    /// nesting level also holds. Variants whose handler takes fields go through
    /// `expression_with_fields` (or the hot Rule / Sequence helpers).
    #[inline(never)]
    fn expression_dispatch(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        // Recursive combinators bypass the large general dispatch frame.
        match expression {
            Expr::MatchOnly(_)
            | Expr::InvertMatch(_)
            | Expr::StopInvert(_)
            | Expr::StopConsume(_) => self.classic_wrapper(expression, depth),
            Expr::Rule(_) => self.expression_rule_reference(expression, depth),
            Expr::Sequence(_) => self.expression_sequence(expression, depth),
            Expr::LexicalContextScope { .. }
            | Expr::IndentationScope(_)
            | Expr::LexicalTriviaScope { .. }
            | Expr::TriviaScope { .. }
            | Expr::NonOrdered(_)
            | Expr::Choice(_)
            | Expr::LongestChoice(_)
            | Expr::UniqueLongestChoice(_)
            | Expr::PredictiveChoice { .. }
            | Expr::NameResolutionScope { .. }
            | Expr::NamePredicate { .. }
            | Expr::CaptureScope(_) => self.expression_with_fields(expression, depth),
            Expr::SemanticPredicate { .. } | Expr::SemanticPredicateScope { .. } => {
                self.expression_semantic_predicate(expression, depth)
            }
            Expr::Custom(_) | Expr::CustomWith { .. } => self.expression_custom(expression, depth),
            Expr::Recovery { .. } => self.expression_recovery(expression, depth),
            Expr::Optional(_) | Expr::JavaOptional(_) => {
                self.expression_optional(expression, depth)
            }
            Expr::Repeat { .. } | Expr::JavaRepeat { .. } | Expr::ZeroMatch(_) => {
                self.expression_repeat(expression, depth)
            }
            Expr::JavaTerminatedRepeat { .. } => {
                self.expression_terminated_repeat(expression, depth)
            }
            Expr::Lookahead { .. } | Expr::JavaNot(_) => {
                self.expression_lookahead(expression, depth)
            }
            Expr::Capture(_, _) | Expr::OwnedCapture(_, _) => {
                self.expression_capture(expression, depth)
            }
            Expr::RuleEffects { .. } => self.expression_rule_effects(expression, depth),
            Expr::CaptureEquality { .. } => self.expression_capture_equality(expression, depth),
            Expr::TextValue(_)
            | Expr::ValueBoundary(_)
            | Expr::CaptureBoundary(_, _)
            | Expr::InputCaptureBoundary(_, _) => self.expression_value_boundary(expression, depth),
            Expr::Commit { .. } | Expr::Label { .. } | Expr::CatchLabels { .. } => {
                self.expression_raising(expression, depth)
            }
            Expr::Character { .. } => self.classic_atom(expression, depth),
            _ if self.token_mode.is_some() => self.classic_atom(expression, depth),
            _ => self.expression_inner(expression, depth),
        }
    }

    #[inline(never)]
    fn expression_rule_reference(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        let Expr::Rule(rule) = expression else {
            unreachable!("rule reference dispatched by variant")
        };
        if self.track_owned_source {
            self.expression_rule(*rule, depth)
        } else {
            self.expression_untracked_rule(*rule, depth)
        }
    }

    #[inline(never)]
    fn expression_sequence(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        let Expr::Sequence(elements) = expression else {
            unreachable!("sequence dispatched by variant")
        };
        self.sequence(elements, depth)
    }

    /// The dispatch arms that pass fields to their handler (#1205).
    #[inline(never)]
    fn expression_with_fields(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::LexicalContextScope { child, terminals } => {
                self.expression_with_lexical_context(child, terminals, depth)
            }
            Expr::IndentationScope(child) => self.expression_with_indentation_scope(child, depth),
            Expr::LexicalTriviaScope { child, definition } => {
                self.expression_with_lexical_trivia(child, definition, depth)
            }
            Expr::TriviaScope {
                child,
                whitespace,
                line_comments,
            } => self.with_trivia_policy(*whitespace, *line_comments, |context| {
                context.expression(child, depth)
            }),
            Expr::NonOrdered(children) => self.non_ordered(children, depth),
            Expr::Choice(alternatives) => self.ordered_choice(alternatives.iter(), depth),
            Expr::LongestChoice(alternatives) => self.longest_choice(alternatives, depth, false),
            Expr::UniqueLongestChoice(alternatives) => {
                self.longest_choice(alternatives, depth, true)
            }
            Expr::PredictiveChoice {
                alternatives,
                predictors,
            } => self.predictive_choice(alternatives, predictors, depth),
            Expr::NameResolutionScope {
                child,
                requirements,
            } => self.name_scope(child, requirements, depth),
            Expr::NamePredicate {
                child,
                snapshot,
                version,
                capture,
                kind,
            } => self.name_predicate(child, snapshot, version, capture, kind, depth),
            Expr::CaptureScope(child) => self.expression_capture_scope(child, depth),
            _ => unreachable!("dispatched by variant"),
        }
    }

    #[inline(never)]
    fn expression_checkpoint(&mut self, expression: &Expr) -> Option<Checkpoint> {
        Some(self.checkpoint_entering(Some(expression)))
    }

    // Rule token construction must not enlarge every recursive combinator frame.
    #[inline(never)]
    fn expression_untracked_rule(&mut self, rule: usize, depth: usize) -> Option<Fragment> {
        self.rule(rule, depth).map(|id| Fragment {
            nodes: vec![id],
            captures: Vec::new(),
            source: self
                .tokens
                .values
                .get(&id)
                .map(|value| {
                    Box::new(FragmentSource {
                        parsed_source: self.rule_result_source.take(),
                        span: self.nodes[id].span,
                        kind: value.kind,
                        classic: value.classic,
                        generated: matches!(value.source, token::TokenSource::Generated { .. }),
                        text: value.source.owned_shared().map(Box::new),
                    })
                })
                .or_else(|| self.rule_result_source.take()),
        })
    }

    // 原文の分離処理で再帰 dispatch の stack frame を増やさない。
    #[inline(never)]
    fn expression_rule(&mut self, rule: usize, depth: usize) -> Option<Fragment> {
        let id = self.rule(rule, depth)?;
        let result_source = self.rule_result_source.take();
        let committed_source = self.tokens.values.get(&id).map(|value| {
            Box::new(FragmentSource {
                parsed_source: None,
                span: self.nodes[id].span,
                kind: value.kind,
                classic: value.classic,
                generated: matches!(value.source, token::TokenSource::Generated { .. }),
                // A rule's own generated "" is a virtual collection that kept nothing, as a
                // collector's returned source has no text: capture_owned anchors it at the cursor.
                text: value
                    .source
                    .owned_shared()
                    .filter(|text| {
                        !text.is_empty()
                            || matches!(value.source, token::TokenSource::Projected { .. })
                    })
                    .map(Box::new),
            })
        });
        let classic = committed_source
            .as_deref()
            .is_some_and(|source| source.classic);
        let source = if classic {
            let mut source = committed_source;
            if let Some(source) = source.as_mut() {
                source.parsed_source = result_source;
            }
            source
        } else {
            result_source.or(committed_source)
        };
        Some(Fragment {
            nodes: vec![id],
            captures: Vec::new(),
            source,
        })
    }

    // Keep source/trace post-processing out of the recursive dispatch frame.
    #[inline(never)]
    fn finish_expression(
        &mut self,
        expression: &Expr,
        result: Option<Fragment>,
        checkpoint: &mut Option<Checkpoint>,
        parent_policy: MatchCursorPolicy,
        java_transaction: bool,
    ) -> Option<Fragment> {
        let checkpoint = checkpoint.take().expect("expression entry checkpoint");
        let result = if self.resource_failure.is_some() {
            None
        } else {
            result.map(|mut fragment| {
                if self.token_mode.is_some() {
                    if let Some(label) = classic_collector_label(expression) {
                        fragment = self.classic_meta_node(fragment, self.token_mode().kind, label);
                    }
                    if fragment.source.is_none() {
                        let kind = self.token_mode().kind;
                        let anchor = if kind.is_real() {
                            self.code_point(self.mode_cursor())
                        } else {
                            0
                        };
                        fragment.source = Some(Box::new(FragmentSource {
                            parsed_source: None,
                            span: Span {
                                start: anchor,
                                end: anchor,
                            },
                            kind,
                            classic: true,
                            generated: false,
                            text: None,
                        }));
                    }
                }
                if self.token_mode.is_none()
                    && matches!(
                        expression,
                        Expr::Optional(_) | Expr::JavaOptional(_) | Expr::Recovery { .. }
                    )
                {
                    // consumed の collector は先読みの Parsed 原文を引き継がず、投影は集める。
                    self.collect_native_child(&mut fragment, checkpoint.position);
                } else if self.token_mode.is_none()
                    && matches!(
                        expression,
                        Expr::Choice(_)
                            | Expr::LongestChoice(_)
                            | Expr::UniqueLongestChoice(_)
                            | Expr::PredictiveChoice { .. }
                    )
                {
                    self.collect_native_choice(&mut fragment);
                }
                fragment
            })
        };
        if result.is_none() {
            // A failed consuming Java leaf calls consume(0), which resets the matched cursor.
            // Java Lexing.LiteralParser (JavaLiteral / JavaEmptyLiteral) never does.
            let leaf_reset = self.token_mode.is_some_and(|mode| mode.kind.is_consumed())
                && matches!(
                    expression,
                    Expr::Literal(_)
                        | Expr::JavaEmptyWord
                        | Expr::CaseInsensitive(_)
                        | Expr::Replay(_)
                        | Expr::Any
                        | Expr::CharRange(_, _)
                        | Expr::Except(_)
                        | Expr::Character { .. }
                        | Expr::Grapheme
                );
            let transparent = self.token_mode.is_some()
                && matches!(expression, Expr::StopConsume(_) | Expr::StopInvert(_));
            let failed_matched = self.matched_position;
            let failed_reset = self.match_cursor_policy.reset;
            self.restore(checkpoint);
            if self.resource_failure.is_none() {
                // Java startParse precedes begin's matched reset (#793, #838).
                // CatchLabels has a transaction but no startParse/endParse notification.
                // Reuse the restored entry cursors only on failure; Classic records its
                // failed frames below and deferred diagnostics need no bookkeeping.
                if self.options.diagnostics == Diagnostics::Detailed
                    && ((java_transaction && !matches!(expression, Expr::CatchLabels { .. }))
                        || matches!(expression, Expr::Sequence(_) | Expr::Repeat { .. }))
                {
                    self.fail_parser_frame();
                }
                if leaf_reset {
                    self.matched_position = self.position;
                } else if transparent {
                    self.matched_position = failed_matched;
                }
                // Java Chain sets this on its owner before beginning the local
                // transaction, so syntax failure retains it until an enclosing
                // transaction rolls back. Resource failures keep full rollback.
                if java_chain_disables_owner_reset(expression) {
                    self.match_cursor_policy.reset = false;
                } else if matches!(expression, Expr::Rule(_))
                    || java_owner_transparent_child(expression).is_some()
                {
                    // Rule references and projection/policy wrappers retain the child's
                    // owner reset in normal and Classic modes (#809 / #814 / #820).
                    self.match_cursor_policy.reset = failed_reset;
                }
                if self.token_mode.is_some()
                    && (classic_collector_label(expression).is_some()
                        || matches!(
                            expression,
                            Expr::CaptureBoundary(_, _)
                                | Expr::InputCaptureBoundary(_, _)
                                | Expr::OwnedCapture(_, _)
                                | Expr::CaptureScope(_)
                                | Expr::Rule(_)
                                | Expr::MatchOnly(_)
                                | Expr::InvertMatch(_)
                                | Expr::JavaLookahead { .. }
                                | Expr::JavaUntil(_)
                                | Expr::JavaEmpty
                                | Expr::Eof
                                | Expr::Lookahead { .. }
                                | Expr::JavaNot(_)
                        ))
                {
                    self.fail_at(
                        self.position.max(self.matched_position),
                        classic_collector_label(expression).unwrap_or("parser"),
                    );
                }
            }
        } else {
            // Java records successful frames even without a preceding lookahead (#872, #876).
            // Reuse the Detailed transaction gate and cold recorder; requiring an existing
            // watermark would drop both plain success and UNTIL's rejected probes.
            // Native PEG expression entries and lexing are excluded inside the recorder.
            if java_transaction
                && self.options.diagnostics == Diagnostics::Detailed
                && (matches!(expression, Expr::JavaLookahead { .. }) || self.token_mode.is_none())
            {
                self.note_success_frame_start(expression, &checkpoint);
            }
            if self.token_mode.is_some()
                && (classic_collector_label(expression).is_some()
                    || matches!(
                        expression,
                        Expr::CaptureBoundary(_, _)
                            | Expr::InputCaptureBoundary(_, _)
                            | Expr::MatchOnly(_)
                            | Expr::InvertMatch(_)
                            | Expr::Rule(_)
                            | Expr::JavaUntil(_)
                            | Expr::Capture(_, _)
                            | Expr::TextValue(_)
                            | Expr::ValueBoundary(_)
                    ))
            {
                if let Some(fragment) = &result {
                    self.collect_classic_trace(&checkpoint.token_trace, &fragment.nodes);
                }
            }
            if self.token_mode.is_none() && self.token_trace.is_some() {
                self.trace_expression(expression, checkpoint.position);
                // A native callback's terminals it does not return leave the trace, and its
                // scope ends, as the Java collector of its caller does (#1076).
                if let (Expr::Custom(_) | Expr::CustomWith { .. }, Some(fragment)) =
                    (expression, &result)
                {
                    self.collect_classic_trace(&checkpoint.token_trace, &fragment.nodes);
                }
                if let Some(fragment) = &result {
                    self.trace_empty_collector(
                        expression,
                        fragment,
                        checkpoint.position,
                        &checkpoint.token_trace,
                    );
                }
            }
            self.commit_checkpoint(checkpoint);
        }
        // A Java transaction discards its local cursor policy on both outcomes.
        if java_transaction {
            self.match_cursor_policy = parent_policy;
        }
        self.expression_depth -= 1;
        result
    }

    #[inline(never)]
    fn expression_with_indentation_scope(
        &mut self,
        child: &Expr,
        depth: usize,
    ) -> Option<Fragment> {
        let previous = self.indentation.clone();
        let result = self.expression(child, depth);
        self.indentation = previous;
        result
    }

    #[inline(never)]
    fn expression_with_lexical_context(
        &mut self,
        child: &Expr,
        terminals: &Arc<[lexing::Terminal]>,
        depth: usize,
    ) -> Option<Fragment> {
        let previous = self.lexical_context.replace(Arc::clone(terminals));
        let result = self.expression(child, depth);
        self.lexical_context = previous;
        result
    }

    // Keep the saved lexical expression out of the recursive dispatch frame.
    // Otherwise its stack storage is reserved even for plain Rule references,
    // which can exhaust a test thread's stack before the depth-256 diagnostic.
    #[inline(never)]
    fn expression_with_lexical_trivia(
        &mut self,
        child: &Expr,
        definition: &lexical::LexicalExpression,
        depth: usize,
    ) -> Option<Fragment> {
        let named = self.name_trivia(definition);
        let previous = self.lexical_trivia.replace(named);
        let previous_whitespace = std::mem::replace(&mut self.whitespace, false);
        let previous_line_comments = std::mem::take(&mut self.line_comments);
        let result = self.expression(child, depth);
        self.whitespace = previous_whitespace;
        self.line_comments = previous_line_comments;
        self.lexical_trivia = previous;
        result
    }

    fn name_trivia(&mut self, definition: &lexical::LexicalExpression) -> Rc<NamedTrivia> {
        // A generated rule body is the scope itself, so its definition lies inside the rule.
        // Comparing definitions at every rule entry cost a fifth of a parse (#262).
        let offset = std::ptr::from_ref(definition) as usize;
        let id = offset.wrapping_sub(self.rules.as_ptr() as usize) / std::mem::size_of::<Rule>();
        if id >= self.rules.len() {
            return self.number_trivia(definition);
        }
        if let Some(known) = &self.rule_trivia {
            if Arc::ptr_eq(&known.grammar, &self.rules) {
                if let Some(named) = &known.by_rule[id] {
                    return Rc::clone(named);
                }
            } else {
                self.rule_trivia = None;
            }
        }
        let named = self.number_trivia(definition);
        let rules = &self.rules;
        self.rule_trivia
            .get_or_insert_with(|| RuleTrivia {
                grammar: Arc::clone(rules),
                by_rule: vec![None; rules.len()],
            })
            .by_rule[id] = Some(Rc::clone(&named));
        named
    }

    fn number_trivia(&mut self, definition: &lexical::LexicalExpression) -> Rc<NamedTrivia> {
        // Nearly every rule of a grammar repeats the definition of its caller.
        if let Some(named) = self
            .lexical_trivia
            .iter()
            .chain(&self.named_trivia)
            .find(|named| named.definition == *definition)
        {
            return Rc::clone(named);
        }
        let numbered = self.named_trivia.len() < MAX_NAMED_TRIVIA;
        let named = Rc::new(NamedTrivia {
            number: if numbered {
                self.named_trivia.len() + 1
            } else {
                0
            },
            definition: definition.clone(),
            first: first::of_lexical(definition, self.first_budget()).starts(),
        });
        if numbered {
            self.named_trivia.push(Rc::clone(&named));
        }
        named
    }

    #[inline(never)]
    fn sequence(&mut self, elements: &[Expr], depth: usize) -> Option<Fragment> {
        let mut result = Fragment::default();
        let mut collection = None;
        let owner_start = self.position;
        self.sequence_trivia(&mut result, owner_start, depth)?;
        for element in elements {
            if self.excludes(element, depth) {
                return None;
            }
            let child_start = self.position;
            let fragment = self.expression(element, depth)?;
            if self.append_fragment(
                &mut result,
                fragment,
                self.span(child_start),
                self.code_point(owner_start),
                &mut collection,
            ) {
                Self::anchor_sequence(&mut collection, elements, element);
            }
            self.sequence_trivia(&mut result, owner_start, depth)?;
        }
        self.finish_native_collection(&mut result, collection, |context| {
            context.code_point(owner_start)
        });
        Some(result)
    }

    #[inline(never)]
    fn non_ordered(&mut self, children: &[Expr], depth: usize) -> Option<Fragment> {
        let mut state = NonOrdered {
            selected: vec![false; children.len()],
            result: Fragment::default(),
            collection: None,
            owner_start: self.position(),
        };
        for _ in 0..children.len() {
            let mut found = false;
            for (index, child) in children.iter().enumerate() {
                if state.selected[index] {
                    continue;
                }
                let child_start = self.position;
                let candidate_reset = self.match_cursor_policy.reset;
                let checkpoint = self
                    .token_mode
                    .is_some()
                    .then(|| Box::new(self.checkpoint()));
                let mut fragment = self.expression(child, depth);
                if fragment.is_some() {
                    self.finish_classic_candidate(checkpoint, true);
                    self.append_non_ordered(
                        &mut state,
                        children,
                        index,
                        child_start,
                        &mut fragment,
                    );
                    found = true;
                    break;
                }
                self.finish_classic_candidate(checkpoint, false);
                // Java rolls back the candidate owner, including a failed Chain's flag.
                self.match_cursor_policy.reset = candidate_reset;
                if self.resource_failure.is_some() || self.raised.is_some() {
                    return None;
                }
            }
            if !found {
                return None;
            }
        }
        self.finish_non_ordered(&mut state)
    }

    // Keep collection moves outside the recursive frame, as for repetition.
    #[inline(never)]
    fn append_non_ordered(
        &mut self,
        state: &mut NonOrdered,
        children: &[Expr],
        index: usize,
        child_start: usize,
        fragment: &mut Option<Fragment>,
    ) {
        state.selected[index] = true;
        if self.append_fragment(
            &mut state.result,
            fragment.take().expect("successful non-ordered candidate"),
            self.span(child_start),
            state.owner_start,
            &mut state.collection,
        ) {
            Self::anchor_non_ordered(
                &mut state.collection,
                children,
                &state.selected,
                &children[index],
            );
        }
    }

    #[inline(never)]
    fn finish_non_ordered(&mut self, state: &mut NonOrdered) -> Option<Fragment> {
        let owner_start = state.owner_start;
        self.finish_native_collection(&mut state.result, state.collection.take(), move |_| {
            owner_start
        });
        Some(std::mem::take(&mut state.result))
    }

    fn expression_inner(&mut self, expression: &Expr, _depth: usize) -> Option<Fragment> {
        match expression {
            Expr::MatchOnly(_)
            | Expr::InvertMatch(_)
            | Expr::StopInvert(_)
            | Expr::StopConsume(_)
            | Expr::Character { .. } => unreachable!("Classic expression dispatched by expression"),
            Expr::Custom(_) | Expr::CustomWith { .. } => {
                unreachable!("recursive expression dispatched by expression")
            }
            Expr::Commit { .. } | Expr::Label { .. } | Expr::CatchLabels { .. } => {
                unreachable!("raising expression dispatched by expression")
            }
            Expr::Indentation(marker) => {
                let marker = *marker;
                let end = match marker {
                    Indentation::Indent => {
                        layout::indent(&self.indentation, self.input, self.position).map(
                            |(end, level)| {
                                self.indentation.push(level.into());
                                end
                            },
                        )
                    }
                    Indentation::Dedent => {
                        layout::dedent(&self.indentation, self.input, self.position).inspect(|_| {
                            self.indentation.pop();
                        })
                    }
                    Indentation::Newline => {
                        layout::newline(&self.indentation, self.input, self.position)
                    }
                    Indentation::AutomaticSemicolon => {
                        layout::automatic_semicolon(self.input, self.position)
                    }
                };
                if let Some(end) = end {
                    if end != self.position {
                        self.matched_position = end;
                    }
                    self.position = end;
                    Some(Fragment::default())
                } else {
                    self.fail(marker.label());
                    None
                }
            }
            Expr::Lexical(label, expression) => {
                let end = match &mut self.lexing {
                    Some(session) => session.match_at(
                        label,
                        false,
                        Some(expression),
                        self.position,
                        self.lexical_context.as_ref(),
                    ),
                    None => match &self.lexical_context {
                        Some(goal) => {
                            lexing::match_goal(self.input, self.position, label, false, goal)
                        }
                        None => expression.match_at(self.input, self.position),
                    },
                };
                if let Some(end) = end {
                    if end != self.position {
                        self.matched_position = end;
                    }
                    self.position = end;
                    Some(Fragment::default())
                } else {
                    self.fail(label);
                    None
                }
            }
            Expr::Backreference(name) | Expr::Replay(name) => {
                let text = if matches!(expression, Expr::Replay(_)) {
                    self.captured_text(name)
                } else {
                    self.captured(name)
                };
                if let Some(text) = text.filter(|text| self.remaining().starts_with(text)) {
                    self.position += text.len();
                    self.matched_position = self.position;
                    Some(Fragment::default())
                } else {
                    if matches!(expression, Expr::Replay(_)) {
                        let expected = self.replay_expected(name);
                        self.fail(&expected);
                    } else {
                        self.fail(name);
                    }
                    None
                }
            }
            Expr::Empty => Some(Fragment::default()),
            Expr::JavaEmptyWord => {
                self.fail("");
                None
            }
            Expr::JavaEmptyLiteral => Some(Fragment::default()),
            Expr::JavaEmpty => {
                if let Some(next) = self.input[self.matched_position..].chars().next() {
                    self.matched_position += next.len_utf8();
                }
                Some(Fragment::default())
            }
            Expr::JavaLookahead { pattern, positive } => {
                // Java WordParser rejects a zero-length word; this differs from Literal("").
                let matched =
                    !pattern.is_empty() && self.input[self.matched_position..].starts_with(pattern);
                if matched == *positive {
                    let start = self.matched_position;
                    if *positive {
                        self.matched_position += pattern.len();
                    }
                    // 正の先読みだけが match-only の root token を返す。
                    // EMPTY / UNTIL と消費側 collector の原文には含めない。
                    Some(Fragment {
                        source: (*positive && self.track_owned_source).then(|| {
                            Box::new(FragmentSource {
                                parsed_source: None,
                                span: Span {
                                    start: self.code_point(start),
                                    end: self.code_point(self.matched_position),
                                },
                                kind: token::TokenKind::MatchOnly,
                                classic: false,
                                generated: false,
                                text: None,
                            })
                        }),
                        ..Fragment::default()
                    })
                } else {
                    self.fail_at(
                        self.matched_position,
                        if *positive {
                            pattern
                        } else {
                            "negative lookahead"
                        },
                    );
                    None
                }
            }
            Expr::JavaUntil(terminator) => {
                loop {
                    if !terminator.is_empty()
                        && self.input[self.matched_position..].starts_with(terminator)
                    {
                        self.matched_position += terminator.len();
                        break;
                    }
                    let Some(next) = self.input[self.position..].chars().next() else {
                        break;
                    };
                    self.position += next.len_utf8();
                    self.matched_position = self.position;
                }
                Some(Fragment::default())
            }
            Expr::Eof => {
                if self.position == self.input.len() {
                    Some(Fragment::default())
                } else {
                    self.fail("end of input");
                    None
                }
            }
            Expr::Error(message) => {
                if strip_capture(message).is_empty() {
                    self.fail_without_expected();
                } else {
                    self.fail(message);
                }
                None
            }
            Expr::Recovery { .. } => unreachable!("recursive expression dispatched by expression"),
            Expr::Grapheme => {
                let boundaries = self
                    .grapheme_boundaries
                    .get_or_insert_with(|| grapheme::Boundaries::new(self.input));
                if let Some(end) = boundaries.next_utf8(self.position) {
                    self.position = end;
                    self.matched_position = end;
                    Some(Fragment::default())
                } else {
                    self.fail("grapheme cluster");
                    None
                }
            }

            Expr::Any | Expr::CharRange(_, _) | Expr::Except(_) => {
                let next = self.input[self.position..].chars().next();
                let accepted = next.is_some_and(|c| match expression {
                    Expr::CharRange(min, max) => *min <= c && c <= *max,
                    Expr::Except(excluded) => !excluded.contains(c),
                    _ => true,
                });
                if accepted {
                    self.position += next.expect("accepted character").len_utf8();
                    self.matched_position = self.position;
                    Some(Fragment::default())
                } else {
                    self.fail("character");
                    None
                }
            }
            Expr::Until(terminator) => {
                if let Some(length) = self.input[self.position..].find(terminator) {
                    self.position += length;
                    self.matched_position = self.position;
                    Some(Fragment::default())
                } else {
                    self.fail(terminator);
                    None
                }
            }
            Expr::Optional(_) | Expr::JavaOptional(_) => {
                unreachable!("recursive expression dispatched by expression")
            }
            Expr::Repeat { .. }
            | Expr::JavaRepeat { .. }
            | Expr::JavaTerminatedRepeat { .. }
            | Expr::ZeroMatch(_) => {
                unreachable!("recursive expression dispatched by expression")
            }
            Expr::Lookahead { .. } | Expr::JavaNot(_) => {
                unreachable!("recursive expression dispatched by expression")
            }
            Expr::CaseInsensitive(word) => {
                let mut input = self.input[self.position..].chars();
                let mut bytes = 0;
                let matched = !word.is_empty()
                    && word.chars().all(|expected| {
                        input.next().is_some_and(|actual| {
                            bytes += actual.len_utf8();
                            unicode_case_data::key(expected) == unicode_case_data::key(actual)
                        })
                    });
                if matched {
                    self.position += bytes;
                    self.matched_position = self.position;
                    Some(Fragment::default())
                } else {
                    self.fail(word);
                    None
                }
            }
            Expr::Literal(literal) | Expr::JavaLiteral(literal) => {
                let end = match &mut self.lexing {
                    Some(session) => session.match_at(
                        literal,
                        true,
                        None,
                        self.position,
                        self.lexical_context.as_ref(),
                    ),
                    None => match &self.lexical_context {
                        Some(goal) => {
                            lexing::match_goal(self.input, self.position, literal, true, goal)
                        }
                        None => self.input[self.position..]
                            .starts_with(literal)
                            .then_some(self.position + literal.len()),
                    },
                };
                if let Some(end) = end {
                    self.position = end;
                    self.matched_position = self.position;
                    Some(Fragment::default())
                } else {
                    self.fail(literal);
                    None
                }
            }
            Expr::Number => {
                let accepted = self.number();
                if accepted {
                    self.matched_position = self.position;
                }
                accepted.then(Fragment::default)
            }
            Expr::Identifier => {
                let bytes = self.input.as_bytes();
                if !bytes
                    .get(self.position)
                    .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
                {
                    self.fail("identifier");
                    return None;
                }
                let first = self.position;
                self.position += 1;
                self.trace_atom("AlphabetUnderScoreParser", first);
                let rest = self.position;
                while bytes
                    .get(self.position)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    let start = self.position;
                    self.position += 1;
                    self.trace_atom("AlphabetNumericUnderScoreParser", start);
                }
                if rest == self.position {
                    self.trace_atom("ZeroOrMore", rest);
                }
                self.matched_position = self.position;
                Some(Fragment::default())
            }
            Expr::CodeStart => {
                if self.code_start() {
                    Some(Fragment::default())
                } else {
                    None
                }
            }
            Expr::CodeEnd => {
                if self.code_end() {
                    Some(Fragment::default())
                } else {
                    None
                }
            }
            Expr::LongCodeBlock => {
                if let Some(end) = long_code_fence::end(self.input, self.position) {
                    self.position = end;
                    self.matched_position = end;
                    Some(Fragment::default())
                } else {
                    self.fail("long code block");
                    None
                }
            }
            Expr::Quoted(quote) => {
                if !matches!(quote, '\'' | '"') {
                    self.fail("single or double quote delimiter");
                    return None;
                }
                if !self.remaining().starts_with(*quote) {
                    self.fail("opening quote");
                    return None;
                }
                let label = if *quote == '\'' {
                    "SingleQuoteParser"
                } else {
                    "DoubleQuoteParser"
                };
                let start = self.position;
                self.position += quote.len_utf8();
                self.trace_atom(label, start);
                let body = self.position;
                loop {
                    let Some(next) = self.remaining().chars().next() else {
                        self.fail("closing quote");
                        return None;
                    };
                    let start = self.position;
                    if next == *quote && start == body {
                        self.trace_atom("ZeroOrMore", body);
                    }
                    self.position += next.len_utf8();
                    self.trace_atom(
                        if next == '\\' {
                            "BackSlashParser"
                        } else {
                            label
                        },
                        start,
                    );
                    if next == *quote {
                        self.matched_position = self.position;
                        return Some(Fragment::default());
                    }
                    if next == '\\' {
                        let Some(escaped) = self.remaining().chars().next() else {
                            self.fail("closing quote");
                            return None;
                        };
                        let start = self.position;
                        self.position += escaped.len_utf8();
                        self.trace_atom("WildCardStringParser", start);
                    }
                }
            }
            Expr::Rule(_) => unreachable!("rule references are dispatched by expression"),
            Expr::Sequence(_)
            | Expr::NonOrdered(_)
            | Expr::Choice(_)
            | Expr::LongestChoice(_)
            | Expr::UniqueLongestChoice(_)
            | Expr::NameResolutionScope { .. }
            | Expr::SemanticPredicateScope { .. }
            | Expr::NamePredicate { .. }
            | Expr::SemanticPredicate { .. }
            | Expr::PredictiveChoice { .. } => {
                unreachable!("combinators are dispatched by expression")
            }

            Expr::Capture(_, _)
            | Expr::MetadataCapture(_, _)
            | Expr::OwnedCapture(_, _)
            | Expr::CaptureScope(_) => {
                unreachable!("recursive expression dispatched by expression")
            }
            Expr::RuleEffects { .. } => {
                unreachable!("recursive expression dispatched by expression")
            }
            Expr::CaptureEquality { .. } => {
                unreachable!("recursive expression dispatched by expression")
            }
            Expr::LexicalContextScope { .. }
            | Expr::LexicalTriviaScope { .. }
            | Expr::IndentationScope(_)
            | Expr::TriviaScope { .. } => {
                unreachable!("trivia scopes are dispatched by expression")
            }
            Expr::TextValue(_)
            | Expr::ValueBoundary(_)
            | Expr::CaptureBoundary(_, _)
            | Expr::InputCaptureBoundary(_, _) => {
                unreachable!("recursive expression dispatched by expression")
            }
        }
    }

    #[inline(never)]
    fn expression_custom(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::Custom(parser) | Expr::CustomWith { parser, .. } => {
                if self.call_depth.max(depth) >= 256 {
                    self.resource_error("parser calls below 256");
                    return None;
                }
                let tracing = self.token_trace.is_some();
                if tracing {
                    self.trace_custom_contracts.push(false);
                }
                // Built-in parsers may run one inside a memoized rule.
                self.deepest.0 = self.deepest.0.max(depth);
                // A callback can re-enter a grammar through any public parser entry.
                // Carry the active rule depth across that API boundary.
                let previous_depth = self.call_depth;
                self.call_depth = self.call_depth.max(depth) + 1;
                let result = self.transaction(|context| parser(context));
                self.call_depth = previous_depth;
                if result.is_ok() {
                    // The callback succeeded, so it caught any raised failure it observed.
                    self.raised = None;
                }
                if tracing && !self.trace_custom_contracts.pop().unwrap() && result.is_ok() {
                    self.unsupported_trace(
                        "custom parser without explicit terminal trace contract",
                    );
                }
                result.ok().map(|matched| {
                    let info = matched
                        .nodes
                        .first()
                        .and_then(|index| self.tokens.values.get(index));
                    // An input-backed token of another kind (a host's virtual or match-only token)
                    // is what a Classic child of that kind returns: the virtual kind is independent
                    // of its source, so a native collector excludes it by kind as it does `vc`.
                    let other_kind_input = info.is_some_and(|info| {
                        info.kind != token::TokenKind::Consumed
                            && matches!(info.source, token::TokenSource::Input(_))
                    });
                    // A host's one root token of the consumed kind over other input than it consumed
                    // (Java's `Token(consumed, peek(at, n))` away from the cursor or past what it
                    // consumed) is what it returned, as a Classic child returns its collection.
                    let returned = match (&matched.nodes[..], info) {
                        (
                            [_],
                            Some(token::TokenInfo {
                                source: token::TokenSource::Input(span),
                                ..
                            }),
                        ) if *span != matched.span => Some(*span),
                        _ => None,
                    };
                    let classic = self.token_mode.is_some()
                        || other_kind_input
                        || returned.is_some()
                        || matched.nodes.iter().any(|index| {
                            self.tokens
                                .values
                                .get(index)
                                .is_some_and(|info| info.classic)
                        });
                    // 原文の由来は Classic の収集モードとは独立して保持する。
                    let non_input = info
                        .is_some_and(|info| !matches!(info.source, token::TokenSource::Input(_)));
                    let source = (classic || non_input).then(|| {
                        Box::new(FragmentSource {
                            parsed_source: None,
                            span: returned.unwrap_or(matched.span),
                            kind: info.map_or(self.token_mode().kind, |info| info.kind),
                            classic,
                            generated: info.is_some_and(|info| {
                                matches!(info.source, token::TokenSource::Generated { .. })
                            }),
                            text: info
                                .and_then(|info| info.source.owned_shared())
                                .map(Box::new),
                        })
                    });
                    Fragment {
                        nodes: matched.nodes,
                        captures: matched.captures,
                        source,
                    }
                })
            }
            _ => unreachable!("recursive expression dispatched by variant"),
        }
    }

    #[inline(never)]
    fn expression_recovery(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::Recovery {
                child,
                mode,
                tokens,
                message,
            } => {
                if tokens.iter().any(|token| token.is_empty()) {
                    self.fail("nonempty recovery token");
                    return None;
                }
                if tokens
                    .iter()
                    .enumerate()
                    .any(|(index, token)| tokens[..index].contains(token))
                {
                    self.fail("unique recovery token");
                    return None;
                }
                let start = self.position;
                let checkpoint = self
                    .token_mode
                    .is_some()
                    .then(|| Box::new(self.checkpoint()));
                if let Some(fragment) = self.expression(child, depth) {
                    self.finish_classic_candidate(checkpoint, true);
                    return Some(fragment);
                }
                self.finish_classic_candidate(checkpoint, false);
                // A recovery boundary catches ordinary failures and committed errors (#700).
                // A labeled failure is caught only by CatchLabels naming it.
                let raised = self.raised.take();
                if raised.is_some_and(|raised| raised.kind == RaisedKind::Label) {
                    self.raised = raised;
                    return None;
                }
                let recovered = self.recover_after_failure(start, *mode, tokens, message);
                if recovered.is_none() && self.resource_failure.is_none() {
                    self.raised = raised;
                }
                recovered
            }
            _ => unreachable!("recursive expression dispatched by variant"),
        }
    }

    #[inline(never)]
    fn recover_after_failure(
        &mut self,
        start: usize,
        mode: RecoveryMode,
        tokens: &[&'static str],
        message: &'static str,
    ) -> Option<Fragment> {
        if self.token_mode.is_some() {
            let token_kind = self.token_mode().kind;
            let active = self.mode_cursor();
            self.position = active;
            let end = self.recovery_end(mode, tokens);
            self.position = start;
            let end = end?;
            if token_kind.is_match_only() {
                self.matched_position = end;
                return Some(Fragment::default());
            }
            let span = Span {
                start: self.code_point(active),
                end: self.code_point(end),
            };
            let target = self.position() + span.end - span.start;
            self.position = *self.byte_offsets.get(target)?;
            self.matched_position = self.position;
            let id = self.add_token_node(
                RECOVERY_ERROR_RULE,
                token_kind,
                token::TokenSource::Input(span),
            )?;
            self.recoveries.push(RecoveryDiagnostic {
                span,
                message,
                node: id.index(),
            });
            self.mark_classic_node(
                id.index(),
                &FragmentSource {
                    parsed_source: None,
                    span,
                    kind: token_kind,
                    classic: true,
                    generated: false,
                    text: None,
                },
            );
            self.unsupported_trace("recovery");
            return Some(Fragment {
                nodes: vec![id.index()],
                captures: Vec::new(),

                source: Some(Box::new(FragmentSource {
                    parsed_source: None,
                    span,
                    kind: token_kind,
                    classic: true,
                    generated: false,
                    text: None,
                })),
            });
        }
        let end = self.recovery_end(mode, tokens)?;
        self.position = end;
        self.matched_position = end;
        let span = Span {
            start: self.code_point(start),
            end: self.code_point(end),
        };
        let node = self.nodes.len();
        self.nodes.push(Node {
            rule: RECOVERY_ERROR_RULE,
            span,
            children: Vec::new(),
            captures: Vec::new(),
        });
        self.recoveries.push(RecoveryDiagnostic {
            span,
            message,
            node,
        });
        Some(Fragment {
            nodes: vec![node],
            captures: Vec::new(),
            source: None,
        })
    }

    #[inline(never)]
    fn expression_raising(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::Commit {
                child,
                message: text,
            } => {
                let offset = self.raising_offset();
                let result = self.expression(child, depth);
                self.raise_if_ordinary(&result, RaisedKind::Commit, None, text, offset);
                result
            }
            Expr::Label { child, label } => {
                let offset = self.raising_offset();
                let result = self.expression(child, depth);
                self.raise_if_ordinary(&result, RaisedKind::Label, Some(label), label, offset);
                result
            }
            Expr::CatchLabels {
                child,
                alternative,
                labels,
            } => {
                let start = self.position;
                let count = self.nodes.len();
                let candidate_reset = self.match_cursor_policy.reset;
                let checkpoint = self
                    .token_mode
                    .is_some()
                    .then(|| Box::new(self.checkpoint()));
                if let Some(fragment) = self.expression(child, depth) {
                    self.finish_classic_candidate(checkpoint, true);
                    return Some(fragment);
                }
                self.finish_classic_candidate(checkpoint, false);
                self.match_cursor_policy.reset = candidate_reset;
                self.position = start;
                self.nodes.truncate(count);
                let caught = self.raised.is_some_and(|raised| {
                    raised.kind == RaisedKind::Label
                        && raised.label.is_some_and(|label| labels.contains(&label))
                });
                if !caught {
                    return None;
                }
                self.raised = None;
                if self.token_mode.is_some() && self.match_cursor_policy.reset {
                    self.matched_position = self.position;
                }
                self.expression(alternative, depth)
            }
            _ => unreachable!("raising expression dispatched by variant"),
        }
    }

    fn raising_offset(&self) -> usize {
        self.code_point(if self.token_mode.is_some() {
            self.mode_cursor()
        } else {
            self.position
        })
    }

    fn raise_if_ordinary(
        &mut self,
        result: &Option<Fragment>,
        kind: RaisedKind,
        label: Option<&'static str>,
        message: &'static str,
        offset: usize,
    ) {
        if result.is_none() && self.raised.is_none() && self.resource_failure.is_none() {
            // A new raise: the rules it leaves are recorded from here on (#703).
            self.rule_stacks.raised.clear();
            self.raised = Some(RaisedFailure {
                kind,
                label,
                message,
                offset,
            });
        }
    }

    #[inline(never)]
    fn expression_optional(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::Optional(child) | Expr::JavaOptional(child) => {
                let start = self.position;
                let count = self.nodes.len();
                let attempt = if self.excludes(child, depth) {
                    None
                } else {
                    self.expression(child, depth)
                };
                match attempt {
                    Some(fragment) => Some(fragment),
                    // A committed or labeled failure is not an absent optional (#700).
                    None if self.raised.is_some() => None,
                    None => {
                        self.position = start;
                        self.nodes.truncate(count);
                        if matches!(expression, Expr::JavaOptional(_)) {
                            self.java_failed_atom(child);
                            if self.token_mode.is_some() {
                                return Some(Fragment::default());
                            }
                            self.trace_empty("Optional");
                        }
                        Some(Fragment::default())
                    }
                }
            }
            _ => unreachable!("recursive expression dispatched by variant"),
        }
    }

    #[inline(never)]
    fn expression_repeat(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        // The recursive frame keeps one inline state; the bookkeeping around each body
        // attempt runs in frames of its own, so nesting does not carry it per level (#1028).
        let mut state = Repetition::default();
        let child = self.begin_repetition(expression, &mut state)?;
        while self.next_repetition_attempt(&mut state) {
            // A skipped body takes the failure branch, including Java's
            // failed-atom cursor reset, exactly as an evaluated failure would.
            let mut attempt = if self.excludes(child, depth) {
                None
            } else {
                self.expression(child, depth)
            };
            if !self.finish_repetition_attempt(&mut state, child, &mut attempt)? {
                break;
            }
        }
        self.finish_repetition(&mut state)
    }

    #[inline(never)]
    fn begin_repetition<'e>(
        &mut self,
        expression: &'e Expr,
        state: &mut Repetition,
    ) -> Option<&'e Expr> {
        let (child, min, max, java, probe) = match expression {
            Expr::Repeat { child, min, max } | Expr::JavaRepeat { child, min, max } => (
                child.as_ref(),
                *min,
                *max,
                matches!(expression, Expr::JavaRepeat { .. }),
                false,
            ),
            Expr::ZeroMatch(child) => (child.as_ref(), 0, Some(0), true, true),
            _ => unreachable!("repetition dispatched by variant"),
        };
        if max.is_some_and(|max| max < min) {
            self.fail_at(
                self.position.max(self.matched_position),
                "valid repetition bounds",
            );
            return None;
        }
        state.min = min;
        state.max = max;
        state.java = java;
        state.probe = probe;
        state.owner_start = self.position();
        Some(child)
    }

    /// Whether the body is attempted again; records where that attempt starts.
    #[inline(never)]
    fn next_repetition_attempt(&mut self, state: &mut Repetition) -> bool {
        if !((state.probe && state.iterations == 0)
            || state.max.is_none_or(|max| state.iterations < max))
        {
            return false;
        }
        state.start = self.position;
        state.progress_start = if self.token_mode.is_some() {
            self.mode_cursor()
        } else {
            state.start
        };
        state.count = self.nodes.len();
        true
    }

    /// `None` fails the repetition, `Some(false)` ends it and `Some(true)` continues.
    #[inline(never)]
    fn finish_repetition_attempt(
        &mut self,
        state: &mut Repetition,
        child: &Expr,
        attempt: &mut Option<Fragment>,
    ) -> Option<bool> {
        match attempt.take() {
            Some(fragment) => {
                let progress_end = if self.token_mode.is_some() {
                    self.mode_cursor()
                } else {
                    self.position
                };
                if progress_end == state.progress_start && state.max.is_none() && !state.java {
                    self.nodes.truncate(state.count);
                    self.fail("progress in unbounded repetition");
                    return None;
                }
                state.iterations += 1;
                self.append_fragment(
                    &mut state.result,
                    fragment,
                    self.span(state.start),
                    state.owner_start,
                    &mut state.collection,
                );
                Some(
                    !(state.java
                        && (if self.token_mode.is_some() {
                            self.mode_cursor()
                        } else {
                            self.position
                        }) == state.progress_start),
                )
            }
            // A committed or labeled failure is not the end of a repetition (#700).
            None if self.raised.is_some() => None,
            None => {
                self.position = state.start;
                self.nodes.truncate(state.count);
                if state.java {
                    self.java_failed_atom(child);
                }
                Some(false)
            }
        }
    }

    #[inline(never)]
    fn finish_repetition(&mut self, state: &mut Repetition) -> Option<Fragment> {
        let (iterations, min, max) = (state.iterations, state.min, state.max);
        if state.java && iterations == 0 && min == 0 {
            if self.token_mode.is_some() {
                return Some(Fragment::default());
            }
            // Java has a Repeat for a bounded repetition.
            self.trace_empty(match max {
                Some(max) if max > 0 => "Repeat",
                _ => "ZeroOrMore",
            });
        }
        let accepted = iterations >= min && max.is_none_or(|max| iterations <= max);
        if !accepted && self.token_mode.is_some() {
            self.fail_at(self.byte_offsets[state.owner_start], "repetition bounds");
        }
        if accepted {
            let owner_start = state.owner_start;
            let collection = state.collection.take();
            self.finish_native_collection(&mut state.result, collection, move |_| owner_start);
        }
        accepted.then(|| std::mem::take(&mut state.result))
    }

    /// Java Occurs with a terminator: the JavaRepeat loop, consulting the terminator
    /// before every body attempt. The recursive frame keeps only the two child results;
    /// everything else lives in boxed state, so nesting through the body or the
    /// terminator fails safely on a standard stack like ordinary repetition.
    #[inline(never)]
    fn expression_terminated_repeat(
        &mut self,
        expression: &Expr,
        depth: usize,
    ) -> Option<Fragment> {
        let Expr::JavaTerminatedRepeat {
            child,
            terminator,
            min,
            max,
        } = expression
        else {
            unreachable!("terminated repetition dispatched by variant")
        };
        let mut state = self.begin_terminated_repeat(*min, *max)?;
        while max.is_none_or(|max| state.iterations < max) {
            let frame = self.begin_java_terminator(&mut state);
            let parsed = self.expression(terminator, depth);
            // A committed or labeled terminator failure fails the repetition (#700).
            if !self.finish_java_terminator(frame, terminator, parsed, &mut state)? {
                break;
            }
            // Java consults the terminator before the body, so it never skips the body.
            let attempt = self.expression(child, depth);
            if !self.finish_terminated_body(child, attempt, &mut state)? {
                break;
            }
        }
        self.finish_terminated_repeat(state, *min, *max)
    }

    #[inline(never)]
    fn begin_terminated_repeat(
        &mut self,
        min: usize,
        max: Option<usize>,
    ) -> Option<Box<TerminatedRepeat>> {
        if max.is_some_and(|max| max < min) {
            self.fail_at(
                self.position.max(self.matched_position),
                "valid repetition bounds",
            );
            return None;
        }
        Some(Box::new(TerminatedRepeat {
            result: Fragment::default(),
            collection: None,
            owner_start: self.position(),
            iterations: 0,
            terminated: Terminator::Absent,
            progress_start: 0,
            start: 0,
            count: 0,
        }))
    }

    /// Java Occurs begins a transaction of its own for the terminator, which it parses
    /// with `parse(context)`: consumed and not inverted, whatever the caller's arguments.
    #[inline(never)]
    fn begin_java_terminator(&mut self, state: &mut TerminatedRepeat) -> Box<TerminatorFrame> {
        state.progress_start = if self.token_mode.is_some() {
            self.mode_cursor()
        } else {
            self.position
        };
        let frame = Box::new(TerminatorFrame {
            checkpoint: self.checkpoint(),
            policy: self.match_cursor_policy,
            mode: self.token_mode,
        });
        // Transaction.begin resets the matched cursor of every Java frame (#829).
        if frame.policy.reset {
            self.matched_position = self.position;
        }
        if frame.mode.is_some() {
            self.token_mode = Some(token::ParseMode::default());
        }
        frame
    }

    /// A match ends the repetition and is committed only under a consuming caller kind.
    /// `Some(true)` continues with the body; `None` reports a raised (#700) or resource
    /// failure, which fails the repetition.
    // The box keeps the checkpoint out of the recursive caller frame.
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn finish_java_terminator(
        &mut self,
        frame: Box<TerminatorFrame>,
        terminator: &Expr,
        parsed: Option<Fragment>,
        state: &mut TerminatedRepeat,
    ) -> Option<bool> {
        let TerminatorFrame {
            checkpoint,
            policy,
            mode,
        } = *frame;
        self.token_mode = mode;
        let Some(fragment) = parsed.filter(|_| self.resource_failure.is_none()) else {
            self.restore(checkpoint);
            state.start = self.position;
            state.count = self.nodes.len();
            return (self.raised.is_none() && self.resource_failure.is_none()).then_some(true);
        };
        if mode.is_some_and(|mode| !mode.kind.is_consumed()) {
            self.restore(checkpoint);
            state.terminated = Terminator::RolledBack;
            return Some(false);
        }
        self.commit_checkpoint(checkpoint);
        // The terminator's frame and its cursor policy end with the commit.
        self.match_cursor_policy = policy;
        let fragment = match java_collector_label(terminator) {
            // Transaction.commit(terminator, consumed) collects a CollectingParser once more.
            Some(label) if mode.is_some() => {
                self.classic_meta_node(fragment, token::TokenKind::Consumed, label)
            }
            _ => fragment,
        };
        // A native Occurs collects its committed terminator as a consumed collector's child.
        let fallback = if mode.is_none() {
            self.span(state.progress_start)
        } else {
            Span {
                start: self.position(),
                end: self.position(),
            }
        };
        self.append_fragment(
            &mut state.result,
            fragment,
            fallback,
            state.owner_start,
            &mut state.collection,
        );
        state.terminated = Terminator::Committed;
        Some(false)
    }

    /// The JavaRepeat body step: count a success, stop without progress or on failure.
    #[inline(never)]
    fn finish_terminated_body(
        &mut self,
        child: &Expr,
        attempt: Option<Fragment>,
        state: &mut TerminatedRepeat,
    ) -> Option<bool> {
        match attempt {
            Some(fragment) => {
                state.iterations += 1;
                self.append_fragment(
                    &mut state.result,
                    fragment,
                    self.span(state.start),
                    state.owner_start,
                    &mut state.collection,
                );
                let progress_end = if self.token_mode.is_some() {
                    self.mode_cursor()
                } else {
                    self.position
                };
                Some(progress_end != state.progress_start)
            }
            // A committed or labeled failure is not the end of a repetition (#700).
            None if self.raised.is_some() => None,
            None => {
                self.position = state.start;
                self.nodes.truncate(state.count);
                self.java_failed_atom(child);
                Some(false)
            }
        }
    }

    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn finish_terminated_repeat(
        &mut self,
        state: Box<TerminatedRepeat>,
        min: usize,
        max: Option<usize>,
    ) -> Option<Fragment> {
        let TerminatedRepeat {
            mut result,
            collection,
            owner_start,
            iterations,
            terminated,
            ..
        } = *state;
        // A committed terminator is part of this repetition's result even without a body.
        if iterations == 0 && min == 0 && terminated != Terminator::Committed {
            if self.token_mode.is_some() {
                return Some(Fragment::default());
            }
            self.trace_empty("ZeroOrMore");
        }
        let accepted = iterations >= min && max.is_none_or(|max| iterations <= max);
        if !accepted && self.token_mode.is_some() {
            self.fail_at(self.byte_offsets[owner_start], "repetition bounds");
        }
        if accepted {
            self.finish_native_collection(&mut result, collection, move |_| owner_start);
        }
        accepted.then_some(result)
    }

    #[inline(never)]
    fn expression_lookahead(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        let (child, positive, java_not) = match expression {
            Expr::Lookahead { child, positive } => (child, positive, false),
            Expr::JavaNot(child) => (child, &false, true),
            _ => unreachable!("recursive expression dispatched by variant"),
        };
        match expression {
            Expr::Lookahead { .. } | Expr::JavaNot(_) => {
                let checkpoint = self.checkpoint();
                let farthest = self.farthest;
                let rule_speculation = self.begin_rule_speculation();
                let classic_diagnostics = (self.classic_max_reached, self.classic_failure_seen);
                let expected = self.expected.clone();
                let diagnostic_frames = self.diagnostic_frames.clone();
                let previous = self.token_mode;
                if let Some(mode) = previous {
                    // Java `Not` parses its child match-only with the inherited inversion;
                    // `PegLookahead` parses it consumed and not inverted.
                    self.token_mode = Some(if java_not {
                        token::ParseMode {
                            kind: token::TokenKind::MatchOnly,
                            invert: mode.invert,
                        }
                    } else {
                        token::ParseMode::default()
                    });
                }
                let previous_hint = self.number_negative_hint;
                self.number_negative_hint |=
                    !*positive && self.options.diagnostics == Diagnostics::Detailed;
                let matched = self.expression(child, depth).is_some();
                self.number_negative_hint = previous_hint;
                self.token_mode = previous;
                self.restore(checkpoint);
                // A committed or labeled child failure fails either polarity and keeps
                // its diagnostics (#700).
                if self.raised.is_some() {
                    self.end_rule_speculation(rule_speculation, false);
                    return None;
                }
                // Successful assertions discard speculative diagnostics. A failed
                // negative assertion retains failures explored inside its matching child.
                let discard = matched == *positive;
                self.end_rule_speculation(rule_speculation, discard);
                if discard {
                    self.farthest = farthest;
                    (self.classic_max_reached, self.classic_failure_seen) = classic_diagnostics;
                    self.expected = expected;
                    self.diagnostic_frames = diagnostic_frames;
                }
                if matched == *positive {
                    Some(Fragment::default())
                } else {
                    if !*positive {
                        self.fail("negative lookahead");
                    }
                    None
                }
            }
            _ => unreachable!("recursive expression dispatched by variant"),
        }
    }

    #[inline(never)]
    fn expression_metadata_capture(
        &mut self,
        name: &'static str,
        child: &Expr,
        depth: usize,
    ) -> Option<Fragment> {
        let start = self.position;
        let result = self.expression(child, depth);
        self.expression_depth -= 1;
        let mut fragment = result?;
        let nodes = self.metadata_capture_nodes(&fragment);
        let span = self.span(start);
        append_exact(
            &mut fragment.captures,
            &mut vec![Capture { name, span, nodes }],
        );
        Some(fragment)
    }

    #[inline(never)]
    fn expression_capture(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        let (name, child, owned) = match expression {
            Expr::Capture(name, child) => (*name, child.as_ref(), false),
            Expr::OwnedCapture(name, child) => (*name, child.as_ref(), true),
            _ => unreachable!("capture dispatched by variant"),
        };
        let start = self.position;
        let anchor = self.code_point(self.mode_cursor());
        let fragment = self.expression(child, depth)?;
        self.finish_capture(fragment, name, start, anchor, owned)
    }

    // Source construction and binding publication must not enlarge the recursive
    // capture frame: 1024 nested wrappers still fail safely on a 2 MiB stack.
    #[inline(never)]
    fn finish_capture(
        &mut self,
        mut fragment: Fragment,
        name: &'static str,
        start: usize,
        anchor: usize,
        owned: bool,
    ) -> Option<Fragment> {
        // Java は Choice/rule が返した Parsed を、@f の収集より先に検査する。
        if !owned
            && fragment
                .parsed_source()
                .is_some_and(|source| source.text.is_some() || source.generated)
        {
            self.fail("AST field capture requires original input source; use capture_owned for general replay");
            return None;
        }
        if !owned && self.token_mode.is_some() {
            // Java の @f（__CaptureSite）は LazyChain なので、現在の kind の子だけを収集した token を
            // 返す。直接の LOOKAHEAD（match-only）は consumed の @f では幅0になる（#742、#1023）。
            fragment.clear_parsed_source();
            let kind = self.token_mode().kind;
            let mut site = self.classic_meta_node(fragment, kind, "__CaptureSite");
            let span = site.source.as_deref().expect("Classic collection").span;
            self.captures.push(name, span);
            site.captures.push(Capture {
                name,
                span,
                nodes: self.nodes[site.nodes[0]].children.clone(),
            });
            return Some(site);
        }
        // As Java NamedCapture, a Classic success that returned no token (a PEG assertion, or a
        // Choice that selected one) records the empty input at the cursor, whatever its kind.
        if owned && self.classic_returned_no_token(&fragment.nodes) {
            let at = self.code_point(self.mode_cursor());
            let span = Span { start: at, end: at };
            self.owned_captures
                .push(name, token::TokenSource::Input(span));
            self.mark_memoization_state_changed();
            return Some(fragment);
        }
        let source = if owned {
            fragment.parsed_source()
        } else {
            fragment.source.as_deref()
        };
        // A non-Classic @f is a consumed collector too: a Classic child of another kind (a
        // direct MatchOnly) contributes nothing, so the field is "" at the consumed cursor.
        let excluded =
            !owned && self.token_mode.is_none() && source.is_some_and(token::other_kind_classic);
        let span = source
            .filter(|source| (source.classic || owned) && !excluded)
            .map_or_else(
                || Span {
                    start: self.code_point(if excluded { self.position } else { start }),
                    // Java と同じ子の Parsed の root 原文を保存する。
                    end: self.code_point(self.position),
                },
                |source| source.span,
            );
        if !owned {
            // Keep the existing AST field contract and its input-only metadata. The site
            // collected no Classic node of another kind, so its field stays, with no node, when
            // the rule boundary drops that node (#1023).
            let mut nodes = fragment.nodes.clone();
            if source.is_some_and(|source| source.classic) {
                nodes.retain(|index| self.token_kind_at(*index) == token::TokenKind::Consumed);
            }
            self.captures.push(name, span);
            append_exact(
                &mut fragment.captures,
                &mut vec![Capture { name, span, nodes }],
            );
            // @f は収集境界（Java の __CaptureSite は LazyChain）。外側の owned capture へ Parsed 原文を
            // 渡さず、収集した値を返す（#1023）。
            fragment.clear_parsed_source();
            self.collect_native_child(&mut fragment, start);
            return Some(fragment);
        }
        let source = match source {
            Some(source) if source.generated => token::TokenSource::Generated {
                // Only a virtual collector that kept nothing has no text: it anchors here.
                anchor: if source.text.is_some() {
                    source.span.start
                } else {
                    anchor
                },
                text: source
                    .text
                    .as_deref()
                    .map_or("", |text| text.as_ref())
                    .to_owned(),
            },
            Some(source) if source.text.is_some() => token::TokenSource::Projected {
                span,
                text: Arc::clone(source.text.as_ref().unwrap()),
            },
            // A returned token keeps its own origin: an input-backed empty virtual token is input.
            _ => token::TokenSource::Input(span),
        };
        self.owned_captures.push(name, source);
        self.mark_memoization_state_changed();
        Some(fragment)
    }

    #[inline(never)]
    fn expression_capture_scope(&mut self, child: &Expr, depth: usize) -> Option<Fragment> {
        let mark = self.owned_captures.checkpoint();
        let result = self.expression(child, depth);
        self.owned_captures.rollback_checkpoint(mark);
        result
    }

    #[inline(never)]
    fn expression_rule_effects(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::RuleEffects { child, effects } => {
                if effects.scope_mode.is_some() {
                    self.scopes_mut().enter();
                }
                let fragment = self.expression(child, depth)?;
                if effects.scope_mode.is_some() {
                    self.scopes_mut().leave();
                }
                self.apply_rule_effects(&fragment, effects);
                Some(fragment)
            }
            _ => unreachable!("recursive expression dispatched by variant"),
        }
    }

    #[inline(never)]
    fn apply_rule_effects(&mut self, fragment: &Fragment, effects: &RuleEffects) {
        if let Some(declaration) = &effects.declares {
            for capture in fragment
                .captures
                .iter()
                .filter(|c| c.name == declaration.symbol_capture)
            {
                if let Some((name, offset)) = self.symbol_capture(capture.span) {
                    self.scopes_mut().declare(name, offset);
                }
            }
        }
        if let Some(target) = effects.backref {
            for capture in fragment.captures.iter().filter(|c| c.name == target) {
                if let Some((name, offset)) = self.symbol_capture(capture.span) {
                    let length = name.chars().count();
                    self.scopes_mut().add_reference(name, offset, length);
                    if !self.scopes.is_declared(name) {
                        self.scopes_mut().add_diagnostic(
                            &format!("未定義のシンボル: '{name}'"),
                            offset,
                            length,
                            Severity::Warning,
                        );
                    }
                }
            }
        }
    }

    #[inline(never)]
    fn expression_capture_equality(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::CaptureEquality { child, name } => {
                let fragment = self.expression(child, depth)?;
                self.apply_capture_equality(&fragment, name);
                Some(fragment)
            }
            _ => unreachable!("recursive expression dispatched by variant"),
        }
    }

    #[inline(never)]
    fn apply_capture_equality(&mut self, fragment: &Fragment, name: &str) {
        let mut first: Option<String> = None;
        for capture in fragment
            .captures
            .iter()
            .filter(|capture| capture.name == name)
        {
            let raw = self
                .text(capture.span)
                .expect("capture span belongs to source");
            let leading = raw.chars().take_while(|ch| *ch <= '\u{20}').count();
            let value = raw.trim_matches(|ch| ch <= '\u{20}').to_owned();
            let offset = capture.span.start + leading;
            let length = value.chars().count();
            if let Some(expected) = &first {
                if expected != &value {
                    self.scopes_mut().add_diagnostic(
                        &format!(
                            "back-reference mismatch: expected '{expected}' but got '{value}'"
                        ),
                        offset,
                        length,
                        Severity::Error,
                    );
                }
            } else {
                first = Some(value);
            }
        }
    }

    #[inline(never)]
    fn expression_value_boundary(&mut self, expression: &Expr, depth: usize) -> Option<Fragment> {
        match expression {
            Expr::TextValue(child)
            | Expr::ValueBoundary(child)
            | Expr::CaptureBoundary(_, child)
            | Expr::InputCaptureBoundary(_, child) => {
                let start = self.position;
                let mut fragment = self.expression(child, depth)?;
                if matches!(expression, Expr::InputCaptureBoundary(_, _))
                    && fragment
                        .parsed_source()
                        .is_some_and(|source| source.text.is_some() || source.generated)
                {
                    self.fail("AST field capture requires original input source; use capture_owned for general replay");
                    return None;
                }
                if self.track_owned_source {
                    fragment.clear_parsed_source();
                }
                // Java の CaptureBoundaryParser は Chain なので、consumed の収集値を境界にする。
                self.collect_native_child(&mut fragment, start);
                let rule = match expression {
                    Expr::CaptureBoundary(kind, _) | Expr::InputCaptureBoundary(kind, _) => {
                        kind.rule()
                    }
                    Expr::TextValue(_) => TEXT_VALUE_RULE,
                    _ => VALUE_BOUNDARY_RULE,
                };
                if self.token_mode.is_some() {
                    // Every boundary is Java's CaptureBoundaryParser: a Classic collector of the
                    // caller's kind, whatever its child's kind (#1023).
                    let fragment = self.classic_meta_node(
                        fragment,
                        self.token_mode().kind,
                        "CaptureBoundaryParser",
                    );
                    self.nodes[fragment.nodes[0]].rule = rule;
                    return Some(fragment);
                }
                let node_id = self.nodes.len();
                self.nodes.push(Node {
                    rule,
                    span: fragment
                        .source
                        .as_deref()
                        .map_or_else(|| self.span(start), |source| source.span),
                    children: fragment.nodes,
                    captures: vec![],
                });
                if let Some(source) = fragment.source.as_deref() {
                    self.mark_classic_node(node_id, source);
                }
                Some(Fragment {
                    nodes: vec![node_id],
                    captures: fragment.captures,
                    source: fragment.source,
                })
            }
            _ => unreachable!("recursive expression dispatched by variant"),
        }
    }

    fn symbol_capture(&self, span: Span) -> Option<(&'a str, usize)> {
        let raw = self.text(span)?;
        let leading = raw.chars().take_while(|c| *c <= '\u{20}').count();
        let name = raw.trim_matches(|c| c <= '\u{20}');
        (!name.is_empty()).then_some((name, span.start + leading))
    }

    fn code_start(&mut self) -> bool {
        if !self.at_start_of_line() {
            self.fail("start of line");
            return false;
        }
        if !self.consume_code_fence() || !self.consume_ascii_identifier("scheme") {
            return false;
        }
        if !self.remaining().starts_with(':') {
            self.fail(":");
            return false;
        }
        self.position += 1;
        if !self.consume_ascii_identifier("Java class name") {
            return false;
        }
        while self.remaining().starts_with('.') {
            self.position += 1;
            if !self.consume_ascii_identifier("Java class name segment") {
                return false;
            }
        }
        self.consume_end_of_line("opening code fence")
    }

    fn code_end(&mut self) -> bool {
        if !self.at_start_of_line() {
            self.fail("start of line");
            return false;
        }
        self.consume_code_fence() && self.consume_end_of_line("closing code fence")
    }

    fn at_start_of_line(&self) -> bool {
        self.position == 0
            || self
                .input
                .as_bytes()
                .get(self.position - 1)
                .is_some_and(|byte| matches!(byte, b'\r' | b'\n'))
    }

    fn consume_code_fence(&mut self) -> bool {
        if self.remaining().starts_with("```") {
            self.position += 3;
            true
        } else {
            self.fail("```");
            false
        }
    }

    fn consume_ascii_identifier(&mut self, expected: &str) -> bool {
        let bytes = self.input.as_bytes();
        if !bytes
            .get(self.position)
            .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
        {
            self.fail(expected);
            return false;
        }
        self.position += 1;
        while bytes
            .get(self.position)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        {
            self.position += 1;
        }
        true
    }

    fn consume_end_of_line(&mut self, expected: &str) -> bool {
        if self.remaining().starts_with("\r\n") {
            self.position += 2;
        } else if self.remaining().starts_with(['\r', '\n']) {
            self.position += 1;
        } else if !self.remaining().is_empty() {
            self.fail(expected);
            return false;
        }
        self.matched_position = self.position;
        true
    }

    fn longest_choice(
        &mut self,
        alternatives: &[Expr],
        depth: usize,
        unique: bool,
    ) -> Option<Fragment> {
        if self.token_mode.is_some() {
            return self.classic_longest_choice(alternatives, depth, unique);
        }
        if unique && !(2..=64).contains(&alternatives.len()) {
            self.unique_choice_failure_seen = true;
            self.fail("2 to 64 unique longest alternatives");
            return None;
        }
        let start = self.position;
        let node_start = self.nodes.len();
        // The winner stays boxed across the remaining alternatives and the recording and
        // selection run in their own frames, so nesting does not carry them per level (#1028).
        let mut winner: Option<Box<ChoiceWinner>> = None;
        let mut ties = 0;
        for alternative in alternatives {
            if self.excludes(alternative, depth) {
                continue;
            }
            let checkpoint = self.checkpoint();
            if self.match_cursor_policy.reset {
                self.matched_position = self.position;
            }
            let raised = match self.expression(alternative, depth) {
                Some(fragment) => {
                    self.record_longest_candidate(
                        &mut winner,
                        &mut ties,
                        start,
                        node_start,
                        fragment,
                    );
                    false
                }
                None => self.raised.is_some(),
            };
            self.restore(checkpoint);
            // A committed or labeled failure aborts the whole choice (#700).
            if raised {
                return None;
            }
        }
        self.select_longest_winner(winner, ties, start, unique)
    }

    #[inline(never)]
    fn record_longest_candidate(
        &mut self,
        winner: &mut Option<Box<ChoiceWinner>>,
        ties: &mut usize,
        start: usize,
        node_start: usize,
        fragment: Fragment,
    ) {
        let consumed = self.position - start;
        let replaces = winner
            .as_ref()
            .is_none_or(|current| consumed > current.position - start);
        if winner
            .as_ref()
            .is_some_and(|current| current.position == self.position)
        {
            *ties += 1;
        }
        if !replaces {
            return;
        }
        *ties = 1;
        let candidate = ChoiceWinner {
            position: self.position,
            matched_position: self.matched_position,
            node_start,
            nodes: self.nodes[node_start..].to_vec(),
            captures: {
                let mut captures = self.captures.clone();
                captures.commit_checkpoint();
                captures
            },
            owned_captures: {
                let mut captures = self.owned_captures.clone();
                captures.commit_checkpoint();
                captures
            },
            state: Rc::clone(&self.state),
            scopes: {
                let mut scopes = self.scopes.clone();
                scopes.commit_checkpoint();
                scopes
            },
            recoveries: self.recoveries.clone(),
            tokens: Rc::clone(&self.tokens),
            token_trace: self.token_trace.clone(),
            fragment,
        };
        // A longer candidate reuses the box: at most one allocation per choice.
        match winner {
            Some(current) => **current = candidate,
            None => *winner = Some(Box::new(candidate)),
        }
    }

    #[inline(never)]
    fn select_longest_winner(
        &mut self,
        winner: Option<Box<ChoiceWinner>>,
        ties: usize,
        start: usize,
        unique: bool,
    ) -> Option<Fragment> {
        if unique {
            if let Some(winner) = &winner {
                if winner.position == start || ties > 1 {
                    self.unique_choice_failure_seen = true;
                    self.fail_at(
                        winner.position,
                        if winner.position == start {
                            "nonempty unique longest alternative"
                        } else {
                            "unique longest alternative"
                        },
                    );
                    return None;
                }
            }
        }
        winner.map(|winner| {
            let mut winner = *winner;
            debug_assert_eq!(self.nodes.len(), winner.node_start);
            self.position = winner.position;
            self.matched_position = winner.matched_position;
            self.nodes.extend(winner.nodes);
            self.captures = winner.captures;
            self.owned_captures = winner.owned_captures;
            self.state = winner.state;
            self.tokens = winner.tokens;
            self.token_trace = winner.token_trace;
            winner
                .scopes
                .retain_journal_entry_count(self.scopes.journal_entries_created());
            winner.scopes.retain_memo_allocator(&self.scopes);
            self.scopes = winner.scopes;
            self.recoveries = winner.recoveries;
            winner.fragment
        })
    }

    fn ordered_choice<'b>(
        &mut self,
        alternatives: impl IntoIterator<Item = &'b Expr>,
        depth: usize,
    ) -> Option<Fragment> {
        let start = self.position;
        let count = self.nodes.len();
        for alternative in alternatives {
            if self.excludes(alternative, depth) {
                continue;
            }
            let candidate_reset = self.match_cursor_policy.reset;
            let checkpoint = self
                .token_mode
                .is_some()
                .then(|| Box::new(self.checkpoint()));
            if self.match_cursor_policy.reset {
                self.matched_position = self.position;
            }
            if let Some(fragment) = self.expression(alternative, depth) {
                self.finish_classic_candidate(checkpoint, true);
                return Some(fragment);
            }
            self.finish_classic_candidate(checkpoint, false);
            self.match_cursor_policy.reset = candidate_reset;
            self.position = start;
            self.nodes.truncate(count);
            // A committed or labeled failure is not caught by an ordinary choice (#700).
            if self.raised.is_some() {
                return None;
            }
        }
        None
    }

    fn predictive_choice(
        &mut self,
        alternatives: &[Expr],
        predictors: &[Predictor],
        depth: usize,
    ) -> Option<Fragment> {
        // With structural FIRST sets the generated predictors, and the retry that guards
        // them against a conservative predictor, are unnecessary (#300).
        if self.token_mode.is_some()
            || alternatives.len() != predictors.len()
            || self.first_sets.is_some()
        {
            if self.predictive_choice_counts.is_some() {
                return self.counted_ordered_choice(alternatives, predictors, depth);
            }
            return self.ordered_choice(alternatives.iter(), depth);
        }
        let raw = self.remaining();
        let after_trivia = self.prediction_after_trivia(raw);
        let selected = predictors
            .iter()
            .filter(|predictor| predictor.matches(raw, after_trivia))
            .count();
        if selected == 0 || selected == alternatives.len() {
            let result = self.ordered_choice(alternatives.iter(), depth);
            self.count_predictive_choice(alternatives, selected, result.is_some(), false);
            return result;
        }

        // A successful predicted path commits exactly like Choice. On failure,
        // retry the ordinary choice so diagnostics and custom ParseContext state
        // remain observationally equivalent even if a predictor is conservative.
        let checkpoint = self.checkpoint();
        if let Some(fragment) = self.ordered_choice(
            alternatives
                .iter()
                .zip(predictors)
                .filter_map(|(alternative, predictor)| {
                    predictor.matches(raw, after_trivia).then_some(alternative)
                }),
            depth,
        ) {
            self.commit_checkpoint(checkpoint);
            self.count_predictive_choice(alternatives, selected, true, false);
            return Some(fragment);
        }
        self.restore(checkpoint);
        if self.raised.is_some() {
            self.count_predictive_choice(alternatives, selected, false, false);
            return None;
        }
        let result = self.ordered_choice(alternatives.iter(), depth);
        self.count_predictive_choice(alternatives, selected, result.is_some(), true);
        result
    }

    /// The ordinary choice Classic token mode evaluates, counted as Java's predictive choice
    /// would be: an alternative the prediction allowed is a fast-path success, and a failure
    /// or another alternative needs the whole list. It is tried once here, so choices nested
    /// in a retried alternative are counted once instead of twice.
    #[cold]
    #[inline(never)]
    fn counted_ordered_choice(
        &mut self,
        alternatives: &[Expr],
        predictors: &[Predictor],
        depth: usize,
    ) -> Option<Fragment> {
        let raw = self.remaining();
        let after_trivia = self.prediction_after_trivia(raw);
        let allowed: Vec<bool> = (0..alternatives.len())
            .map(|index| {
                predictors
                    .get(index)
                    .is_none_or(|predictor| predictor.matches(raw, after_trivia))
            })
            .collect();
        let selected = allowed.iter().filter(|&&allowed| allowed).count();
        let tried = std::cell::Cell::new(0);
        let result = self.ordered_choice(
            alternatives.iter().enumerate().map(|(index, alternative)| {
                tried.set(index);
                alternative
            }),
            depth,
        );
        let pruned = selected > 0 && selected < alternatives.len();
        let full_retry = pruned
            && match &result {
                Some(_) => !allowed[tried.get()],
                None => self.raised.is_none(),
            };
        self.count_predictive_choice(alternatives, selected, result.is_some(), full_retry);
        result
    }

    #[inline]
    fn count_predictive_choice(
        &mut self,
        alternatives: &[Expr],
        selected: usize,
        succeeded: bool,
        full_retry: bool,
    ) {
        if let Some(counts) = &mut self.predictive_choice_counts {
            counts.record(&self.rules, alternatives, selected, succeeded, full_retry);
        }
    }

    /// Whether `candidate` is proven to fail here from its FIRST set, so it is not evaluated.
    /// Only active with deferred diagnostics: a failed candidate records nothing there, and
    /// the transaction around it restores every other observable (cursor, matched cursor,
    /// CST, captures, scopes and user state). Failure memo entries and hit counters may differ.
    #[inline]
    fn excludes(&mut self, candidate: &Expr, depth: usize) -> bool {
        let Some(table) = &self.first_sets else {
            return false;
        };
        if self.token_mode.is_some() || self.line_comments {
            return false;
        }
        let mut set = first::of(candidate, table, self.first_budget());
        if let Some(named) = &self.lexical_trivia {
            if self.lexing.is_some() {
                return false;
            }
            set = set.within_named_trivia(named.first);
        }
        if set.may_start(&self.input[self.position..], self.whitespace) {
            return false;
        }
        if self.exclusion_audit {
            // The audit evaluation replaces the skipped one (a failed `expression` restores
            // its checkpoint), so nested audits stay linear instead of doubling per level.
            let checkpoint = self.checkpoint();
            let matched = self.expression(candidate, depth).is_some();
            self.restore(checkpoint);
            assert!(
                !matched,
                "FIRST-set exclusion would skip a candidate that matches at byte {}",
                self.position
            );
        }
        true
    }

    /// Expression levels a candidate evaluated here may still nest (#1027): the FIRST walk
    /// stops where `expression` would report its resource failure.
    fn first_budget(&self) -> usize {
        first::EXPRESSION_NESTING.saturating_sub(self.expression_depth)
    }

    fn prediction_after_trivia<'b>(&self, raw: &'b str) -> &'b str {
        if let Some(definition) = self.lexical_trivia.as_ref().map(|named| &named.definition) {
            let mut position = 0;
            while let Some(end) = definition.match_at(raw, position) {
                if end <= position {
                    break;
                }
                position = end;
            }
            return &raw[position..];
        }
        if self.line_comments {
            let mut rest = raw;
            while let Some(comment) = rest.strip_prefix("//") {
                rest = &comment[comment.find(['\r', '\n']).unwrap_or(comment.len())..];
            }
            return rest;
        }
        if !self.whitespace {
            return raw;
        }
        let mut position = 0;
        loop {
            let start = position;
            while raw
                .as_bytes()
                .get(position)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 11 | 12))
            {
                position += 1;
            }
            let rest = &raw[position..];
            if rest.starts_with("//") {
                position += rest.find(['\r', '\n']).unwrap_or(rest.len());
            } else if let Some(comment) = rest.strip_prefix("/*") {
                if let Some(end) = comment.find("*/") {
                    position += end + 4;
                }
            }
            if position == start {
                return &raw[position..];
            }
        }
    }

    fn recovery_end(&self, mode: RecoveryMode, tokens: &[&str]) -> Option<usize> {
        let remaining = &self.input[self.position..];
        if remaining.is_empty() {
            return None;
        }
        let nearest = tokens
            .iter()
            .filter_map(|token| remaining.find(token).map(|at| (at, token.len())))
            .min_by(|left, right| left.0.cmp(&right.0).then(right.1.cmp(&left.1)));
        let length = match (mode, nearest) {
            (RecoveryMode::Sync, Some((at, token_len))) => at + token_len,
            (RecoveryMode::BeforeSync, Some((at, _))) if at > 0 => at,
            (RecoveryMode::BeforeSync, _) | (RecoveryMode::Sync, None) => return None,
            (RecoveryMode::Skip, Some((at, _))) if at > 0 => at,
            (RecoveryMode::Skip, Some(_)) => remaining.chars().next()?.len_utf8(),
            (RecoveryMode::Skip, None) if tokens.is_empty() => remaining.chars().next()?.len_utf8(),
            (RecoveryMode::Skip, None) => remaining.len(),
        };
        Some(self.position + length)
    }

    fn skip(&mut self) {
        self.skip_trivia();
        if self.matched_position > self.position
            && (self.whitespace || self.line_comments || self.lexical_trivia.is_some())
        {
            // Java's trivia parser fails its last attempt in a frame that starts at the
            // matched reach a lookahead or a line terminator left (#1118).
            self.fail_parser_frame();
        }
    }

    fn skip_trivia(&mut self) {
        if let Some(named) = &self.lexical_trivia {
            if !named.first.may_start(&self.input[self.position..], false) && self.lexing.is_none()
            {
                return;
            }
            let definition = &named.definition;
            if let Some(session) = &mut self.lexing {
                let end = session.skip(
                    self.position,
                    self.lexical_context.is_some(),
                    Some(definition),
                );
                if end != self.position {
                    self.position = end;
                    self.matched_position = end;
                }
                return;
            }
            while let Some(end) = definition.match_at(self.input, self.position) {
                if end <= self.position {
                    break;
                }
                self.position = end;
                self.matched_position = end;
            }
            return;
        }
        if self.line_comments {
            self.skip_line_comments();
            return;
        }
        if !self.whitespace {
            return;
        }
        if let Some(session) = &mut self.lexing {
            let end = session.skip(self.position, self.lexical_context.is_some(), None);
            if end != self.position {
                self.position = end;
                self.matched_position = end;
            }
            return;
        }
        loop {
            let start = self.position;
            while self
                .input
                .as_bytes()
                .get(self.position)
                .is_some_and(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 11 | 12))
            {
                self.position += 1;
            }
            let rest = &self.input[self.position..];
            if rest.starts_with("//") {
                self.position += rest.find(['\r', '\n']).unwrap_or(rest.len());
            } else if let Some(comment) = rest.strip_prefix("/*") {
                if let Some(end) = comment.find("*/") {
                    self.position += end + 4;
                } else if let Some(reuse) = &mut self.reuse {
                    reuse.observe(self.input.len());
                }
                // An unterminated comment is not trivia and will be rejected by full consumption.
            }
            if self.position == start {
                break;
            }
            self.matched_position = self.position;
        }
    }

    /// Java `ZeroOrMore(CPPComment)`: `//` and the rest of the line are consumed, while the
    /// `MatchOnly` line terminator (CRLF, CR, LF or EOF) still advances the matched cursor.
    fn skip_line_comments(&mut self) {
        while self.input[self.position..].starts_with("//") {
            let body = &self.input[self.position + 2..];
            self.position += 2 + body.find(['\r', '\n']).unwrap_or(body.len());
            let rest = &self.input[self.position..];
            self.matched_position = self.position
                + if rest.starts_with("\r\n") {
                    2
                } else {
                    usize::from(rest.starts_with(['\r', '\n']))
                };
        }
    }

    // Java AbstractTokenParser calls consume(0) on a failed consuming atom. Occurs
    // does not wrap that attempt in a child transaction, whereas chain/rule/capture
    // children roll themselves back. Keep this effect confined to UBNF occurrences.
    fn java_failed_atom(&mut self, child: &Expr) {
        match child {
            Expr::StopConsume(inner) => {
                let previous = self.token_mode;
                self.token_mode = Some(token::ParseMode {
                    kind: token::TokenKind::Consumed,
                    ..self.token_mode()
                });
                self.java_failed_atom(inner);
                self.token_mode = previous;
                return;
            }
            Expr::StopInvert(inner) => {
                self.java_failed_atom(inner);
                return;
            }
            _ => {}
        }
        if self.token_mode.is_some_and(|mode| !mode.kind.is_consumed()) {
            return;
        }
        if let Expr::MetadataCapture(_, child)
        | Expr::TextValue(child)
        | Expr::CaptureBoundary(_, child)
        | Expr::InputCaptureBoundary(_, child)
        | Expr::ValueBoundary(child)
        | Expr::TriviaScope { child, .. }
        | Expr::LexicalTriviaScope { child, .. }
        | Expr::LexicalContextScope { child, .. }
        | Expr::IndentationScope(child) = child
        {
            self.java_failed_atom(child);
            return;
        }
        if matches!(
            child,
            Expr::Literal(_)
                | Expr::JavaEmptyWord
                | Expr::CaseInsensitive(_)
                | Expr::Replay(_)
                | Expr::Any
                | Expr::CharRange(_, _)
                | Expr::Except(_)
                | Expr::Character { .. }
        ) {
            self.matched_position = self.position;
        }
    }

    // Matches Java NumberParser: optional sign, decimal, optional complete exponent.
    fn number(&mut self) -> bool {
        if self.options.diagnostics == Diagnostics::Detailed {
            self.number_with_diagnostics::<true>()
        } else {
            self.number_with_diagnostics::<false>()
        }
    }

    // Select once per token: the deferred success path keeps the original scanner without
    // a diagnostic-mode branch at every sign, digit run and optional exponent.
    fn number_with_diagnostics<const RECORD: bool>(&mut self) -> bool {
        let start = self.position;
        self.sign::<RECORD>();
        let mantissa = self.position;
        let before = self.digits::<RECORD>();
        let mut after = false;
        if self.input.as_bytes().get(self.position) == Some(&b'.') {
            let point = self.position;
            self.position += 1;
            self.trace_atom("PointParser", point);
            after = self.digits::<RECORD>();
        } else if RECORD {
            self.fail_number_at(self.position, NumberName::Point);
        }
        if !before && !after {
            if RECORD {
                // Failed Choice/Number frames start before the point/digit probes.
                self.fail_number_at(mantissa, NumberName::Chain);
                self.fail_number_at(start, NumberName::Number);
            }
            self.position = start;
            return false;
        }
        let exponent = self.position;
        let trace = token_trace::Mark::of(self.token_trace.as_ref());
        if self
            .input
            .as_bytes()
            .get(self.position)
            .is_some_and(|c| matches!(c, b'e' | b'E'))
        {
            self.position += 1;
            self.trace_atom("EParser", exponent);
            self.sign::<RECORD>();
            if !self.digits::<RECORD>() {
                // Keep the digit/sign failures, but accept only the mantissa (#717/#752).
                self.position = exponent;
                trace.restore(self.token_trace.as_mut());
                self.trace_atom("Optional", exponent);
            }
        } else {
            if RECORD {
                self.number_failure(NumberName::E);
                self.number_failure(NumberName::Exponent);
            }
            self.trace_atom("Optional", exponent);
        }
        true
    }

    // These parsers have no Java display hint. Their failed frames contribute their
    // class name, followed by the nearest enclosing terminal hint (PegLookahead).
    // As in Java, successful memo replay keeps the hint recorded by the first call.
    fn number_failure(&mut self, name: NumberName) {
        self.fail_number_at(self.position, name);
        if self.number_negative_hint {
            self.fail_number_at(self.position, NumberName::NegativeLookahead);
        }
    }

    fn sign<const RECORD: bool>(&mut self) {
        let start = self.position;
        if self
            .input
            .as_bytes()
            .get(self.position)
            .is_some_and(|c| matches!(c, b'+' | b'-'))
        {
            self.position += 1;
            self.trace_atom("SignParser", start);
        } else {
            if RECORD {
                self.number_failure(NumberName::Sign);
            }
            self.trace_atom("Optional", start);
        }
    }

    fn digits<const RECORD: bool>(&mut self) -> bool {
        let start = self.position;
        while self
            .input
            .as_bytes()
            .get(self.position)
            .is_some_and(u8::is_ascii_digit)
        {
            let digit = self.position;
            self.position += 1;
            self.trace_atom("DigitParser", digit);
        }
        // DetailedOnFailure (including the successful Auto full-input pass) must not
        // intern names or allocate diagnostic records. Java skips these same failures.
        if RECORD {
            self.number_failure(NumberName::Digit);
            if self.position == start {
                self.number_failure(NumberName::OneOrMore);
            }
        }
        self.position > start
    }
}

/// The failures a detailed Java `NumberParser` records, as `ParseContext::number_names` slots.
#[derive(Clone, Copy)]
enum NumberName {
    Sign,
    Digit,
    OneOrMore,
    Point,
    E,
    Exponent,
    Chain,
    Number,
    NegativeLookahead,
}

/// Java display text (or class name) per [`NumberName`]; Rust stores literals unquoted.
const NUMBER_NAMES: [&str; 9] = [
    "SignParser",
    "DigitParser",
    "OneOrMore",
    ".",
    "EParser",
    "ExponentParser",
    "Chain",
    "NumberParser",
    "negative lookahead",
];

/// One expression as seen by a structural analysis: its own verdict, or the children whose
/// verdicts all have to hold.
enum Visit<'e> {
    Leaf(bool),
    Children(&'e [Expr]),
    Child(&'e Expr),
    Pair(&'e Expr, &'e Expr),
}

/// Nesting the structural analyses follow on the native stack; a subtree below it is
/// walked with a heap stack, so arbitrarily deep grammars cannot overflow (#1028).
/// Ordinary grammars stay within it and allocate nothing for the walk.
const ANALYSIS_RECURSION: usize = 256;

/// Whether `visit` holds for every expression of the tree. Visits in pre-order from left to
/// right and stops at the first failure, exactly like nested `Iterator::all`.
fn all_expressions<'e>(
    expression: &'e Expr,
    visit: &mut impl FnMut(&'e Expr) -> Visit<'e>,
) -> bool {
    all_expressions_within(expression, visit, ANALYSIS_RECURSION)
}

fn all_expressions_within<'e>(
    expression: &'e Expr,
    visit: &mut impl FnMut(&'e Expr) -> Visit<'e>,
    budget: usize,
) -> bool {
    let Some(budget) = budget.checked_sub(1) else {
        return all_expressions_on_heap(expression, visit);
    };
    match visit(expression) {
        Visit::Leaf(holds) => holds,
        Visit::Children(children) => {
            for child in children {
                if !all_expressions_within(child, visit, budget) {
                    return false;
                }
            }
            true
        }
        Visit::Child(child) => all_expressions_within(child, visit, budget),
        Visit::Pair(first, second) => {
            all_expressions_within(first, visit, budget)
                && all_expressions_within(second, visit, budget)
        }
    }
}

#[inline(never)]
fn all_expressions_on_heap<'e>(
    expression: &'e Expr,
    visit: &mut impl FnMut(&'e Expr) -> Visit<'e>,
) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        match visit(expression) {
            Visit::Leaf(true) => {}
            Visit::Leaf(false) => return false,
            Visit::Children(children) => pending.extend(children.iter().rev()),
            Visit::Child(child) => pending.push(child),
            Visit::Pair(first, second) => pending.extend([second, first]),
        }
    }
    true
}

/// Whether every custom parser in the grammar permits deferred diagnostics.
///
/// Visits all rule expressions, including unreachable rules and nested combinators,
/// without following rule references (recursive grammars therefore terminate).
/// Full-input entry points call this once during preparation when resolving `Auto`,
/// never during parsing or a detailed retry. No result is cached in [`SharedGrammar`].
pub fn grammar_allows_deferred_diagnostics(rules: &[Rule]) -> bool {
    rules
        .iter()
        .all(|rule| expression_allows_deferred_diagnostics(&rule.expression))
}

fn expression_allows_deferred_diagnostics(expression: &Expr) -> bool {
    all_expressions(expression, &mut deferred_diagnostics_visit)
}

fn deferred_diagnostics_visit(expression: &Expr) -> Visit<'_> {
    match expression {
        Expr::Custom(_) | Expr::Character { .. } => Visit::Leaf(false),
        Expr::CustomWith {
            reads_diagnostics,
            replayable,
            ..
        } => Visit::Leaf(!reads_diagnostics && *replayable),
        Expr::Sequence(children)
        | Expr::NonOrdered(children)
        | Expr::Choice(children)
        | Expr::LongestChoice(children)
        | Expr::UniqueLongestChoice(children) => Visit::Children(children),
        Expr::PredictiveChoice { alternatives, .. } => Visit::Children(alternatives),
        Expr::MatchOnly(child)
        | Expr::InvertMatch(child)
        | Expr::StopInvert(child)
        | Expr::StopConsume(child)
        | Expr::OwnedCapture(_, child)
        | Expr::CaptureScope(child)
        | Expr::Capture(_, child)
        | Expr::MetadataCapture(_, child)
        | Expr::TextValue(child)
        | Expr::CaptureBoundary(_, child)
        | Expr::InputCaptureBoundary(_, child)
        | Expr::ValueBoundary(child)
        | Expr::Optional(child)
        | Expr::JavaOptional(child)
        | Expr::ZeroMatch(child)
        | Expr::Repeat { child, .. }
        | Expr::JavaRepeat { child, .. }
        | Expr::Lookahead { child, .. }
        | Expr::JavaNot(child)
        | Expr::RuleEffects { child, .. }
        | Expr::CaptureEquality { child, .. }
        | Expr::NamePredicate { child, .. }
        | Expr::SemanticPredicate { child, .. }
        | Expr::NameResolutionScope { child, .. }
        | Expr::SemanticPredicateScope { child, .. }
        | Expr::Recovery { child, .. }
        | Expr::TriviaScope { child, .. }
        | Expr::LexicalTriviaScope { child, .. }
        | Expr::LexicalContextScope { child, .. }
        | Expr::IndentationScope(child)
        | Expr::Commit { child, .. }
        | Expr::Label { child, .. } => Visit::Child(child),
        Expr::CatchLabels {
            child, alternative, ..
        } => Visit::Pair(child, alternative),
        Expr::JavaTerminatedRepeat {
            child, terminator, ..
        } => Visit::Pair(child, terminator),
        Expr::Lexical(_, _)
        | Expr::Indentation(_)
        | Expr::Literal(_)
        | Expr::JavaLiteral(_)
        | Expr::CaseInsensitive(_)
        | Expr::Number
        | Expr::Identifier
        | Expr::Grapheme
        | Expr::CodeStart
        | Expr::CodeEnd
        | Expr::LongCodeBlock
        | Expr::Quoted(_)
        | Expr::Rule(_)
        | Expr::Any
        | Expr::Eof
        | Expr::Empty
        | Expr::CharRange(_, _)
        | Expr::Except(_)
        | Expr::Until(_)
        | Expr::JavaLookahead { .. }
        | Expr::JavaEmpty
        | Expr::JavaEmptyWord
        | Expr::JavaEmptyLiteral
        | Expr::JavaUntil(_)
        | Expr::Error(_)
        | Expr::Replay(_)
        | Expr::Backreference(_) => Visit::Leaf(true),
    }
}

// FIRST 解析と同じく Weak で allocation を識別する。ルールを延命せず、
// allocation の再利用による別文法への誤適用を防ぐ。保持数も64に制限する。
// 共有文法の並列解析で Mutex を取り合わないよう、キャッシュはスレッドごとに持つ。
// 固定長の表にして、初回の登録でも heap を確保しない（unlaxer-alloc-audit）。
fn shared_grammar_needs_owned_source(grammar: &SharedGrammar) -> bool {
    use std::cell::RefCell;
    use std::sync::Weak;
    const CAPACITY: usize = 64;
    struct Cache {
        entries: [Option<(Weak<[Rule]>, bool)>; CAPACITY],
        next: usize,
    }
    thread_local! {
        static CACHE: RefCell<Cache> = const {
            RefCell::new(Cache {
                entries: [const { None }; CAPACITY],
                next: 0,
            })
        };
    }
    if Arc::strong_count(grammar) <= 1 {
        return grammar_needs_owned_source(grammar);
    }
    // TLS の破棄中（スレッド終了時の parse）はキャッシュせずに毎回走査する。
    CACHE
        .try_with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some((_, required)) = cache
                .entries
                .iter()
                .flatten()
                .find(|(weak, _)| std::ptr::eq(weak.as_ptr(), Arc::as_ptr(grammar)))
            {
                return *required;
            }
            let required = grammar_needs_owned_source(grammar);
            let slot = match cache.entries.iter().position(|entry| {
                entry
                    .as_ref()
                    .is_none_or(|(weak, _)| weak.strong_count() == 0)
            }) {
                Some(slot) => slot,
                None => {
                    let slot = cache.next;
                    cache.next = (slot + 1) % CAPACITY;
                    slot
                }
            };
            cache.entries[slot] = Some((Arc::downgrade(grammar), required));
            required
        })
        .unwrap_or_else(|_| grammar_needs_owned_source(grammar))
}

// Rule references are not followed: every installed rule is visited once. This also
// covers call-by-value after lowering and terminates for recursive grammars.
fn grammar_needs_owned_source(rules: &[Rule]) -> bool {
    rules
        .iter()
        .any(|rule| expression_needs_owned_source(&rule.expression))
}

// ParseContext::parse calls this once per parse, so the scan keeps its stack inline
// like requires_classic_mode instead of allocating (unlaxer-alloc-audit).
fn expression_needs_owned_source(expression: &Expr) -> bool {
    any_expression(expression, |expression| {
        matches!(
            expression,
            Expr::OwnedCapture(_, _) | Expr::Replay(_) | Expr::CaptureScope(_)
        )
    })
}

/// Whether `found` holds for this expression or one below it, without following rules.
fn any_expression<'a>(expression: &'a Expr, mut found: impl FnMut(&'a Expr) -> bool) -> bool {
    let mut scan = ClassicModeScan::new();
    let mut current = Some(expression);
    while let Some(expression) = current.take().or_else(|| scan.next()) {
        if found(expression) {
            return true;
        }
        current = scan.below(expression);
    }
    false
}

impl<'a> ClassicModeScan<'a> {
    /// The first expression directly below this one; the others wait for [`Self::next`].
    fn below(&mut self, expression: &'a Expr) -> Option<&'a Expr> {
        match expression {
            Expr::Custom(_) | Expr::Character { .. } | Expr::CustomWith { .. } => None,
            Expr::Sequence(children)
            | Expr::NonOrdered(children)
            | Expr::Choice(children)
            | Expr::LongestChoice(children)
            | Expr::UniqueLongestChoice(children)
            | Expr::PredictiveChoice {
                alternatives: children,
                ..
            } => self.children(children),
            Expr::MatchOnly(child)
            | Expr::InvertMatch(child)
            | Expr::StopInvert(child)
            | Expr::StopConsume(child)
            | Expr::Capture(_, child)
            | Expr::OwnedCapture(_, child)
            | Expr::CaptureScope(child)
            | Expr::MetadataCapture(_, child)
            | Expr::TextValue(child)
            | Expr::CaptureBoundary(_, child)
            | Expr::InputCaptureBoundary(_, child)
            | Expr::ValueBoundary(child)
            | Expr::Optional(child)
            | Expr::JavaOptional(child)
            | Expr::ZeroMatch(child)
            | Expr::Repeat { child, .. }
            | Expr::JavaRepeat { child, .. }
            | Expr::Lookahead { child, .. }
            | Expr::JavaNot(child)
            | Expr::RuleEffects { child, .. }
            | Expr::CaptureEquality { child, .. }
            | Expr::NamePredicate { child, .. }
            | Expr::SemanticPredicate { child, .. }
            | Expr::NameResolutionScope { child, .. }
            | Expr::SemanticPredicateScope { child, .. }
            | Expr::Recovery { child, .. }
            | Expr::TriviaScope { child, .. }
            | Expr::LexicalTriviaScope { child, .. }
            | Expr::LexicalContextScope { child, .. }
            | Expr::IndentationScope(child)
            | Expr::Commit { child, .. }
            | Expr::Label { child, .. } => Some(child.as_ref()),
            Expr::CatchLabels {
                child,
                alternative: other,
                ..
            }
            | Expr::JavaTerminatedRepeat {
                child,
                terminator: other,
                ..
            } => {
                self.defer(std::slice::from_ref(other.as_ref()));
                Some(child.as_ref())
            }
            Expr::Lexical(_, _)
            | Expr::Indentation(_)
            | Expr::Literal(_)
            | Expr::JavaLiteral(_)
            | Expr::CaseInsensitive(_)
            | Expr::Number
            | Expr::Identifier
            | Expr::Grapheme
            | Expr::CodeStart
            | Expr::CodeEnd
            | Expr::LongCodeBlock
            | Expr::Quoted(_)
            | Expr::Rule(_)
            | Expr::Any
            | Expr::Eof
            | Expr::Empty
            | Expr::CharRange(_, _)
            | Expr::Except(_)
            | Expr::Until(_)
            | Expr::JavaLookahead { .. }
            | Expr::JavaEmpty
            | Expr::JavaEmptyWord
            | Expr::JavaEmptyLiteral
            | Expr::JavaUntil(_)
            | Expr::Error(_)
            | Expr::Backreference(_)
            | Expr::Replay(_) => None,
        }
    }
}

/// Deepest expression nesting of one memoizable rule body, rule references not followed.
fn memoizable_body_nesting(rules: &[Rule], safe: &[bool]) -> usize {
    let mut pending = rules
        .iter()
        .zip(safe)
        .filter_map(|(rule, safe)| safe.then_some((&rule.expression, 1)))
        .collect::<Vec<_>>();
    let mut deepest = 0;
    let mut references = vec![];
    while let Some((expression, nesting)) = pending.pop() {
        deepest = deepest.max(nesting);
        match memo_safety_visit(expression, &mut references, false) {
            Visit::Leaf(_) => {}
            Visit::Children(children) => {
                pending.extend(children.iter().map(|child| (child, nesting + 1)));
            }
            Visit::Child(child) => pending.push((child, nesting + 1)),
            Visit::Pair(first, second) => {
                pending.extend([(first, nesting + 1), (second, nesting + 1)]);
            }
        }
    }
    deepest
}

fn memo_safe_rules(rules: &[Rule]) -> Vec<bool> {
    memo_safe_rules_for(rules, false)
}

fn memo_success_safe_rules(rules: &[Rule]) -> Vec<bool> {
    memo_safe_rules_for(rules, true)
}

fn memo_safe_rules_for(rules: &[Rule], success: bool) -> Vec<bool> {
    let mut references = vec![Vec::new(); rules.len()];
    let mut safe = rules
        .iter()
        .enumerate()
        .map(|(id, rule)| expression_is_memo_safe(&rule.expression, &mut references[id], success))
        .collect::<Vec<_>>();
    let mut referenced_by = vec![Vec::new(); rules.len()];
    for (parent, children) in references.iter().enumerate() {
        for child in children
            .iter()
            .copied()
            .filter(|child| *child < rules.len())
        {
            referenced_by[child].push(parent);
        }
    }
    let mut unsafe_worklist = safe
        .iter()
        .enumerate()
        .filter_map(|(id, safe)| (!safe).then_some(id))
        .collect::<Vec<_>>();
    while let Some(unsafe_rule) = unsafe_worklist.pop() {
        for parent in referenced_by[unsafe_rule].iter().copied() {
            if safe[parent] {
                safe[parent] = false;
                unsafe_worklist.push(parent);
            }
        }
    }
    safe
}

fn expression_is_memo_safe(expression: &Expr, references: &mut Vec<usize>, success: bool) -> bool {
    all_expressions(expression, &mut |expression| {
        memo_safety_visit(expression, references, success)
    })
}

fn memo_safety_visit<'e>(
    expression: &'e Expr,
    references: &mut Vec<usize>,
    success: bool,
) -> Visit<'e> {
    if success && matches!(expression, Expr::RuleEffects { .. }) {
        return Visit::Leaf(false); // Successful symbol/listener effects are not replayable.
    }
    match expression {
        Expr::Character { .. } => Visit::Leaf(false),
        Expr::Custom(_)
        | Expr::CustomWith { .. }
        | Expr::Replay(_)
        | Expr::Backreference(_)
        | Expr::OwnedCapture(_, _)
        | Expr::CaptureScope(_)
        | Expr::CaptureEquality { .. }
        | Expr::NamePredicate { .. }
        | Expr::SemanticPredicate { .. }
        | Expr::NameResolutionScope { .. }
        | Expr::SemanticPredicateScope { .. }
        | Expr::Recovery { .. } => Visit::Leaf(false),
        // No memo safety review (#184) covers the terminator transaction and its
        // rollback under match-only callers, so rules containing it are never cached.
        Expr::JavaTerminatedRepeat { .. } => Visit::Leaf(false),
        Expr::Rule(id) => {
            references.push(*id);
            Visit::Leaf(true)
        }
        Expr::Sequence(children)
        | Expr::NonOrdered(children)
        | Expr::Choice(children)
        | Expr::LongestChoice(children)
        | Expr::UniqueLongestChoice(children) => Visit::Children(children),
        Expr::PredictiveChoice { alternatives, .. } => Visit::Children(alternatives),
        Expr::MatchOnly(child)
        | Expr::InvertMatch(child)
        | Expr::StopInvert(child)
        | Expr::StopConsume(child)
        | Expr::Capture(_, child)
        | Expr::MetadataCapture(_, child)
        | Expr::TextValue(child)
        | Expr::CaptureBoundary(_, child)
        | Expr::InputCaptureBoundary(_, child)
        | Expr::ValueBoundary(child)
        | Expr::Optional(child)
        | Expr::JavaOptional(child)
        | Expr::ZeroMatch(child)
        | Expr::Repeat { child, .. }
        | Expr::JavaRepeat { child, .. }
        | Expr::Lookahead { child, .. }
        | Expr::JavaNot(child)
        | Expr::RuleEffects { child, .. }
        | Expr::TriviaScope { child, .. }
        | Expr::LexicalTriviaScope { child, .. }
        | Expr::LexicalContextScope { child, .. }
        | Expr::IndentationScope(child)
        | Expr::Commit { child, .. }
        | Expr::Label { child, .. } => Visit::Child(child),
        // Failure entries record the raised failure, so these stay memo-safe (#700).
        Expr::CatchLabels {
            child, alternative, ..
        } => Visit::Pair(child, alternative),
        Expr::Lexical(_, _)
        | Expr::Indentation(_)
        | Expr::Literal(_)
        | Expr::JavaLiteral(_)
        | Expr::CaseInsensitive(_)
        | Expr::Number
        | Expr::Identifier
        | Expr::Grapheme
        | Expr::CodeStart
        | Expr::CodeEnd
        | Expr::LongCodeBlock
        | Expr::Quoted(_)
        | Expr::Any
        | Expr::Eof
        | Expr::Empty
        | Expr::CharRange(_, _)
        | Expr::Except(_)
        | Expr::Until(_)
        | Expr::JavaLookahead { .. }
        | Expr::JavaEmpty
        | Expr::JavaEmptyWord
        | Expr::JavaEmptyLiteral
        | Expr::JavaUntil(_)
        | Expr::Error(_) => Visit::Leaf(true),
    }
}

/// Shared JSON string escaping for deterministic cross-language AST fixtures.
pub fn json_string(value: &str) -> String {
    let mut result = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            c if c < ' ' => result.push_str(&format!("\\u{:04x}", c as u32)),
            c => result.push(c),
        }
    }
    result.push('"');
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_source_tracking_is_scoped_and_absent_from_plain_success_memo() {
        let grammar = share_grammar(vec![Rule {
            name: "R0",
            expression: Expr::choice([
                Expr::JavaLookahead {
                    pattern: "x",
                    positive: true,
                },
                Expr::literal("q"),
            ])
            .stop_consume(),
        }]);
        for memo in [Memoization::Off, Memoization::SafeFailures] {
            let mut context = ParseContext::with_options("x", ParseOptions::with_memoization(memo));
            context.rules = Arc::clone(&grammar);
            context.memo_safe_rules = memo_safe_rules(&grammar);
            let checkpoint = context.checkpoint();
            let plain = context.expression(&Expr::Rule(0), 0).unwrap();
            assert!(plain.source.as_ref().unwrap().parsed_source.is_none());
            assert!(context.rule_result_source.is_none());
            assert!(context
                .success_memo
                .first
                .values()
                .all(|entry| entry.result_source.is_none()));
            context.restore(checkpoint);
            // Same rule/cursor in the same grammar: a plain memo cannot supply an
            // owned result. Its key must distinguish this later expression entry.
            context.parse(&Expr::Rule(0).capture_owned("w")).unwrap();
            assert_eq!(context.captured_text("w"), Some("x"));
            assert!(!context.track_owned_source);
            if memo == Memoization::SafeFailures {
                assert!(context
                    .success_memo
                    .first
                    .values()
                    .any(|entry| entry.result_source.is_some()));
            }
        }
    }

    #[test]
    fn owned_source_scan_includes_lowered_wrappers_and_unreachable_rules() {
        assert!(!grammar_needs_owned_source(&[Rule {
            name: "recursive",
            expression: Expr::Rule(0).capture("f").optional(),
        }]));
        for expression in [
            Expr::literal("q").capture_owned("w"),
            Expr::Replay("w"),
            Expr::literal("q").capture_scope(),
        ] {
            let grammar = share_grammar(vec![
                Rule {
                    name: "R0",
                    expression: Expr::Rule(0),
                },
                Rule {
                    name: "unreachable",
                    expression: expression.optional().stop_consume(),
                },
            ]);
            assert!(grammar_needs_owned_source(&grammar));
        }
    }

    #[test]
    fn owned_source_cache_keeps_grammars_separate_without_retaining_rules() {
        for required in [false, true, false, true] {
            let grammar = share_grammar(vec![Rule {
                name: "R0",
                expression: if required {
                    Expr::literal("q").capture_owned("w")
                } else {
                    Expr::literal("q")
                },
            }]);
            // Unique one-shot grammars keep Arc::get_mut available.
            assert_eq!(shared_grammar_needs_owned_source(&grammar), required);
            assert_eq!(Arc::weak_count(&grammar), 0);
            let shared = Arc::clone(&grammar);
            assert_eq!(shared_grammar_needs_owned_source(&shared), required);
            assert_eq!(shared_grammar_needs_owned_source(&shared), required);
            let weak = Arc::downgrade(&grammar);
            drop(shared);
            drop(grammar);
            assert!(weak.upgrade().is_none());
        }
    }

    #[test]
    fn nested_grammar_preserves_outer_owned_source_tracking_and_restores_it() {
        let grammar = share_grammar(vec![Rule {
            name: "R0",
            expression: Expr::literal("q"),
        }]);
        let mut context = ParseContext::new("qq");
        for enabled in [false, true] {
            context.track_owned_source = enabled;
            context.parse_shared_grammar(&grammar, 0, false).unwrap();
            assert_eq!(context.track_owned_source, enabled);
        }
        context
            .parse_shared_grammar(&grammar, 0, false)
            .unwrap_err();
        assert!(context.track_owned_source);
    }

    static PREDICTIVE_SKIPPED_CALLS: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);

    fn predictive_skipped(context: &mut ParseContext<'_>) -> ParseResult {
        PREDICTIVE_SKIPPED_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        context.error("skipped");
        Err(context.failure())
    }

    #[test]
    fn capture_stripping_preserves_nonbreaking_spaces_like_java() {
        assert_eq!(strip_capture("\u{001c}\u{3000}value \t"), "value");
        for c in ['\u{0085}', '\u{00a0}', '\u{2007}', '\u{202f}'] {
            let text = format!("{c}value{c}");
            assert_eq!(strip_capture(&text), text);
        }
    }

    #[test]
    fn detailed_errors_separate_trailing_input_from_farthest_failure() {
        let rules = vec![Rule {
            name: "root",
            expression: Expr::Choice(vec![
                Expr::Sequence(vec![
                    Expr::Literal("😀"),
                    Expr::Literal("!"),
                    Expr::Literal("?"),
                ]),
                Expr::Literal("😀"),
            ]),
        }];
        let diagnostic = parse_detailed(&rules, 0, false, "😀!x").unwrap_err();
        assert_eq!(diagnostic.kind, "trailing_input");
        assert_eq!(diagnostic.offset, 1);
        assert_eq!(diagnostic.expected, vec!["end of input"]);
        assert_eq!(diagnostic.farthest.offset, 2);
        assert_eq!(diagnostic.farthest.expected, vec!["?"]);
        assert_eq!(
            parse(&rules, 0, false, "😀!x").unwrap_err(),
            diagnostic.farthest
        );
        assert_eq!(
            diagnostic.canonical_json(),
            r#"{"kind":"trailing_input","offset":1,"expected":["end of input"],"farthestOffset":2,"farthestExpected":["?"]}"#
        );
        let syntax = parse_detailed(&rules, 0, false, "x").unwrap_err();
        assert_eq!(syntax.kind, "syntax");
        assert_eq!(syntax.offset, 0);
        assert_eq!(syntax.expected, vec!["😀"]);
        assert!(parse_detailed(&rules, 0, false, "😀!?").is_ok());
    }

    #[test]
    fn custom_parser_dynamic_expected_remains_owned() {
        fn dynamic_failure(context: &mut ParseContext<'_>) -> ParseResult {
            let expected = format!("dynamic {}", context.remaining());
            Err(context.error(&expected))
        }

        let mut context = ParseContext::new("value");
        let error = context.parse(&Expr::Custom(dynamic_failure)).unwrap_err();
        assert_eq!(error.offset, 0);
        assert_eq!(error.expected, vec!["dynamic value"]);
    }

    #[test]
    fn expected_names_intern_dynamic_and_static_text_once() {
        let mut names = ExpectedNames::default();
        let first = names.intern(&String::from("z"));
        assert_eq!(names.intern("z"), first);
        let second = names.intern("a");
        assert_eq!(names.intern(&String::from("a")), second);
        assert_ne!(first, second);
        for index in 0..128 {
            let name = format!("dynamic {index}");
            let id = names.intern(&name);
            assert_eq!(names.intern(&name.clone()), id);
            assert_eq!(names.name(id), name);
        }
        assert_eq!(names.intern("z"), first);
        assert_eq!(names.intern("a"), second);
        assert_eq!(names.remaining.len(), 129);
    }

    #[test]
    fn dynamic_expected_names_preserve_failure_order_after_rollback() {
        let mut context = ParseContext::new("");
        context.fail("z");
        context.fail(&String::from("a"));
        context.fail("a");
        let result: Result<(), ParseError> = context.transaction(|_| {
            Err(ParseError {
                offset: 0,
                expected: vec!["m".to_owned(), "z".to_owned(), "m".to_owned()],
            })
        });
        assert!(result.is_err());
        context.fail("m");
        assert_eq!(context.expected, vec![0, 1, 2]);
        assert_eq!(context.expected_names.remaining.len(), 2);
        assert_eq!(context.position(), 0);
        assert_eq!(context.failure().expected, vec!["a", "m", "z"]);
        assert_eq!(
            context.failure().to_string(),
            "at code point 0: expected a, m, z"
        );
    }

    #[test]
    fn rollback_unicode_and_diagnostic_offsets() {
        let rules = vec![
            Rule {
                name: "root",
                expression: Expr::Choice(vec![
                    Expr::Sequence(vec![Expr::Rule(1), Expr::Literal("!")]),
                    Expr::Sequence(vec![Expr::Rule(1), Expr::Literal("?")]),
                ]),
            },
            Rule {
                name: "word",
                expression: Expr::Literal("😀"),
            },
        ];
        let tree = parse(&rules, 0, false, "😀?").unwrap();
        assert_eq!(tree.nodes.len(), 2); // failed branch left no CST nodes
        assert_eq!(tree.nodes[tree.root].span, Span { start: 0, end: 2 });
        assert_eq!(tree.text(tree.nodes[0].span), "😀");
        let error = parse(&rules, 0, false, "😀x").unwrap_err();
        assert_eq!(error.offset, 1);
        assert_eq!(error.expected, vec!["!", "?"]);
    }

    #[test]
    fn unicode_spans_match_binary_search_at_every_boundary() {
        for input in ["", "ascii", "éあ😀e\u{301}\r\n\0z", "😀"] {
            let mut context = ParseContext::new(input);
            let boundaries = context.byte_offsets.clone();
            for &end in &boundaries {
                context.position = end;
                for &start in boundaries.iter().take_while(|&&start| start <= end) {
                    assert_eq!(
                        context.span(start),
                        Span {
                            start: boundaries.binary_search(&start).unwrap(),
                            end: boundaries.binary_search(&end).unwrap(),
                        },
                        "{input:?}: {start}..{end}"
                    );
                }
            }
        }
    }

    #[test]
    fn code_point_rejects_non_boundaries_and_out_of_range_offsets() {
        for input in ["", "ascii", "éあ😀e\u{301}"] {
            let context = ParseContext::new(input);
            for byte in (0..=input.len() + 1).chain(std::iter::once(usize::MAX)) {
                if context.byte_offsets.binary_search(&byte).is_err() {
                    assert!(
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            context.code_point(byte)
                        }))
                        .is_err(),
                        "{input:?}: {byte}"
                    );
                }
            }
        }
    }

    #[test]
    fn predictive_choice_prunes_only_proven_impossible_alternatives() {
        PREDICTIVE_SKIPPED_CALLS.store(0, std::sync::atomic::Ordering::Relaxed);
        let rules = vec![Rule {
            name: "root",
            expression: Expr::PredictiveChoice {
                alternatives: vec![Expr::Custom(predictive_skipped), Expr::Literal("alpha")],
                predictors: vec![Predictor::Literal("beta"), Predictor::Literal("alpha")],
            },
        }];
        assert!(parse(&rules, 0, false, "alpha").is_ok());
        assert_eq!(
            PREDICTIVE_SKIPPED_CALLS.load(std::sync::atomic::Ordering::Relaxed),
            0
        );
    }

    #[test]
    fn predictive_choice_preserves_order_and_retries_full_choice_after_miss() {
        let ordered = vec![Rule {
            name: "root",
            expression: Expr::PredictiveChoice {
                alternatives: vec![Expr::Literal("a"), Expr::Literal("ab")],
                predictors: vec![Predictor::Literal("a"), Predictor::Literal("a")],
            },
        }];
        assert_eq!(parse(&ordered, 0, false, "ab").unwrap_err().offset, 1);

        // Even malformed/manual predictor metadata cannot change acceptance:
        // the selected branch fails and ordinary Choice is retried.
        let fallback = vec![Rule {
            name: "root",
            expression: Expr::PredictiveChoice {
                alternatives: vec![
                    Expr::Sequence(vec![Expr::Literal("a"), Expr::Literal("x")]),
                    Expr::Literal("ab"),
                ],
                predictors: vec![Predictor::Literal("a"), Predictor::Literal("z")],
            },
        }];
        assert!(parse(&fallback, 0, false, "ab").is_ok());
    }

    #[test]
    fn predictive_choice_considers_java_trivia_without_consuming_it() {
        let rules = vec![Rule {
            name: "root",
            expression: Expr::PredictiveChoice {
                alternatives: vec![
                    Expr::Sequence(vec![Expr::Literal("alpha")]),
                    Expr::Sequence(vec![Expr::Literal("beta")]),
                ],
                predictors: vec![Predictor::Literal("alpha"), Predictor::Literal("beta")],
            },
        }];
        assert!(parse(&rules, 0, true, " /* lead */ beta").is_ok());
    }

    #[test]
    fn lexical_predictors_match_only_necessary_ascii_starts() {
        let unchanged = "";
        for source in ["0", "+1", "-2", ".5", "-.5", "12."] {
            assert!(Predictor::Number.matches(source, unchanged), "{source}");
        }
        for source in ["", "+", "-.", ".", "x", "١"] {
            assert!(!Predictor::Number.matches(source, unchanged), "{source}");
        }
        for source in ["name", "_name", "Z9"] {
            assert!(Predictor::Identifier.matches(source, unchanged), "{source}");
        }
        for source in ["", "9name", "é"] {
            assert!(
                !Predictor::Identifier.matches(source, unchanged),
                "{source}"
            );
        }
        assert!(Predictor::Quoted('"').matches("\"value\"", unchanged));
        assert!(!Predictor::Quoted('"').matches("'value'", unchanged));
    }

    #[test]
    fn number_full_consumption_and_comments() {
        let rules = vec![Rule {
            name: "root",
            expression: Expr::Sequence(vec![Expr::Number]),
        }];
        for input in ["0", "+1", "-.5", "12.", "1E-2", " /*😀*/ 2 //ok"] {
            assert!(parse(&rules, 0, true, input).is_ok(), "{input}");
        }
        for input in ["", ".", "+", "1e", "1x", "2/*unclosed", "١"] {
            assert!(parse(&rules, 0, true, input).is_err(), "{input}");
        }
    }

    #[test]
    fn recursion_limit_is_a_diagnostic() {
        let rules = vec![Rule {
            name: "cycle",
            expression: Expr::Rule(0),
        }];
        assert!(parse(&rules, 0, false, "").unwrap_err().expected[0].contains("256"));
        let rules = vec![Rule {
            name: "named_cycle",
            expression: Expr::Sequence(vec![Expr::Rule(0)]).lexical_trivia_scope(
                lexical::LexicalExpression {
                    op: lexical::Op::LITERAL,
                    text: " ",
                    min: 0,
                    max: 0,
                    children: vec![],
                },
            ),
        }];
        for memoization in [Memoization::Off, Memoization::SafeFailures] {
            let diagnostic = parse_detailed_with_options(
                &rules,
                0,
                false,
                "",
                ParseOptions::with_memoization(memoization),
            )
            .unwrap_err();
            assert_eq!(diagnostic.farthest.offset, 0);
            assert_eq!(diagnostic.farthest.expected, vec!["rule nesting below 256"]);
        }
    }

    #[test]
    fn resource_failure_is_not_memoized_and_aborts_the_context() {
        let grammar = share_grammar(vec![Rule {
            name: "root",
            expression: Expr::Literal("ok"),
        }]);
        let mut context = ParseContext::with_options(
            "ok",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );
        context.rules = Arc::clone(&grammar);
        context.memo_safe_rules = memo_safe_rules(&grammar);
        context.expression_depth = 1024;
        assert!(context.rule(0, 1).is_none());
        assert!(context
            .failure()
            .expected
            .iter()
            .any(|value| value.contains("1024")));
        context.expression_depth = 0;
        assert!(context.rule(0, 1).is_none());
        assert_eq!(context.position(), 0);
        assert!(context.failure_memo.first.is_empty());
        assert_eq!(context.memoized_failure_hits(), 0);
    }

    #[test]
    fn rule_depth_and_invalid_id_diagnostics_keep_their_priority() {
        let grammar = share_grammar(vec![Rule {
            name: "root",
            expression: Expr::Literal("unused"),
        }]);
        for memoization in [Memoization::Off, Memoization::SafeFailures] {
            for (id, depth, expected) in [
                (usize::MAX, 255, "valid rule reference"),
                (usize::MAX, 256, "rule nesting below 256"),
                (0, 256, "rule nesting below 256"),
            ] {
                let mut context =
                    ParseContext::with_options("", ParseOptions::with_memoization(memoization));
                context.rules = Arc::clone(&grammar);
                context.memo_safe_rules = memo_safe_rules(&grammar);
                assert!(context.rule(id, depth).is_none());
                assert_eq!(context.failure().expected, vec![expected]);
                assert_eq!(context.memoized_failure_hits(), 0);
                assert!(context.diagnostic_frames.is_empty());
            }
        }
    }

    #[test]
    fn deferred_diagnostics_preserve_memo_keys_hits_and_checkpoint_metrics() {
        // This pins the deferred pass itself; FIRST-set exclusion (#300) legitimately
        // removes memo probes and checkpoints and is covered by its own tests.
        set_candidate_exclusion_for_current_thread(Some(CandidateExclusion::Off));
        let grammar = share_grammar(vec![
            Rule {
                name: "root",
                expression: Expr::choice([Expr::Rule(1), Expr::Rule(1), Expr::literal("😀ok")]),
            },
            Rule {
                name: "fails",
                expression: Expr::literal("😀")
                    .then(Expr::choice([Expr::literal("no"), Expr::literal("never")])),
            },
            Rule {
                name: "unsafe",
                expression: Expr::Backreference("name"),
            },
        ]);
        for input in ["😀ok", "😀bad"] {
            let options = ParseOptions::with_memoization(Memoization::SafeFailures);
            let mut detailed = ParseContext::with_options(input, options);
            let mut deferred = ParseContext::with_options(
                input,
                options.with_diagnostics(Diagnostics::DetailedOnFailure),
            );
            for context in [&mut detailed, &mut deferred] {
                context.rules = Arc::clone(&grammar);
                context.memo_safe_rules = memo_safe_rules(&grammar);
                context.enable_checkpoint_metrics();
                assert_eq!(context.rule(0, 0).is_some(), input == "😀ok");
                assert_eq!(context.memoized_failure_hits(), 1);
            }
            assert_eq!(detailed.memo_safe_rules, deferred.memo_safe_rules);
            assert_eq!(deferred.memo_safe_rules, [true, true, false]);
            assert_eq!(
                detailed.failure_memo.first.len(),
                deferred.failure_memo.first.len()
            );
            for key in detailed.failure_memo.first.keys() {
                let diagnostic = deferred.failure_memo.first.get(key).unwrap();
                assert_eq!(diagnostic.farthest, None);
                assert!(matches!(diagnostic.expected, ExpectedIds::Empty));
            }
            assert_eq!(
                detailed.snapshot_checkpoint_metrics(),
                deferred.snapshot_checkpoint_metrics()
            );
            assert_eq!(deferred.farthest, 0);
            assert!(deferred.expected.is_empty());
            assert!(deferred.expected_names.first.is_none());
            assert!(deferred.diagnostic_frames.is_empty());
            assert_eq!(deferred.diagnostic_frames.capacity(), 0);
            // Replaying even a populated diagnostic is inert in the deferred pass.
            deferred.replay_failure(&FailureDiagnostic {
                farthest: Some(input.len()),
                expected: ExpectedIds::Single(123),
                ..FailureDiagnostic::default()
            });
            assert_eq!(deferred.farthest, 0);
            assert!(deferred.expected.is_empty());
        }
    }

    #[test]
    fn safe_failure_memoization_is_opt_in_and_replays_local_diagnostics() {
        let grammar = share_grammar(vec![
            Rule {
                name: "root",
                expression: Expr::Sequence(vec![
                    Expr::Lookahead {
                        child: Box::new(Expr::Rule(1)),
                        positive: false,
                    },
                    Expr::Rule(1),
                ]),
            },
            Rule {
                name: "r",
                expression: Expr::Sequence(vec![Expr::Literal("a"), Expr::Literal("x")]),
            },
        ]);

        let mut off = ParseContext::new("az");
        assert!(off.parse_shared_grammar(&grammar, 0, false).is_err());
        assert_eq!(off.memoized_failure_hits(), 0);

        let mut on = ParseContext::with_options(
            "az",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );
        let error = on.parse_shared_grammar(&grammar, 0, false).unwrap_err();
        assert_eq!(on.memoized_failure_hits(), 1);
        assert_eq!(error.offset, 1);
        assert_eq!(error.expected, vec!["x"]);
    }

    #[test]
    fn failure_memo_hits_and_misses_across_scalar_bucket_boundaries() {
        let grammar = share_grammar(vec![Rule {
            name: "fails_after_one_scalar",
            expression: Expr::Any.then(Expr::choice([
                Expr::Literal("z"),
                Expr::Literal("!"),
                Expr::Literal("z"),
            ])),
        }]);
        for scalar in ["a", "😀"] {
            let input = scalar.repeat(260);
            let mut context = ParseContext::with_options(
                &input,
                ParseOptions::with_memoization(Memoization::SafeFailures),
            );
            context.rules = Arc::clone(&grammar);
            context.memo_safe_rules = memo_safe_rules(&grammar);
            context.enable_checkpoint_metrics();
            let mut off = ParseContext::new(&input);
            off.rules = Arc::clone(&grammar);
            off.enable_checkpoint_metrics();

            for (attempt, position) in [255, 256, 257, 257, 255, 256].into_iter().enumerate() {
                let byte = context.byte_offsets[position];
                context.position = byte;
                context.matched_position = byte;
                context.farthest = 0;
                context.expected.clear();
                context.diagnostic_frames.push(FailureDiagnostic::default());
                let metrics_before = context.snapshot_checkpoint_metrics();
                assert!(context.rule(0, 0).is_none());
                assert_eq!(context.position, byte);
                assert_eq!(context.matched_position, byte);
                assert!(context.nodes.is_empty());
                assert_eq!(context.memoized_failure_hits(), attempt.saturating_sub(2));
                let diagnostic = context.diagnostic_frames.pop().unwrap();
                assert_eq!(
                    diagnostic.farthest,
                    Some(context.byte_offsets[position + 1])
                );
                assert_eq!(
                    expected_values(&context.expected_names, &diagnostic),
                    vec!["z", "!"]
                );
                assert_eq!(
                    context.failure(),
                    ParseError {
                        offset: position + 1,
                        expected: vec!["!".to_owned(), "z".to_owned()],
                    }
                );
                if attempt < 3 {
                    off.position = byte;
                    off.matched_position = byte;
                    assert!(off.rule(0, 0).is_none());
                    assert_eq!(context.failure(), off.failure());
                    assert_eq!(
                        context.snapshot_checkpoint_metrics(),
                        off.snapshot_checkpoint_metrics()
                    );
                } else {
                    assert_eq!(context.snapshot_checkpoint_metrics(), metrics_before);
                }
            }
            assert_eq!(context.failure_memo.first.len(), 1);
            assert_eq!(context.failure_memo.remaining.len(), 1);
            assert_eq!(context.failure_memo.remaining[0].len(), 2);
        }
    }

    #[test]
    fn failure_memo_allocates_entry_storage_only_for_populated_buckets() {
        let mut memo = FailureMemoBuckets::default();
        let key = FailureMemoKey::new(0, 0, 0, false);
        assert!(memo.get(8, &key).is_none());
        assert_eq!(memo.first.capacity(), 0);
        assert_eq!(memo.remaining.capacity(), 0);

        let mut names = ExpectedNames::default();
        memo.insert(0, key, failure_diagnostic(&mut names, 0, &["first"]));
        assert_eq!(memo.remaining.capacity(), 0);
        let distant_key = FailureMemoKey::new(0, 8 * FAILURE_MEMO_BUCKET_SIZE, 0, false);
        memo.insert(
            8,
            distant_key,
            failure_diagnostic(&mut names, distant_key.position, &["last"]),
        );
        assert!(memo.remaining[..7].iter().all(|map| map.capacity() == 0));
        assert_eq!(
            expected_values(&names, memo.get(0, &key).unwrap()),
            vec!["first"]
        );
        assert_eq!(
            expected_values(&names, memo.get(8, &distant_key).unwrap()),
            vec!["last"]
        );
        assert!(memo.get(7, &distant_key).is_none());
    }

    #[test]
    fn failure_diagnostic_promotes_single_id_and_keeps_first_seen_order() {
        let mut diagnostic = FailureDiagnostic::default();
        assert!(matches!(diagnostic.expected, ExpectedIds::Empty));
        diagnostic.record(2, 7);
        diagnostic.record(2, 7);
        diagnostic.record(1, 9);
        assert!(matches!(diagnostic.expected, ExpectedIds::Single(7)));
        assert_eq!(diagnostic.expected_values(), &[7]);

        diagnostic.record(2, 3);
        diagnostic.record(2, 7);
        diagnostic.record(2, 5);
        assert!(matches!(diagnostic.expected, ExpectedIds::Few(3, _)));
        assert_eq!(diagnostic.expected_values(), &[7, 3, 5]);
        let shared = diagnostic.clone();

        diagnostic.record(2, 4);
        assert!(matches!(diagnostic.expected, ExpectedIds::Few(4, _)));
        diagnostic.record(2, 3);
        diagnostic.record(2, 6);
        assert!(matches!(diagnostic.expected, ExpectedIds::Multiple(_)));
        diagnostic.record(2, 4);
        assert_eq!(diagnostic.expected_values(), &[7, 3, 5, 4, 6]);

        diagnostic.record(3, 9);
        assert_eq!(diagnostic.farthest, Some(3));
        assert!(matches!(diagnostic.expected, ExpectedIds::Single(9)));
        assert_eq!(shared.expected_values(), &[7, 3, 5]);

        let mut other = FailureDiagnostic::default();
        other.record(3, 1);
        diagnostic.merge(&other);
        diagnostic.merge(&other);
        assert_eq!(diagnostic.expected_values(), &[9, 1]);
    }

    #[test]
    fn replay_failure_shares_multiple_ids_until_the_frame_changes() {
        let mut context = ParseContext::new("abc");
        let diagnostic = failure_diagnostic(
            &mut context.expected_names,
            2,
            &["z", "a", "z", "b", "c", "d"],
        );
        context.diagnostic_frames.push(FailureDiagnostic::default());
        context.replay_failure(&diagnostic);
        context.replay_failure(&diagnostic);
        let frame = context.diagnostic_frames.last().unwrap();
        let (ExpectedIds::Multiple(frame_ids), ExpectedIds::Multiple(memo_ids)) =
            (&frame.expected, &diagnostic.expected)
        else {
            panic!("multiple expected IDs must retain shared storage");
        };
        assert!(Rc::ptr_eq(frame_ids, memo_ids));
        assert_eq!(frame.expected_values(), &[0, 1, 2, 3, 4]);
        assert_eq!(context.failure().expected, vec!["a", "b", "c", "d", "z"]);

        context.fail_at(2, "m");
        assert_eq!(diagnostic.expected_values(), &[0, 1, 2, 3, 4]);
        assert_eq!(
            context.failure().expected,
            vec!["a", "b", "c", "d", "m", "z"]
        );
        assert_eq!(
            context.diagnostic_frames.last().unwrap().expected_values(),
            &[0, 1, 2, 3, 4, 5]
        );
    }

    fn failure_diagnostic(
        names: &mut ExpectedNames,
        position: usize,
        expected: &[&str],
    ) -> FailureDiagnostic {
        let mut diagnostic = FailureDiagnostic::default();
        for expected in expected {
            diagnostic.record(position, names.intern(expected));
        }
        diagnostic
    }

    fn expected_values<'a>(
        names: &'a ExpectedNames,
        diagnostic: &FailureDiagnostic,
    ) -> Vec<&'a str> {
        diagnostic
            .expected_values()
            .iter()
            .map(|&id| names.name(id))
            .collect()
    }

    fn replay_memoized_failure(
        global: (usize, &[&str]),
        frame: Option<(usize, &[&str])>,
        memoized: (usize, &[&str]),
    ) -> ParseContext<'static> {
        let rules = share_grammar(vec![Rule {
            name: "memoized",
            expression: Expr::Literal("unused"),
        }]);
        let mut context = ParseContext::with_options(
            "",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );
        context.rules = rules;
        context.memo_safe_rules = vec![true];
        let global = failure_diagnostic(&mut context.expected_names, global.0, global.1);
        let frame = frame.map_or_else(FailureDiagnostic::default, |(position, expected)| {
            failure_diagnostic(&mut context.expected_names, position, expected)
        });
        let memoized = failure_diagnostic(&mut context.expected_names, memoized.0, memoized.1);
        context.farthest = global.farthest.unwrap_or(0);
        context.expected = global.expected_values().to_vec();
        context.diagnostic_frames.push(frame);
        context
            .failure_memo
            .insert(0, FailureMemoKey::new(0, 0, 0, false), memoized);

        assert!(context.rule(0, 0).is_none());
        assert_eq!(context.memoized_failure_hits(), 1);
        context
    }

    #[test]
    fn memo_hit_bulk_replay_preserves_expected_order() {
        let context = replay_memoized_failure((0, &[]), None, (0, &["z", "a", "m"]));

        assert_eq!(
            context
                .expected
                .iter()
                .map(|&id| context.expected_names.name(id))
                .collect::<Vec<_>>(),
            vec!["z", "a", "m"]
        );
        assert_eq!(
            expected_values(
                &context.expected_names,
                context.diagnostic_frames.last().unwrap()
            ),
            vec!["z", "a", "m"]
        );
    }

    #[test]
    fn memo_hit_bulk_replay_shares_interned_ids_and_deduplicates_names() {
        let dynamic = String::from("a");
        let mut context = replay_memoized_failure(
            (0, &["shared", &dynamic]),
            None,
            (0, &["z", "a", &dynamic, "shared", "z", "b", "c"]),
        );
        let memoized = context
            .failure_memo
            .get(0, &FailureMemoKey::new(0, 0, 0, false))
            .unwrap()
            .clone();
        let frame = context.diagnostic_frames.last().unwrap();
        let (ExpectedIds::Multiple(frame_ids), ExpectedIds::Multiple(memo_ids)) =
            (&frame.expected, &memoized.expected)
        else {
            panic!("multiple expected IDs must retain shared storage");
        };
        assert!(Rc::ptr_eq(frame_ids, memo_ids));
        assert_eq!(context.expected, vec![0, 1, 2, 3, 4]);
        assert_eq!(frame.expected_values(), &[2, 1, 0, 3, 4]);
        assert_eq!(
            context.failure().expected,
            vec!["a", "b", "c", "shared", "z"]
        );

        // Extending the live frame must leave the shared memo entry unchanged.
        context.fail("m");
        assert_eq!(memoized.expected_values(), &[2, 1, 0, 3, 4]);
        assert_eq!(context.expected, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(
            context.diagnostic_frames.last().unwrap().expected_values(),
            &[2, 1, 0, 3, 4, 5]
        );
        assert_eq!(
            context.failure().expected,
            vec!["a", "b", "c", "m", "shared", "z"]
        );
    }

    #[test]
    fn memo_hit_bulk_replay_replaces_diagnostic_when_farthest_advances() {
        let context = replay_memoized_failure(
            (1, &["old-global"]),
            Some((1, &["old-frame"])),
            (2, &["new-b", "new-a"]),
        );

        assert_eq!(context.farthest, 2);
        assert_eq!(
            context
                .expected
                .iter()
                .map(|&id| context.expected_names.name(id))
                .collect::<Vec<_>>(),
            vec!["new-b", "new-a"]
        );
        let frame = context.diagnostic_frames.last().unwrap();
        assert_eq!(frame.farthest, Some(2));
        assert_eq!(
            expected_values(&context.expected_names, frame),
            vec!["new-b", "new-a"]
        );
    }

    #[test]
    fn memo_hit_bulk_replay_merges_at_same_farthest() {
        let context = replay_memoized_failure(
            (2, &["global", "shared"]),
            Some((2, &["frame", "shared"])),
            (2, &["shared", "memo-b", "memo-a"]),
        );

        assert_eq!(context.farthest, 2);
        assert_eq!(
            context
                .expected
                .iter()
                .map(|&id| context.expected_names.name(id))
                .collect::<Vec<_>>(),
            vec!["global", "shared", "memo-b", "memo-a"]
        );
        assert_eq!(
            expected_values(
                &context.expected_names,
                context.diagnostic_frames.last().unwrap()
            ),
            vec!["frame", "shared", "memo-b", "memo-a"]
        );
    }

    #[test]
    fn memo_hit_bulk_replay_ignores_diagnostic_behind_farthest() {
        let context =
            replay_memoized_failure((3, &["global"]), Some((3, &["frame"])), (2, &["memo"]));

        assert_eq!(context.farthest, 3);
        assert_eq!(
            context
                .expected
                .iter()
                .map(|&id| context.expected_names.name(id))
                .collect::<Vec<_>>(),
            vec!["global"]
        );
        assert_eq!(
            expected_values(
                &context.expected_names,
                context.diagnostic_frames.last().unwrap()
            ),
            vec!["frame"]
        );
    }

    /// `E ::= T '+' E | T '-' E | T ; T ::= '(' E ')' | 'x'` tries every nested group three
    /// times per level, so it only finishes in reasonable work when failures are reused.
    #[test]
    fn named_trivia_keeps_nested_backtracking_memoized() {
        let spaces = |text| lexical::LexicalExpression {
            op: lexical::Op::LITERAL,
            text,
            min: 0,
            max: 0,
            children: vec![],
        };
        let rules = |trivia: Option<&'static str>| {
            let scope = |expression: Expr| match trivia {
                Some(text) => expression.lexical_trivia_scope(spaces(text)),
                None => expression.trivia_scope(true),
            };
            let suffixed = |operator| {
                Expr::Sequence(vec![Expr::Rule(1), Expr::Literal(operator), Expr::Rule(0)])
            };
            vec![
                Rule {
                    name: "E",
                    expression: scope(Expr::Choice(vec![
                        suffixed("+"),
                        suffixed("-"),
                        Expr::Rule(1),
                    ])),
                },
                Rule {
                    name: "T",
                    expression: scope(Expr::Choice(vec![
                        Expr::Sequence(vec![Expr::Literal("("), Expr::Rule(0), Expr::Literal(")")]),
                        Expr::Literal("x"),
                    ])),
                },
            ]
        };
        let run = |rules: &[Rule], input: &str, memoization| {
            let grammar = share_grammar(rules.to_vec());
            let mut context = ParseContext::with_options(
                input,
                ParseOptions::with_memoization(memoization).with_diagnostics(Diagnostics::Detailed),
            );
            context.parse_shared_grammar(&grammar, 0, false).unwrap();
            let span = Span {
                start: 0,
                end: context.position(),
            };
            (
                span,
                context.memoized_failure_hits() + context.memoized_success_hits(),
            )
        };
        let nested = |depth: usize| format!("{}x {}", "( ".repeat(depth), ") ".repeat(depth));
        for depth in [1, 4] {
            let input = nested(depth);
            let (off, _) = run(&rules(Some(" ")), &input, Memoization::Off);
            let (safe, hits) = run(&rules(Some(" ")), &input, Memoization::SafeFailures);
            assert_eq!(off, safe);
            // The same work is reused under named whitespace as under the built-in one.
            assert_eq!(
                hits,
                run(&rules(None), &input, Memoization::SafeFailures).1,
                "depth {depth}"
            );
            assert!(hits > 0);
        }
        // Without reuse this is 3^24 attempts.
        let input = nested(24);
        let (span, _) = run(&rules(Some(" ")), &input, Memoization::SafeFailures);
        assert_eq!(span.end, input.len());
    }

    #[test]
    fn named_trivia_numbers_equal_definitions_once_and_stops_at_the_limit() {
        let definition = |max| lexical::LexicalExpression {
            op: lexical::Op::LITERAL,
            text: " ",
            min: 0,
            max,
            children: vec![],
        };
        let mut context = ParseContext::new("");
        let first = context.name_trivia(&definition(0));
        assert_eq!(first.number, 1);
        assert_eq!(context.name_trivia(&definition(1)).number, 2);
        assert_eq!(context.name_trivia(&definition(0)), first);
        for max in 2..MAX_NAMED_TRIVIA as i32 {
            context.name_trivia(&definition(max));
        }
        assert_eq!(context.named_trivia.len(), MAX_NAMED_TRIVIA);
        assert_eq!(context.name_trivia(&definition(-1)).number, 0);
        assert_eq!(context.named_trivia.len(), MAX_NAMED_TRIVIA);
        assert_eq!(context.name_trivia(&definition(0)), first);
        let key = |number| FailureMemoKey::new(0, 0, 0, false).with_named_trivia(number);
        assert_ne!(key(0), key(1));
        assert_ne!(key(1), key(MAX_NAMED_TRIVIA));
        assert!(key(MAX_NAMED_TRIVIA).modes <= u32::MAX as usize);
    }

    #[test]
    fn lexical_trivia_cannot_replay_failures_from_another_definition() {
        fn trivia(text: &'static str) -> lexical::LexicalExpression {
            lexical::LexicalExpression {
                op: lexical::Op::LITERAL,
                text,
                min: 0,
                max: 0,
                children: vec![],
            }
        }
        for memoization in [Memoization::Off, Memoization::SafeFailures] {
            let rules = vec![
                Rule {
                    name: "root",
                    expression: Expr::Choice(vec![
                        Expr::Rule(1).lexical_trivia_scope(trivia("#")),
                        Expr::Rule(1).lexical_trivia_scope(trivia(" ")),
                    ]),
                },
                Rule {
                    name: "pair",
                    expression: Expr::Sequence(vec![Expr::Literal("a"), Expr::Literal("b")]),
                },
            ];
            let tree = parse_detailed_with_options(
                &rules,
                0,
                false,
                "a b",
                ParseOptions::with_memoization(memoization),
            )
            .unwrap();
            assert_eq!(tree.nodes[tree.root].span, Span { start: 0, end: 3 });
        }
    }

    #[test]
    fn safe_failure_memo_key_distinguishes_all_parser_state_dimensions() {
        let grammar = share_grammar(vec![Rule {
            name: "r",
            expression: Expr::Sequence(vec![Expr::Literal("a"), Expr::Literal("x")]),
        }]);
        let mut context = ParseContext::with_options(
            " ay",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );
        context.rules = Arc::clone(&grammar);
        context.memo_safe_rules = memo_safe_rules(&grammar);
        context.grammar_session = 17;

        let cases = [
            ((0, 0, 0, false), (Some(0), vec!["a".to_owned()])),
            ((0, 1, 0, false), (Some(0), vec!["a".to_owned()])),
            ((0, 0, 0, true), (Some(2), vec!["x".to_owned()])),
            ((1, 0, 0, false), (Some(2), vec!["x".to_owned()])),
        ];

        for &(state, ref expected) in &cases {
            let (position, matched_position, depth, whitespace) = state;
            context.position = position;
            context.matched_position = matched_position;
            context.whitespace = whitespace;
            context.diagnostic_frames.push(FailureDiagnostic::default());
            assert!(context.rule(0, depth).is_none());
            let diagnostic = context
                .diagnostic_frames
                .pop()
                .expect("test installed a diagnostic frame");
            assert_eq!(
                (
                    diagnostic.farthest,
                    context.expected_names.strings(diagnostic.expected_values())
                ),
                *expected
            );
        }
        assert_eq!(context.memoized_failure_hits(), 0);

        for &(state, ref expected) in &cases {
            let (position, matched_position, depth, whitespace) = state;
            context.position = position;
            context.matched_position = matched_position;
            context.whitespace = whitespace;
            context.diagnostic_frames.push(FailureDiagnostic::default());
            assert!(context.rule(0, depth).is_none());
            let diagnostic = context
                .diagnostic_frames
                .pop()
                .expect("test installed a diagnostic frame");
            assert_eq!(
                (
                    diagnostic.farthest,
                    context.expected_names.strings(diagnostic.expected_values())
                ),
                *expected
            );
        }
        assert_eq!(context.memoized_failure_hits(), cases.len());

        // The rule depth is no key dimension: a deeper retry within the limits reuses (#1188).
        (
            context.position,
            context.matched_position,
            context.whitespace,
        ) = (0, 0, false);
        assert!(context.rule(0, 1).is_none());
        assert_eq!(context.memoized_failure_hits(), cases.len() + 1);
    }

    #[test]
    fn memo_replay_across_nested_frames_keeps_expected_sorted_and_unique() {
        let grammar = share_grammar(vec![
            Rule {
                name: "root",
                expression: Expr::Sequence(vec![
                    Expr::Lookahead {
                        child: Box::new(Expr::Rule(1)),
                        positive: false,
                    },
                    Expr::Rule(1),
                ]),
            },
            Rule {
                name: "outer",
                expression: Expr::Choice(vec![
                    Expr::Rule(2),
                    Expr::Literal("z"),
                    Expr::Literal("a"),
                    Expr::Literal("a"),
                ]),
            },
            Rule {
                name: "inner",
                expression: Expr::Choice(vec![Expr::Literal("m"), Expr::Literal("a")]),
            },
        ]);
        let mut context = ParseContext::with_options(
            "q",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );

        let error = context
            .parse_shared_grammar(&grammar, 0, false)
            .unwrap_err();

        assert_eq!(context.memoized_failure_hits(), 1);
        assert_eq!(error.offset, 0);
        assert_eq!(error.expected, vec!["a", "m", "z"]);
    }

    #[test]
    fn nested_memo_frames_merge_success_and_failure_diagnostics_into_outer_memo() {
        let grammar = share_grammar(vec![
            Rule {
                name: "outer",
                expression: Expr::Sequence(vec![Expr::Rule(1), Expr::Rule(3)]),
            },
            Rule {
                name: "successful_middle",
                expression: Expr::Choice(vec![Expr::Rule(2), Expr::Literal("")]),
            },
            Rule {
                name: "failed_inner",
                expression: Expr::Choice(vec![Expr::Literal("inner-b"), Expr::Literal("inner-a")]),
            },
            Rule {
                name: "failed_middle",
                expression: Expr::Rule(4),
            },
            Rule {
                name: "failed_deepest",
                expression: Expr::Choice(vec![Expr::Literal("tail-b"), Expr::Literal("tail-a")]),
            },
        ]);
        let mut context = ParseContext::with_options(
            "q",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );
        context.rules = Arc::clone(&grammar);
        context.memo_safe_rules = memo_safe_rules(&grammar);
        context.grammar_session = 17;

        assert!(context.rule(0, 0).is_none());

        // Sequence stores the same reset=false key that Java's Chain looks up.
        let key = FailureMemoKey::new(0, 0, 0, false).with_match_policy(MatchCursorPolicy {
            reset: false,
            non_ordered: false,
        });
        let outer = context
            .failure_memo
            .get(0, &key)
            .expect("outer failure was memoized");
        assert_eq!(outer.farthest, Some(0));
        assert_eq!(
            outer
                .expected_values()
                .iter()
                .map(|&id| context.expected_names.name(id))
                .collect::<Vec<_>>(),
            vec!["inner-b", "inner-a", "tail-b", "tail-a"]
        );
        assert_eq!(
            context.failure(),
            ParseError {
                offset: 0,
                expected: vec![
                    "inner-a".to_owned(),
                    "inner-b".to_owned(),
                    "tail-a".to_owned(),
                    "tail-b".to_owned(),
                ],
            }
        );
    }

    // #794 normalizes reset before the memo lookup, but a failed rule must still leave the
    // owner's cursor policy as the unmemoized evaluation does (memo transparency).
    #[test]
    fn memoized_rule_leaves_the_unmemoized_cursor_policy() {
        let grammar = share_grammar(vec![
            Rule {
                name: "sequence",
                expression: Expr::Sequence(vec![Expr::Literal("a"), Expr::Literal("b")]),
            },
            Rule {
                name: "number",
                expression: Expr::Number,
            },
            Rule {
                name: "identifier",
                expression: Expr::Identifier,
            },
        ]);
        for (input, rule) in [("ax", 0), ("ab", 0), ("-", 1), ("1", 1), ("-", 2), ("a", 2)] {
            for token_mode in [None, Some(token::ParseMode::default())] {
                let observe = |memoization| {
                    let mut context = ParseContext::with_options(
                        input,
                        ParseOptions::with_memoization(memoization),
                    );
                    context.rules = Arc::clone(&grammar);
                    context.memo_safe_rules = memo_safe_rules(&grammar);
                    context.token_mode = token_mode;
                    // The third call starts after a sibling Chain set reset=false; Java's
                    // Chain uses the same key for it, so it also replays.
                    let observed = [true, true, false]
                        .into_iter()
                        .map(|reset| {
                            context.position = 0;
                            context.matched_position = 0;
                            context.match_cursor_policy = MatchCursorPolicy {
                                reset,
                                non_ordered: false,
                            };
                            let result = context.rule(rule, 0).is_some();
                            let policy = context.match_cursor_policy;
                            (
                                result,
                                context.position,
                                context.matched_position,
                                policy.reset,
                                policy.non_ordered,
                            )
                        })
                        .collect::<Vec<_>>();
                    let hits = context.memoized_failure_hits() + context.memoized_success_hits();
                    (observed, hits)
                };
                let (off, _) = observe(Memoization::Off);
                let (memo, hits) = observe(Memoization::SafeFailures);
                assert_eq!(memo, off, "{input}/{rule}/{token_mode:?}");
                assert!(
                    off.iter().all(|row| !row.3),
                    "{input}/{rule}/{token_mode:?}"
                );
                if !off[0].0 {
                    assert_eq!(hits, 2, "{input}/{rule}/{token_mode:?}");
                }
            }
        }
    }

    #[test]
    fn native_failure_memo_replays_policy_through_rule_references() {
        let grammar = share_grammar(vec![
            Rule {
                name: "alias",
                expression: Expr::Rule(1),
            },
            Rule {
                name: "chain",
                expression: Expr::Sequence(vec![Expr::Literal("z")]),
            },
        ]);
        for memo in [Memoization::Off, Memoization::SafeFailures] {
            let mut context =
                ParseContext::with_options("ab", ParseOptions::with_memoization(memo));
            context.rules = Arc::clone(&grammar);
            context.memo_safe_rules = memo_safe_rules(&grammar);
            context.matched_position = 1;
            for expected_hits in 0..3 {
                context.match_cursor_policy.reset = true;
                assert!(context.expression(&Expr::Rule(0), 0).is_none());
                assert!(!context.match_cursor_policy.reset);
                assert_eq!((context.position, context.matched_position), (0, 1));
                assert_eq!(
                    context.memoized_failure_hits(),
                    if memo == Memoization::Off {
                        0
                    } else {
                        expected_hits
                    }
                );
            }
        }
    }

    #[test]
    fn memoized_rule_does_not_capture_a_sibling_lookahead_diagnostic() {
        let grammar = share_grammar(vec![
            Rule {
                name: "root",
                expression: Expr::Sequence(vec![
                    Expr::Lookahead {
                        child: Box::new(Expr::Choice(vec![
                            Expr::Sequence(vec![Expr::Literal("az"), Expr::Error("far")]),
                            Expr::Rule(1),
                        ])),
                        positive: false,
                    },
                    Expr::Rule(1),
                ]),
            },
            Rule {
                name: "r",
                expression: Expr::Sequence(vec![Expr::Literal("a"), Expr::Literal("x")]),
            },
        ]);

        let error = parse_detailed_shared_with_options(
            &grammar,
            0,
            false,
            "az",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        )
        .unwrap_err();
        assert_eq!(error.farthest.offset, 1);
        assert_eq!(error.farthest.expected, vec!["x"]);
    }

    #[test]
    fn shared_grammar_sessions_evict_failures_and_restore_the_caller_session() {
        let grammar = share_grammar(vec![Rule {
            name: "root",
            expression: Expr::Choice(vec![Expr::Literal("x"), Expr::Literal("x")]),
        }]);
        let mut context = ParseContext::with_options(
            "y",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );
        context.grammar_session = 41;

        for _ in 0..3 {
            assert!(context.parse_shared_grammar(&grammar, 0, false).is_err());
            assert!(context.failure_memo.first.is_empty());
            assert!(context.failure_memo.remaining.is_empty());
            assert_eq!(context.grammar_session, 41);
        }
    }

    #[test]
    fn custom_and_backreference_ancestors_are_not_memoized() {
        static CUSTOM_CALLS: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(0);
        fn custom(context: &mut ParseContext<'_>) -> ParseResult {
            CUSTOM_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            context.error("custom");
            Err(context.failure())
        }
        let rules = vec![
            Rule {
                name: "custom_parent",
                expression: Expr::Choice(vec![Expr::Rule(1), Expr::Rule(1)]),
            },
            Rule {
                name: "custom",
                expression: Expr::Custom(custom),
            },
            Rule {
                name: "backreference_parent",
                expression: Expr::Rule(3),
            },
            Rule {
                name: "backreference",
                expression: Expr::Backreference("name"),
            },
            Rule {
                name: "safe",
                expression: Expr::Literal("safe"),
            },
        ];
        assert_eq!(
            memo_safe_rules(&rules),
            vec![false, false, false, false, true]
        );
        let mut context = ParseContext::with_options(
            "",
            ParseOptions::with_memoization(Memoization::SafeFailures),
        );
        let grammar = share_grammar(rules);
        assert!(context.parse_shared_grammar(&grammar, 0, false).is_err());
        assert_eq!(CUSTOM_CALLS.load(std::sync::atomic::Ordering::Relaxed), 2);
        assert_eq!(context.memoized_failure_hits(), 0);
    }
}

#[cfg(test)]
mod parse_bindings_tests {
    use super::*;
    #[test]
    fn bindings_are_owned_read_only_and_context_local() {
        let mut bindings = BTreeMap::from([(
            "words".to_owned(),
            vec!["𠮷".to_owned(), String::new(), "𠮷".to_owned()],
        )]);
        let a = ParseContext::with_bindings("𠮷", bindings.clone(), ParseOptions::default());
        bindings.insert("words".to_owned(), vec!["changed".to_owned()]);
        let b = ParseContext::with_bindings("𠮷", bindings, ParseOptions::default());
        assert_eq!(a.binding_values("words"), ["𠮷", "", "𠮷"]);
        assert_eq!(b.binding_values("words"), ["changed"]);
        assert!(a.binding_values("missing").is_empty());
        assert!(ParseContext::new("𠮷").binding_values("words").is_empty());
    }
}

fn classic_collector_label(expression: &Expr) -> Option<&'static str> {
    match expression {
        Expr::Sequence(_) => Some("Chain"),
        Expr::NonOrdered(_) => Some("NonOrdered"),
        Expr::Recovery { .. } => Some("SyncPointRecoveryParser"),
        Expr::Choice(_) | Expr::PredictiveChoice { .. } => Some("Choice"),
        Expr::LongestChoice(_) => Some("LongestChoice"),
        Expr::UniqueLongestChoice(_) => Some("UniqueLongestChoice"),
        Expr::Optional(_) | Expr::JavaOptional(_) => Some("Optional"),
        Expr::Repeat {
            min: 0, max: None, ..
        }
        | Expr::JavaRepeat {
            min: 0, max: None, ..
        }
        | Expr::JavaTerminatedRepeat {
            min: 0, max: None, ..
        } => Some("ZeroOrMore"),
        Expr::Repeat {
            min: 1, max: None, ..
        }
        | Expr::JavaRepeat {
            min: 1, max: None, ..
        }
        | Expr::JavaTerminatedRepeat {
            min: 1, max: None, ..
        } => Some("OneOrMore"),
        Expr::Repeat { .. }
        | Expr::JavaRepeat { .. }
        | Expr::JavaTerminatedRepeat { .. }
        | Expr::ZeroMatch(_) => Some("Occurs"),
        Expr::CodeStart => Some("CodeStartParser"),
        Expr::CodeEnd => Some("CodeEndParser"),
        Expr::Number => Some("NumberParser"),
        Expr::Identifier => Some("IdentifierParser"),
        Expr::Quoted('\'') => Some("SingleQuotedParser"),
        Expr::Quoted('"') => Some("DoubleQuotedParser"),
        _ => None,
    }
}

/// The caller state a Java Occurs terminator transaction restores or keeps.
struct TerminatorFrame {
    checkpoint: Checkpoint,
    policy: MatchCursorPolicy,
    mode: Option<token::ParseMode>,
}

/// Non-ordered collection state retained while a candidate recurses.
struct NonOrdered {
    selected: Vec<bool>,
    result: Fragment,
    collection: Option<Box<token::NativeCollection>>,
    owner_start: usize,
}

/// Ordinary repetition between body attempts (see `expression_repeat`).
#[derive(Default)]
struct Repetition {
    result: Fragment,
    /// The native consumed collection of the body results (see `append_fragment`).
    collection: Option<Box<token::NativeCollection>>,
    owner_start: usize,
    iterations: usize,
    start: usize,
    progress_start: usize,
    count: usize,
    min: usize,
    max: Option<usize>,
    java: bool,
    /// ZeroMatch: one attempt despite `max == Some(0)`.
    probe: bool,
}

/// Loop state of a Java Occurs with a terminator, boxed out of the recursive frame.
struct TerminatedRepeat {
    result: Fragment,
    /// The native consumed collection of the body and terminator results (see `append_fragment`).
    collection: Option<Box<token::NativeCollection>>,
    owner_start: usize,
    iterations: usize,
    terminated: Terminator,
    /// Mode cursor before the terminator; a body that leaves it unchanged stops the loop.
    progress_start: usize,
    /// Consumed cursor and node count before the body, restored when it fails.
    start: usize,
    count: usize,
}

/// How a Java Occurs terminator attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Terminator {
    Absent,
    /// Matched under a match-only caller kind, so its transaction was rolled back.
    RolledBack,
    Committed,
}

/// Classic collectors whose Java parsers are `CollectingParser`s: committing such a
/// terminator wraps its token once more. Word, captures and name scopes only append.
fn java_collector_label(expression: &Expr) -> Option<&'static str> {
    classic_collector_label(expression).or(match expression {
        Expr::JavaUntil(_) => Some("WildCardStringTerminatorParser"),
        Expr::Eof => Some("EndOfSourceParser"),
        Expr::JavaEmpty => Some("EmptyParser"),
        // Every ConstructedSingleChildParser is a CollectingParser: Commit/Label and the
        // propagation wrappers, Not (`!'x'`) and PegLookahead. `&'x'` is a MatchOnly whose
        // match-only token the consumed collection filters out.
        Expr::Commit { .. } => Some("Commit"),
        Expr::Label { .. } => Some("Label"),
        Expr::StopConsume(_) => Some("DoConsumePropagationStopper"),
        Expr::StopInvert(_) => Some("InvertMatchPropagationStopper"),
        Expr::InvertMatch(_) => Some("NotPropagatableSource"),
        Expr::JavaLookahead {
            positive: false, ..
        } => Some("Not"),
        Expr::JavaNot(_) => Some("Not"),
        Expr::Lookahead { .. } => Some("PegLookahead"),
        _ => None,
    })
}

/// Small inline work lists keep ordinary parser entries allocation-free. Very
/// deep/wide rule graphs can spill without recursion or a fixed analysis limit.
struct ClassicModeScan<'a> {
    siblings: [Option<std::slice::Iter<'a, Expr>>; 32],
    depth: usize,
    overflow: Vec<std::slice::Iter<'a, Expr>>,
    rules: [usize; 64],
    rule_count: usize,
    extra_rules: std::collections::BTreeSet<usize>,
}
impl<'a> ClassicModeScan<'a> {
    fn new() -> Self {
        Self {
            siblings: std::array::from_fn(|_| None),
            depth: 0,
            overflow: Vec::new(),
            rules: [0; 64],
            rule_count: 0,
            extra_rules: Default::default(),
        }
    }
    fn children(&mut self, children: &'a [Expr]) -> Option<&'a Expr> {
        let (first, rest) = children.split_first()?;
        self.defer(rest);
        Some(first)
    }
    /// Visits `later` after the current expression, in this scan and with its visited
    /// rules (#720): CATCH's alternative, like a sibling of its body.
    fn defer(&mut self, later: &'a [Expr]) {
        if !later.is_empty() {
            if self.depth < self.siblings.len() && self.overflow.is_empty() {
                self.siblings[self.depth] = Some(later.iter());
                self.depth += 1;
            } else {
                self.overflow.push(later.iter());
            }
        }
    }
    fn next(&mut self) -> Option<&'a Expr> {
        while let Some(last) = self.overflow.last_mut() {
            if let Some(next) = last.next() {
                return Some(next);
            }
            self.overflow.pop();
        }
        while self.depth > 0 {
            if let Some(next) = self.siblings[self.depth - 1].as_mut().unwrap().next() {
                return Some(next);
            }
            self.depth -= 1;
            self.siblings[self.depth] = None;
        }
        None
    }
    fn visit_rule(&mut self, id: usize) -> bool {
        if self.rules[..self.rule_count].contains(&id) {
            return false;
        }
        if self.rule_count < self.rules.len() {
            self.rules[self.rule_count] = id;
            self.rule_count += 1;
            true
        } else {
            self.extra_rules.insert(id)
        }
    }
}
#[inline(never)]
fn requires_classic_mode<'a>(expression: &'a Expr, rules: &'a [Rule]) -> bool {
    let mut scan = ClassicModeScan::new();
    let mut current = Some(expression);
    while let Some(expression) = current.take().or_else(|| scan.next()) {
        current = match expression {
            Expr::ZeroMatch(_)
            | Expr::OwnedCapture(_, _)
            | Expr::Replay(_)
            | Expr::CaptureScope(_)
            | Expr::MatchOnly(_)
            | Expr::InvertMatch(_)
            | Expr::StopInvert(_)
            | Expr::StopConsume(_)
            | Expr::Character { .. } => return true,
            Expr::Rule(id) => {
                if scan.visit_rule(*id) {
                    rules.get(*id).map(|rule| &rule.expression)
                } else {
                    None
                }
            }
            Expr::Sequence(children)
            | Expr::NonOrdered(children)
            | Expr::Choice(children)
            | Expr::LongestChoice(children)
            | Expr::UniqueLongestChoice(children)
            | Expr::PredictiveChoice {
                alternatives: children,
                ..
            } => scan.children(children),
            Expr::Capture(_, child)
            | Expr::MetadataCapture(_, child)
            | Expr::TextValue(child)
            | Expr::CaptureBoundary(_, child)
            | Expr::InputCaptureBoundary(_, child)
            | Expr::ValueBoundary(child)
            | Expr::Optional(child)
            | Expr::JavaOptional(child)
            | Expr::Repeat { child, .. }
            | Expr::JavaRepeat { child, .. }
            | Expr::Lookahead { child, .. }
            | Expr::JavaNot(child)
            | Expr::RuleEffects { child, .. }
            | Expr::CaptureEquality { child, .. }
            | Expr::NamePredicate { child, .. }
            | Expr::SemanticPredicate { child, .. }
            | Expr::NameResolutionScope { child, .. }
            | Expr::SemanticPredicateScope { child, .. }
            | Expr::Recovery { child, .. }
            | Expr::TriviaScope { child, .. }
            | Expr::LexicalTriviaScope { child, .. }
            | Expr::LexicalContextScope { child, .. }
            | Expr::IndentationScope(child)
            | Expr::Commit { child, .. }
            | Expr::Label { child, .. } => Some(child.as_ref()),
            // Both operands in the same iterative scan: a fresh recursive scan of the
            // alternative never terminated on a rule cycle through it (#720).
            Expr::CatchLabels {
                child,
                alternative: other,
                ..
            }
            | Expr::JavaTerminatedRepeat {
                child,
                terminator: other,
                ..
            } => {
                scan.defer(std::slice::from_ref(other.as_ref()));
                Some(child.as_ref())
            }
            _ => None,
        };
    }
    false
}

#[cfg(test)]
mod pure_success_memo_tests {
    use super::*;

    fn context(input: &str, expression: Expr) -> ParseContext<'_> {
        let mut context = ParseContext::with_options(
            input,
            ParseOptions::with_memoization(Memoization::SafeFailures)
                .with_diagnostics(Diagnostics::Detailed),
        );
        context.rules = share_grammar(vec![Rule {
            name: "pure",
            expression,
        }]);
        context.memo_safe_rules = memo_safe_rules(&context.rules);
        context.success_memo_safe_rules = memo_success_safe_rules(&context.rules);
        context
    }

    fn warm(context: &mut ParseContext<'_>) {
        let checkpoint = context.checkpoint();
        assert!(context.rule(0, 0).is_some());
        context.restore(checkpoint);
    }

    #[test]
    fn successful_memo_replays_only_local_diagnostics_and_independent_edges() {
        let mut context = context(
            "😀?",
            Expr::choice([
                Expr::literal("😀").then(Expr::literal("!")),
                Expr::literal("😀").capture_value().capture("x"),
            ]),
        );
        context.fail_at(5, "earlier unrelated sibling");
        warm(&mut context);
        context.farthest = 0;
        context.expected.clear();
        let root = context.rule(0, 0).unwrap();
        assert_eq!(context.memoized_success_hits(), 1);
        assert_eq!(context.failure().offset, 1);
        assert_eq!(context.failure().expected, ["!"]);
        assert_eq!(context.captured("x"), Some("😀"));
        context.nodes[root].children.clear();
        context.nodes[root].captures.clear();
        context.position = 0;
        context.matched_position = 0;
        let root = context.rule(0, 0).unwrap();
        assert_eq!(context.memoized_success_hits(), 2);
        assert_eq!(context.nodes[root].children.len(), 1);
        assert_eq!(context.nodes[root].captures.len(), 1);
        assert_eq!(context.capture_spans("x").len(), 2);
    }

    #[test]
    fn success_memo_never_shortcuts_a_different_expression_budget_or_sticky_failure() {
        let mut context = context("x", Expr::literal("x").capture_value());
        warm(&mut context);
        assert!(context.success_memo.retained_bytes > 0);
        context.expression_depth = 1024;
        assert!(context.rule(0, 0).is_none());
        assert_eq!(context.memoized_success_hits(), 0);
        assert_eq!(
            context.failure().expected,
            ["expression nesting below 1024"]
        );
        context.expression_depth = 0;
        assert!(context.rule(0, 0).is_none());
        assert_eq!(context.memoized_success_hits(), 0);
    }

    #[test]
    fn single_snapshot_budget_is_a_safe_miss() {
        let expression = Expr::Sequence((0..30000).map(|_| Expr::Empty.capture_value()).collect());
        let mut context = context("", expression);
        warm(&mut context);
        assert_eq!(context.success_memo.retained_bytes, 0);
        assert!(context.rule(0, 0).is_some());
        assert_eq!(context.memoized_success_hits(), 0);
        assert_eq!(context.nodes.len(), 30001);
        assert!(context.resource_failure.is_none());
    }

    #[test]
    fn aggregate_budget_eviction_and_replacement_return_accounted_bytes() {
        let mut context = context("a", Expr::literal("a"));
        warm(&mut context);
        let key = FailureMemoKey::new(0, 0, 0, false);
        let entry = context.success_memo.get(0, &key).unwrap().clone();
        let bytes = entry.bytes;
        let mut memo = SuccessMemoBuckets::with_window(Some(1024));
        memo.max_bytes = bytes;
        memo.insert(0, key, entry.clone());
        assert_eq!(memo.retained_bytes, bytes);
        memo.insert(0, key, entry.clone());
        assert_eq!(memo.retained_bytes, bytes);
        let other = FailureMemoKey::new(1, 0, 0, false);
        memo.insert(0, other, entry.clone());
        assert!(memo.get(0, &other).is_none());
        assert_eq!(memo.retained_bytes, bytes);
        memo.observe_cursor(4000);
        assert_eq!(memo.retained_bytes, 0);
        assert!(memo.probe(0, &key).is_none());
        memo.insert(0, key, entry);
        assert_eq!(memo.retained_bytes, bytes);
        assert!(memo.probe(0, &key).is_some());
    }

    #[test]
    fn aggregate_budget_parse_falls_back_without_a_resource_failure() {
        let mut context = context("a", Expr::literal("a"));
        context.success_memo.max_bytes = 0;
        warm(&mut context);
        assert!(context.rule(0, 0).is_some());
        assert_eq!(context.memoized_success_hits(), 0);
        assert!(context.resource_failure.is_none());
    }

    #[test]
    fn classic_structural_metadata_is_budgeted_and_eviction_releases_it() {
        let mut context = context("ab", Expr::literal("a").then(Expr::literal("b")));
        context.token_mode = Some(token::ParseMode::default());
        let key = FailureMemoKey::new(0, 0, 0, false)
            .with_match_policy(MatchCursorPolicy {
                reset: false,
                non_ordered: false,
            })
            .with_token_mode(context.token_mode);
        let checkpoint = context.checkpoint();
        assert!(context.rule(0, 0).is_some());
        let token_bytes = token::MemoTokens::measure(&context.tokens, 0, context.nodes.len())
            .expect("pure structural tokens");
        assert!(token_bytes > 0);
        let bytes = context.success_memo.get(0, &key).unwrap().bytes;
        assert!(bytes > token_bytes);
        context.restore(checkpoint);

        context.success_memo = SuccessMemoBuckets::with_window(Some(1024));
        // The node-only payload would fit; including structural tokens must miss.
        context.success_memo.max_bytes = bytes - token_bytes;
        warm(&mut context);
        assert_eq!(context.success_memo.retained_bytes, 0);
        warm(&mut context);
        assert_eq!(context.memoized_success_hits(), 0);
        assert!(context.resource_failure.is_none());

        context.success_memo.max_bytes = bytes;
        warm(&mut context);
        assert_eq!(context.success_memo.retained_bytes, bytes);
        warm(&mut context);
        assert_eq!(context.memoized_success_hits(), 1);
        context.success_memo.observe_cursor(4000);
        assert_eq!(context.success_memo.retained_bytes, 0);
        warm(&mut context);
        assert_eq!(context.success_memo.retained_bytes, bytes);
    }

    #[test]
    fn traced_calls_keep_observations_without_success_hits_while_classic_can_replay() {
        for classic in [false, true] {
            for traced in [false, true] {
                let mut context = context("a", Expr::literal("a"));
                if classic {
                    context.token_mode = Some(token::ParseMode::default());
                }
                if traced {
                    context.token_trace = Some(token_trace::Trace::new(
                        token_trace::Limits::default(),
                        false,
                    ));
                }
                warm(&mut context);
                let root = context.rule(0, 0).unwrap();
                assert_eq!(context.memoized_success_hits(), usize::from(!traced));
                assert_eq!(context.nodes[root].span, Span { start: 0, end: 1 });
                if traced {
                    assert_eq!(context.token_trace().unwrap().unwrap().len(), 1);
                }
            }
        }
    }

    #[test]
    fn effectful_parent_reexecutes_while_its_pure_child_can_hit() {
        let grammar = share_grammar(vec![
            Rule {
                name: "root",
                expression: Expr::choice([
                    Expr::Rule(1).then(Expr::literal("!")),
                    Expr::Rule(1).then(Expr::literal("?")),
                ]),
            },
            Rule {
                name: "declaration",
                expression: Expr::Rule(2).capture("name").rule_effects(RuleEffects {
                    declares: Some(Declaration {
                        symbol_capture: "name",
                        description: None,
                    }),
                    ..RuleEffects::default()
                }),
            },
            Rule {
                name: "pure",
                expression: Expr::literal("a"),
            },
        ]);
        let mut observations = Vec::new();
        for memo in [Memoization::Off, Memoization::SafeFailures] {
            let mut context =
                ParseContext::with_options("a?", ParseOptions::with_memoization(memo));
            context.rules = Arc::clone(&grammar);
            context.memo_safe_rules = memo_safe_rules(&grammar);
            let matched = context.parse(&Expr::Rule(0)).unwrap();
            assert_eq!(context.position(), 2);
            assert!(context.scopes.is_declared("a"));
            if memo == Memoization::SafeFailures {
                assert_eq!(context.memoized_success_hits(), 1);
                assert!(context.success_memo.first.keys().all(|key| key.rule == 2));
            }
            observations.push((
                context
                    .tree(matched.root_node().unwrap())
                    .unwrap()
                    .nodes
                    .len(),
                format!("{:?}", context.scopes),
                context.failure(),
            ));
        }
        assert_eq!(observations[0], observations[1]);
    }

    #[test]
    fn stronger_success_proof_taints_effectful_rules_and_all_ancestors() {
        let expressions = vec![
            Expr::Rule(1),
            Expr::Rule(2).rule_effects(RuleEffects::default()),
            Expr::literal("x").capture("value"),
            Expr::Rule(4),
            Expr::Custom(|c| Err(c.failure())),
            Expr::literal("x").capture_owned("owned"),
            Expr::literal("x").recover(RecoveryMode::Skip, ["!"], "bad"),
            Expr::Rule(8),
            Expr::Backreference("value"),
        ];
        let rules = expressions
            .into_iter()
            .map(|expression| Rule {
                name: "rule",
                expression,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            memo_safe_rules(&rules),
            [true, true, true, false, false, false, false, false, false]
        );
        assert_eq!(
            memo_success_safe_rules(&rules),
            [false, false, true, false, false, false, false, false, false]
        );
    }
}

#[cfg(test)]
mod classic_mode_scan_tests {
    use super::*;

    fn rule(name: &'static str, expression: Expr) -> Rule {
        Rule { name, expression }
    }

    fn label_z() -> Expr {
        Expr::literal("Z").label("L")
    }

    fn on_standard_stack(operation: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(operation)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn rule_cycles_through_catch_operands_terminate() {
        on_standard_stack(|| {
            // The #720 report: the alternative re-enters the rule, and so does the body.
            for rules in [
                vec![rule("R0", label_z().catch_labels(Expr::Rule(0), ["L"]))],
                vec![rule(
                    "R0",
                    label_z().catch_labels(Expr::literal("a").then(Expr::Rule(0)), ["L"]),
                )],
                vec![rule(
                    "R0",
                    Expr::choice([Expr::Rule(0), label_z()]).catch_labels(Expr::Rule(0), ["L"]),
                )],
                vec![
                    rule("R0", label_z().catch_labels(Expr::Rule(1), ["L"])),
                    rule(
                        "R1",
                        Expr::Rule(0)
                            .commit_with("c")
                            .catch_labels(Expr::Rule(0).label("M"), ["M"]),
                    ),
                ],
            ] {
                assert!(!requires_classic_mode(&Expr::Rule(0), &rules));
            }
        });
    }

    #[test]
    fn classic_constructs_only_in_one_catch_operand_are_detected() {
        let classic = || Expr::literal("a").match_only();
        for rules in [
            // Only in the alternative, behind a cycle through the alternative.
            vec![
                rule("R0", label_z().catch_labels(Expr::Rule(1), ["L"])),
                rule(
                    "R1",
                    Expr::choice([Expr::literal("b").then(Expr::Rule(0)), classic()]),
                ),
            ],
            // Only in the body, after a cycle through the body.
            vec![rule(
                "R0",
                Expr::choice([Expr::literal("b").then(Expr::Rule(0)), classic()])
                    .catch_labels(Expr::literal("z"), ["L"]),
            )],
            // In a nested CATCH's alternative, inside COMMIT and LABEL.
            vec![rule(
                "R0",
                label_z().catch_labels(
                    label_z()
                        .catch_labels(classic().label("M"), ["L"])
                        .commit_with("c"),
                    ["L"],
                ),
            )],
            // Owned capture in the alternative of a rule reached from the alternative.
            vec![
                rule("R0", label_z().catch_labels(Expr::Rule(1), ["L"])),
                rule("R1", Expr::literal("a").capture_owned("c")),
            ],
        ] {
            assert!(requires_classic_mode(&Expr::Rule(0), &rules));
        }
    }

    #[test]
    fn a_deep_rule_chain_through_alternatives_is_scanned_iteratively() {
        on_standard_stack(|| {
            // R_i ::= CATCH(LABEL(L, 'Z'), 'a' R_{i+1}, L); the last rule is Classic. A fresh
            // recursive scan per alternative overflowed this stack long before the end (#720).
            const RULES: usize = 20_000;
            let mut rules: Vec<Rule> = (0..RULES - 1)
                .map(|index| {
                    rule(
                        "R",
                        label_z()
                            .catch_labels(Expr::literal("a").then(Expr::Rule(index + 1)), ["L"]),
                    )
                })
                .collect();
            rules.push(rule("Last", Expr::literal("a").match_only()));
            assert!(requires_classic_mode(&Expr::Rule(0), &rules));
            rules.pop();
            rules.push(rule("Last", Expr::literal("Z")));
            assert!(!requires_classic_mode(&Expr::Rule(0), &rules));
        });
    }
}

#[test]
fn number_internal_failure_recording_order_matches_java() {
    // Public ParseError.expected remains sorted; check the retained order before presentation.
    // The same Java oracle drives the public API and generated-host tests.
    for row in include_str!("../../../conformance/number-token/diagnostics.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let c: Vec<_> = row.split('\t').collect();
        let bytes = if c[1] == "~" {
            vec![]
        } else {
            (0..c[1].len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&c[1][i..i + 2], 16).unwrap())
                .collect()
        };
        let input = String::from_utf8(bytes).unwrap();
        let memo = if c[2] == "OFF" {
            Memoization::Off
        } else {
            Memoization::SafeFailures
        };
        for mode in [
            Diagnostics::Auto,
            Diagnostics::Detailed,
            Diagnostics::DetailedOnFailure,
        ] {
            let mut context = ParseContext::with_options(
                &input,
                ParseOptions::with_memoization(memo).with_diagnostics(mode),
            );
            if c[0] == "bare" {
                let _ = context.parse(&Expr::Number);
            } else {
                let _ = context.parse_grammar(rules(c[0]), 0, false);
            }
            let expected = if mode == Diagnostics::DetailedOnFailure {
                vec![]
            } else {
                c[7].split(',')
                    .map(|name| name.trim_matches('\''))
                    .collect()
            };
            assert_eq!(
                context
                    .expected
                    .iter()
                    .map(|&id| context.expected_names.name(id))
                    .collect::<Vec<_>>(),
                expected,
                "{row}/{mode:?}"
            );
        }
    }
    fn rules(shape: &str) -> Vec<Rule> {
        let number = Expr::Rule(1);
        let body = match shape {
            "number" | "bare" => number,
            "not" => number.not_ahead().then(Expr::literal("x")),
            "failure-memo" => {
                Expr::choice([number.clone().not_ahead().then(Expr::literal("x")), number])
            }
            "optional" => number.optional_java(),
            "choice" => Expr::choice([Expr::literal("x"), number]),
            "after-optional" => Expr::literal("x").optional_java().then(number),
            "tail" => number.then(Expr::literal("e").optional_java()),
            "memo" => number
                .clone()
                .ahead()
                .then(number.clone().ahead())
                .then(number.not_ahead()),
            _ => panic!("{shape}"),
        };
        vec![
            Rule {
                name: "Root",
                expression: body,
            },
            Rule {
                name: "Num",
                expression: Expr::Number,
            },
        ]
    }
}

#[test]
fn number_deferred_success_does_not_allocate_diagnostic_names() {
    for input in ["2", "2.", ".5", "+2.5E-3", "2e", "2e+"] {
        let mut context = ParseContext::with_options(
            input,
            ParseOptions::default().with_diagnostics(Diagnostics::DetailedOnFailure),
        );
        assert!(context.parse(&Expr::Number).is_ok());
        assert!(context.expected_names.first.is_none());
        assert_eq!(context.expected_names.remaining.capacity(), 0);
        assert_eq!(context.expected_names.ids.capacity(), 0);
        assert_eq!(context.expected.capacity(), 0);
        assert_eq!(context.diagnostic_frames.capacity(), 0);
    }
}

#[cfg(test)]
mod analysis_walk_tests {
    use super::*;

    fn custom(_context: &mut ParseContext<'_>) -> ParseResult {
        unreachable!("never parsed")
    }

    /// Children, single children and pairs. The references name no rule of the grammars
    /// below, so only `leaf` decides the verdict.
    fn mixed(levels: usize, leaf: Expr) -> Expr {
        let mut expression = leaf;
        for level in 0..levels {
            let reference = Expr::Rule(10_000 + level);
            expression = match level % 4 {
                0 => Expr::choice([expression, reference]),
                1 => Expr::sequence([Expr::literal("x"), expression, reference]),
                2 => expression.optional(),
                _ => reference.catch_labels(expression, ["label"]),
            };
        }
        expression
    }

    /// Verdict, visited expressions, recorded references and whether the last visit was
    /// the custom leaf.
    fn walk(expression: &Expr, budget: usize) -> (bool, Vec<*const Expr>, Vec<usize>, bool) {
        let mut visited = Vec::new();
        let mut references = Vec::new();
        let mut last_custom = false;
        let holds = all_expressions_within(
            expression,
            &mut |expression| {
                visited.push(expression as *const Expr);
                last_custom = matches!(expression, Expr::Custom(_));
                memo_safety_visit(expression, &mut references, false)
            },
            budget,
        );
        (holds, visited, references, last_custom)
    }

    #[test]
    fn heap_walk_visits_like_the_recursive_walk_and_stops_at_the_same_failure() {
        for (leaf, holds) in [(Expr::literal("a"), true), (Expr::Custom(custom), false)] {
            let expression = mixed(40, leaf);
            let recursive = walk(&expression, usize::MAX);
            assert_eq!(recursive.0, holds);
            // A failure stops the walk at the custom leaf, before the references after it.
            assert_eq!(recursive.3, !holds);
            // No reference on the optional levels; the pairs visit theirs before descending.
            assert_eq!(recursive.2.len(), if holds { 30 } else { 10 });
            for budget in [0, 1, 7, 39] {
                assert_eq!(walk(&expression, budget), recursive, "budget {budget}");
            }
        }
    }

    #[test]
    fn analyses_stay_exact_below_the_recursion_budget() {
        let deep = |leaf| Rule {
            name: "deep",
            expression: mixed(3 * ANALYSIS_RECURSION, leaf),
        };
        let unsafe_leaf = Rule {
            name: "leaf",
            expression: Expr::Custom(custom),
        };
        let plain = vec![deep(Expr::literal("a"))];
        let custom_leaf = vec![deep(Expr::Custom(custom))];
        assert!(grammar_allows_deferred_diagnostics(&plain));
        assert!(!grammar_allows_deferred_diagnostics(&custom_leaf));
        // Rule 0 references rule 1 only at the bottom of the deep body.
        let mut referencing = vec![deep(Expr::Rule(1)), unsafe_leaf];
        assert_eq!(memo_safe_rules(&referencing), [false, false]);
        referencing[1].expression = Expr::literal("a");
        assert_eq!(memo_safe_rules(&referencing), [true, true]);
    }
}
