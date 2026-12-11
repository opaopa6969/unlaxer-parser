//! Historical replay and word transforms (#852): the Rust counterpart of Java's
//! `MatchedTokenParser` and of `Slicer` / `WordParser.slice` / `WordParser.effect`.
//!
//! Java finds the tokens that one parser matched by scanning the open transactions with a
//! predicate. Rust names them instead: wrap the parser in [`crate::Expr::capture_owned`], whose
//! history is transactional, and replay it with [`ParseContext::parse_matched_token`]. The
//! lifetime Java gets from its transactions is spelled out too: [`crate::Expr::capture_scope`]
//! drops the tokens recorded inside it, and [`ParseContext::with_token_frame`] marks a nested
//! sequence, whose own tokens are tried before those of the sequences around it.
use super::{token::TokenSource, Expr, ParseContext, ParseError, ParseResult};
use std::{fmt, ops::Range};

const FRAME_PREFIX: &str = "\u{0}unlaxer.token-frame:";
/// The binding that carries one projected word to [`Expr::Replay`].
pub(crate) const MATCHED_WORD: &str = "\u{0}unlaxer.matched-word";

/// A code point slice of a word, as Java's `Slicer`: negative bounds count from the end, and a
/// negative step walks the range backwards. Unlike a Python slice, a bound is not clamped to
/// the word: reading outside it is an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slicer {
    word: Vec<char>,
    begin: i64,
    end: i64,
    step: i64,
}

/// A slice that reads outside the word, or a malformed `begin:end:step` text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SliceError {
    OutOfRange { begin: i64, end: i64, len: usize },
    InvalidNumber(String),
}

impl fmt::Display for SliceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange { begin, end, len } => write!(
                formatter,
                "slice {begin}..{end} is outside a word of {len} code points"
            ),
            Self::InvalidNumber(text) => write!(formatter, "slice bound is not a number: {text:?}"),
        }
    }
}

impl std::error::Error for SliceError {}

impl Slicer {
    /// The whole word.
    pub fn new(word: &str) -> Self {
        let word: Vec<char> = word.chars().collect();
        Self {
            end: word.len() as i64,
            word,
            begin: 0,
            step: 1,
        }
    }
    /// The number of code points.
    pub fn len(&self) -> usize {
        self.word.len()
    }
    pub fn is_empty(&self) -> bool {
        self.word.is_empty()
    }
    /// Inclusive start; a negative index counts from the end.
    pub fn begin(mut self, index: i32) -> Self {
        self.begin = self.bound(index);
        self
    }
    /// Exclusive end; a negative index counts from the end.
    pub fn end(mut self, index: i32) -> Self {
        self.end = self.bound(index);
        self
    }
    pub fn range(self, range: Range<i32>) -> Self {
        self.begin(range.start).end(range.end)
    }
    /// 1 keeps the range, 0 is empty, and a negative step starts from the last index.
    pub fn step(mut self, step: i32) -> Self {
        self.step = step.into();
        self
    }
    /// An empty range.
    pub fn invalidate(self) -> Self {
        self.range(0..0)
    }
    /// `begin:end:step`, each part optional, as in Python.
    pub fn pythonian(mut self, text: &str) -> Result<Self, SliceError> {
        let parts: Vec<&str> = text.splitn(3, ':').collect();
        let number = |index: usize| match parts.get(index) {
            None | Some(&"") => Ok(None),
            Some(part) => part
                .parse::<i32>()
                .map(Some)
                .map_err(|_| SliceError::InvalidNumber((*part).to_owned())),
        };
        if let Some(step) = number(2)? {
            self = self.step(step);
        }
        if let Some(end) = number(1)? {
            self = self.end(end);
        }
        if let Some(begin) = number(0)? {
            self = self.begin(begin);
        }
        Ok(self)
    }
    pub fn get(&self) -> Result<String, SliceError> {
        match self.step {
            0 => Ok(String::new()),
            1 => self
                .read(self.begin, self.end)
                .map(|word| word.iter().collect()),
            step => {
                let mut text = String::new();
                let mut index = if step < 0 { self.end - 1 } else { self.begin };
                while (step < 0 && index >= self.begin) || (step > 0 && index < self.end) {
                    text.extend(self.read(index, index + 1)?);
                    index += step;
                }
                Ok(text)
            }
        }
    }
    /// [`Self::get`], reversed by code points.
    pub fn reversed(&self) -> Result<String, SliceError> {
        Ok(self.get()?.chars().rev().collect())
    }

