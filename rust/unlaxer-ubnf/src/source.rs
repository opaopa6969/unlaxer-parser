//! Lossless source storage for package JSON's Java UTF-16 strings.
//!
//! This is separate from the runtime parser input. Unpaired surrogates are
//! explicit code points, never replacement characters or encoded sentinel text.
use std::borrow::Cow;
use std::ops::Range;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SourceText {
    Scalar(Box<str>),
    Units(Box<[u16]>),
}

/// Java's codePointAt returns unpaired surrogate units unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourcePoint {
    Scalar(char),
    Surrogate(u16),
}

impl SourcePoint {
    pub fn value(self) -> u32 {
        match self {
            Self::Scalar(c) => c as u32,
            Self::Surrogate(unit) => u32::from(unit),
        }
    }
    pub fn utf16_len(self) -> usize {
        match self {
            Self::Scalar(c) => c.len_utf16(),
            Self::Surrogate(_) => 1,
        }
    }
}

/// Coordinates in the original source; storage offsets are intentionally absent.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SourcePosition {
    pub codepoint: usize,
    pub utf16: usize,
    /// One-based line and CP column; CRLF is one line break.
    pub line: usize,
    pub column: usize,
}

impl From<String> for SourceText {
    fn from(value: String) -> Self {
        Self::Scalar(value.into_boxed_str())
    }
}
impl From<&str> for SourceText {
    fn from(value: &str) -> Self {
        Self::Scalar(value.into())
    }
}

impl PartialEq<str> for SourceText {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == Some(other)
    }
}

impl PartialEq<&str> for SourceText {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == Some(*other)
    }
}

impl SourceText {
    /// Preserve every unit. Well-formed inputs use ordinary UTF-8 storage.
    pub fn from_utf16(units: impl Into<Box<[u16]>>) -> Self {
        let units = units.into();
        match String::from_utf16(&units) {
            Ok(text) => text.into(),
            Err(_) => Self::Units(units),
        }
    }

    /// No lossy conversion: a non-scalar source has no str view.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(text) => Some(text),
            Self::Units(_) => None,
        }
    }

    pub fn into_string(self) -> Option<String> {
        match self {
            Self::Scalar(text) => Some(text.into()),
            Self::Units(_) => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.as_ref().len() == 0
    }

    /// Render text for the Java UTF-8 stream boundary.
    pub fn java_utf8_stream(&self) -> Cow<'_, str> {
        match self {
            Self::Scalar(text) => Cow::Borrowed(text),
            Self::Units(units) => Cow::Owned(
                char::decode_utf16(units.iter().copied())
                    .map(|point| point.unwrap_or('?'))
                    .collect(),
            ),
        }
    }

    pub fn utf16(&self) -> Vec<u16> {
        match self {
            Self::Scalar(text) => text.encode_utf16().collect(),
            Self::Units(units) => units.to_vec(),
        }
    }

    pub fn points(&self) -> SourcePoints<'_> {
        match self {
            Self::Scalar(text) => SourcePoints::Scalar(text.chars()),
            Self::Units(units) => SourcePoints::Units(units.iter()),
        }
    }

    /// Position at a CP boundary, including EOF. Never splits a valid pair.
    pub fn position(&self, codepoint: usize) -> Option<SourcePosition> {
        let mut position = SourcePosition {
            line: 1,
            column: 1,
            ..Default::default()
        };
        let mut cr = false;
        let mut points = self.points();
        for _ in 0..codepoint {
            let point = points.next()?;
            position.codepoint += 1;
            position.utf16 += point.utf16_len();
            match point {
                SourcePoint::Scalar('\r') => {
                    position.line += 1;
                    position.column = 1;
                }
                SourcePoint::Scalar('\n') if cr => {}
                SourcePoint::Scalar('\n') => {
                    position.line += 1;
                    position.column = 1;
                }
                _ => position.column += 1,
            }
            cr = point == SourcePoint::Scalar('\r');
        }
        Some(position)
    }

    /// Slice at CP boundaries, preserving unpaired units and original contents.
    pub fn slice(&self, range: Range<usize>) -> Option<Self> {
        if range.start > range.end {
            return None;
        }
        let start = self.position(range.start)?.utf16;
        let end = self.position(range.end)?.utf16;
        match self {
            Self::Units(units) => Some(Self::from_utf16(units[start..end].to_vec())),
            Self::Scalar(text) => {
                let start_byte = text
                    .char_indices()
                    .nth(range.start)
                    .map_or(text.len(), |(i, _)| i);
                let end_byte = text
                    .char_indices()
                    .nth(range.end)
                    .map_or(text.len(), |(i, _)| i);
                Some(Self::from(&text[start_byte..end_byte]))
            }
        }
    }
}

pub enum SourcePoints<'a> {
    Scalar(std::str::Chars<'a>),
    Units(std::slice::Iter<'a, u16>),
}

impl Iterator for SourcePoints<'_> {
    type Item = SourcePoint;
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Scalar(chars) => chars.next().map(SourcePoint::Scalar),
            Self::Units(units) => {
                let first = *units.next()?;
                if (0xd800..=0xdbff).contains(&first) {
                    if let Some(&second) = units.as_slice().first() {
                        if (0xdc00..=0xdfff).contains(&second) {
                            units.next();
                            let value =
                                0x10000 + ((u32::from(first) - 0xd800) << 10) + u32::from(second)
                                    - 0xdc00;
                            return Some(SourcePoint::Scalar(char::from_u32(value).unwrap()));
                        }
                    }
                }
                Some(match char::from_u32(u32::from(first)) {
                    Some(c) => SourcePoint::Scalar(c),
                    None => SourcePoint::Surrogate(first),
                })
            }
        }
    }
}

/// Borrowed source used by the frontend without copying scalar input.
#[derive(Clone, Copy)]
pub(crate) enum SourceRef<'a> {
    Scalar(&'a str),
    Units(&'a [u16]),
}

impl SourceText {
    pub(crate) fn as_ref(&self) -> SourceRef<'_> {
        match self {
            Self::Scalar(text) => SourceRef::Scalar(text),
            Self::Units(units) => SourceRef::Units(units),
        }
    }
}

impl<'a> SourceRef<'a> {
    pub(crate) fn points(self) -> SourcePoints<'a> {
        match self {
            Self::Scalar(text) => SourcePoints::Scalar(text.chars()),
            Self::Units(units) => SourcePoints::Units(units.iter()),
        }
    }

    pub(crate) fn len(self) -> usize {
        match self {
            Self::Scalar(text) => text.len(),
            Self::Units(units) => units.len(),
        }
    }

    pub(crate) fn width(self, point: char) -> usize {
        match self {
            Self::Scalar(_) => point.len_utf8(),
            Self::Units(_) => point.len_utf16(),
        }
    }

    pub(crate) fn starts_with_ascii(self, start: usize, prefix: &str) -> bool {
        match self {
            Self::Scalar(text) => text[start..].starts_with(prefix),
            Self::Units(units) => units
                .get(start..start + prefix.len())
                .is_some_and(|slice| slice.iter().copied().eq(prefix.bytes().map(u16::from))),
        }
    }

    pub(crate) fn scalar_slice(
        self,
        start: usize,
        end: usize,
    ) -> Option<std::borrow::Cow<'a, str>> {
        match self {
            Self::Scalar(text) => text.get(start..end).map(std::borrow::Cow::Borrowed),
            Self::Units(units) => String::from_utf16(units.get(start..end)?)
                .ok()
                .map(std::borrow::Cow::Owned),
        }
    }
}