    fn bound(&self, index: i32) -> i64 {
        let index = i64::from(index);
        if index < 0 {
            index + self.word.len() as i64
        } else {
            index
        }
    }
    fn read(&self, begin: i64, end: i64) -> Result<&[char], SliceError> {
        usize::try_from(begin)
            .ok()
            .zip(usize::try_from(end).ok())
            .and_then(|(begin, end)| self.word.get(begin..end))
            .ok_or(SliceError::OutOfRange {
                begin,
                end,
                len: self.word.len(),
            })
    }
}

impl ParseContext<'_> {
    /// Java `MatchedTokenParser`: take the tokens recorded under `name` by
    /// [`Expr::capture_owned`], project each text with `project` (the identity, a [`Slicer`] or
    /// any other text function), and match the first projection that is found at the cursor, as
    /// a word and with the inherited Classic arguments. Fails without consuming input when no
    /// token is recorded or none matches.
    ///
    /// The tokens are tried in [`Self::matched_tokens`] order. A token without text is skipped;
    /// a token projected to an empty text matches zero width, or fails when inverted.
    pub fn parse_matched_token(
        &mut self,
        name: &str,
        project: impl Fn(&str) -> String,
    ) -> ParseResult {
        let mut last = None;
        for text in self.matched_tokens(name) {
            if text.is_empty() {
                continue;
            }
            let word = project(&text);
            match self.parse_word(word) {
                Ok(found) => return Ok(found),
                Err(error) if self.resource_failure.is_some() => return Err(error),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| {
            self.fail_at(self.mode_cursor(), &format!("matched token {name}"));
            self.failure()
        }))
    }

    /// The texts recorded under `name`: those of the innermost open [`Self::with_token_frame`]
    /// first, then those of each frame around it, and in the recorded order within a frame.
    pub fn matched_tokens(&self, name: &str) -> Vec<String> {
        let history = self.capture_sources(name);
        let marks: &[usize] = self
            .state::<Vec<usize>>(&frame_key(name))
            .map_or(&[], Vec::as_slice);
        let mut end = history.len();
        let mut texts = Vec::with_capacity(end);
        for start in marks.iter().rev().copied().chain([0]) {
            let start = start.min(end);
            texts.extend(
                history[start..end]
                    .iter()
                    .map(|source| self.source_text(source)),
            );
            end = start;
        }
        texts
    }

    /// Java's transaction of a nested sequence: while `operation` runs, the tokens it records
    /// under `name` come before the ones recorded around it. They join those on success and are
    /// rolled back on failure.
    pub fn with_token_frame<T>(
        &mut self,
        name: &str,
        operation: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.transaction(|context| {
            let key = frame_key(name);
            let outer = context.state::<Vec<usize>>(&key).cloned();
            let mut marks = outer.clone().unwrap_or_default();
            marks.push(context.capture_sources(name).len());
            context.set_state(key.clone(), marks);
            context.mark_memoization_state_changed();
            let result = operation(context)?;
            match outer {
                Some(outer) => context.set_state(key, outer),
                None => context.remove_state(&key),
            }
            context.mark_memoization_state_changed();
            Ok(result)
        })
    }

    fn source_text(&self, source: &TokenSource) -> String {
        match source {
            TokenSource::Input(span) => self.text(*span).unwrap_or_default().to_owned(),
            TokenSource::Projected { text, .. } => text.to_string(),
            TokenSource::Generated { text, .. } => text.clone(),
        }
    }

    /// Match a word made during the parse. `Expr::Literal` needs a `'static` word, so the word
    /// goes through a binding that only this call sees.
    fn parse_word(&mut self, word: String) -> ParseResult {
        let result = self.with_capture_scope(|context| {
            let anchor = context.position();
            let source = TokenSource::Generated { anchor, text: word };
            context.owned_captures.push(MATCHED_WORD, source);
            context.mark_memoization_state_changed();
            context.parse(&Expr::Replay(MATCHED_WORD))
        });
        self.mark_memoization_state_changed();
        result
    }
}

fn frame_key(name: &str) -> String {
    format!("{FRAME_PREFIX}{name}")
}
