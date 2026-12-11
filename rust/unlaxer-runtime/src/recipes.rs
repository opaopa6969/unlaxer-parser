//! Rust recipes for Java's single-character public parsers (#849).
//!
//! Each function returns an [`Expr::character`] with the exact character set of the Java
//! class named in its documentation, not a Unicode generalization of a POSIX name. Like Java's
//! `SingleCharacterParser`, a set over `char` rejects a supplementary code point (and an
//! inverted leaf therefore accepts it); `WildCardCharacterParser`, `WildCardStringParser` and
//! the `SingleStringParser` recipes compare one code point. The leaf is a Classic terminal:
//! it inherits the token kind and inversion, and reads the matched cursor for match-only and
//! virtual kinds (see `docs/classic-token-propagation.md`). A Java
//! `MappedSingleCharacterParser(doInvert, set)` or `newWithout(...)` is ported as an
//! [`Expr::character`] whose predicate is that set; the shared corpus
//! `conformance/character-recipes/cases.tsv` checks these recipes against the Java classes.
use super::Expr;

fn bmp_ascii(c: char, set: impl Fn(u8) -> bool) -> bool {
    c.is_ascii() && set(c as u8)
}

macro_rules! recipe {
    ($(#[$doc:meta])* $name:ident, $label:literal, |$c:ident| $body:expr) => {
        $(#[$doc])*
        pub fn $name() -> Expr {
            fn predicate($c: char) -> bool {
                $body
            }
            Expr::character($label, predicate)
        }
    };
}

/// `org.unlaxer.parser.posix` recipes.
pub mod posix {
    use super::{bmp_ascii, Expr};

    recipe!(
        /// `AlphabetParser`: ASCII letters.
        alphabet,
        "AlphabetParser",
        |c| c.is_ascii_alphabetic()
    );
    recipe!(
        /// `AlphabetNumericParser`: ASCII letters and digits.
        alphabet_numeric,
        "AlphabetNumericParser",
        |c| c.is_ascii_alphanumeric()
    );
    recipe!(
        /// `AlphabetNumericUnderScoreParser`: ASCII letters, digits and `_`.
        alphabet_numeric_underscore,
        "AlphabetNumericUnderScoreParser",
        |c| c.is_ascii_alphanumeric() || c == '_'
    );
    recipe!(
        /// `AlphabetUnderScoreParser`: ASCII letters and `_`.
        alphabet_underscore,
        "AlphabetUnderScoreParser",
        |c| c.is_ascii_alphabetic() || c == '_'
    );
    recipe!(
        /// `AsciiParser`: code points 0 to 127.
        ascii,
        "AsciiParser",
        |c| c.is_ascii()
    );
    recipe!(
        /// `BlankParser`: space and tab.
        blank,
        "BlankParser",
        |c| c == ' ' || c == '\t'
    );
    recipe!(
        /// `ColonParser`.
        colon,
        "ColonParser",
        |c| c == ':'
    );
    recipe!(
        /// `CommaParser`.
        comma,
        "CommaParser",
        |c| c == ','
    );
    recipe!(
        /// `ControlParser`: code points 0 to 31 and 127.
        control,
        "ControlParser",
        |c| bmp_ascii(c, |b| b < 32 || b == 127)
    );
    recipe!(
        /// `DigitParser`: ASCII digits.
        digit,
        "DigitParser",
        |c| c.is_ascii_digit()
    );
    recipe!(
        /// `DotParser`.
        dot,
        "DotParser",
        |c| c == '.'
    );
    recipe!(
        /// `GraphParser`: code points 33 to 126.
        graph,
        "GraphParser",
        |c| bmp_ascii(c, |b| (33..=126).contains(&b))
    );
    recipe!(
        /// `HashParser`.
        hash,
        "HashParser",
        |c| c == '#'
    );
    recipe!(
        /// `LowerParser`: ASCII lowercase letters.
        lower,
        "LowerParser",
        |c| c.is_ascii_lowercase()
    );
    recipe!(
        /// `PrintParser`: code points 32 to 126.
        print,
        "PrintParser",
        |c| bmp_ascii(c, |b| (32..=126).contains(&b))
    );
    recipe!(
        /// `PunctuationParser`: `` !"#$%&'()*+,\-./:;<=>?@[]^_`{|}~ ``, including the backslash
        /// that its Java string literal `\\-` contains.
        punctuation,
        "PunctuationParser",
        |c| "!\"#$%&'()*+,\\-./:;<=>?@[]^_`{|}~".contains(c)
    );
    recipe!(
        /// `SemiColonParser`.
        semicolon,
        "SemiColonParser",
        |c| c == ';'
    );
    recipe!(
        /// `SpaceParser`: code points 32 and 9 to 13.
        space,
        "SpaceParser",
        |c| bmp_ascii(c, |b| b == 32 || (9..=13).contains(&b))
    );
    recipe!(
        /// `UpperParser`: ASCII uppercase letters.
        upper,
        "UpperParser",
        |c| c.is_ascii_uppercase()
    );
    recipe!(
        /// `posix.WordParser`: ASCII letters, digits and `_`.
        word,
        "WordParser",
        |c| c.is_ascii_alphanumeric() || c == '_'
    );
    recipe!(
        /// `XDigitParser`: ASCII hexadecimal digits.
        xdigit,
        "XDigitParser",
        |c| c.is_ascii_hexdigit()
    );
}

/// `org.unlaxer.parser.ascii` recipes.
pub mod ascii {
    use super::Expr;

    recipe!(
        /// `BackSlashParser`.
        backslash,
        "BackSlashParser",
        |c| c == '\\'
    );
    recipe!(
        /// `DivisionParser`.
        division,
        "DivisionParser",
        |c| c == '/'
    );
    recipe!(
        /// `DoubleQuoteParser`.
        double_quote,
        "DoubleQuoteParser",
        |c| c == '"'
    );
    recipe!(
        /// `EqualParser`.
        equal,
        "EqualParser",
        |c| c == '='
    );
    recipe!(
        /// `GreaterThanParser`.
        greater_than,
        "GreaterThanParser",
        |c| c == '>'
    );
    recipe!(
        /// `LeftParenthesisParser`.
        left_parenthesis,
        "LeftParenthesisParser",
        |c| c == '('
    );
    recipe!(
        /// `LessThanParser`.
        less_than,
        "LessThanParser",
        |c| c == '<'
    );
    recipe!(
        /// `MinusParser`.
        minus,
        "MinusParser",
        |c| c == '-'
    );
    recipe!(
        /// `PlusParser`.
        plus,
        "PlusParser",
        |c| c == '+'
    );
    recipe!(
        /// `PointParser`.
        point,
        "PointParser",
        |c| c == '.'
    );
    recipe!(
        /// `RightParenthesisParser`.
        right_parenthesis,
        "RightParenthesisParser",
        |c| c == ')'
    );
    recipe!(
        /// `SlashParser`.
        slash,
        "SlashParser",
        |c| c == '/'
    );
}

/// `org.unlaxer.parser.elementary` single-character recipes.
pub mod elementary {
    use super::Expr;

    recipe!(
        /// `EParser`: `e` or `E`.
        e,
        "EParser",
        |c| c == 'e' || c == 'E'
    );
    recipe!(
        /// `MultipleParser`: `*`.
        multiple,
        "MultipleParser",
        |c| c == '*'
    );
    recipe!(
        /// `SignParser`: `+` or `-`.
        sign,
        "SignParser",
        |c| c == '+' || c == '-'
    );
    recipe!(
        /// `SingleQuoteParser`.
        single_quote,
        "SingleQuoteParser",
        |c| c == '\''
    );
    recipe!(
        /// `WildCardCharacterParser`: any code point.
        wild_card_character,
        "WildCardCharacterParser",
        |_c| true
    );
    recipe!(
        /// `WildCardStringParser`: any code point.
        wild_card_string,
        "WildCardStringParser",
        |_c| true
    );
}

/// Java's composite lexical, delimiter and wrapper parsers as Classic expressions (#849).
///
/// Java extracts parts of these tokens by parser identity (`ParenthesesParser.getParenthesesed`,
/// `NamedParenthesesParser.getInnerParserParsed`, `QuotedParser.contents`); the Rust recipes
/// capture the part under an explicit name instead ([`INNER`], [`CONTENTS`]).
pub mod composite {
    use super::{ascii, elementary, posix, Expr};

    /// Capture name of the parenthesized part of [`parentheses`] and [`named_parentheses`].
    pub const INNER: &str = "inner";
    /// Capture name of the quoted contents of [`quoted`].
    pub const CONTENTS: &str = "contents";

    /// `EscapeInQuotedParser`: a backslash and any one code point, not decoded.
    pub fn escape_in_quoted() -> Expr {
        Expr::sequence([ascii::backslash(), elementary::wild_card_string()])
    }

    /// `SpaceDelimitor`: zero or more `SpaceParser` code points (32 and 9 to 13).
    pub fn space_delimitor() -> Expr {
        posix::space().repeat_java(0, None)
    }

    fn delimited(delimitor: impl Fn() -> Expr, children: impl IntoIterator<Item = Expr>) -> Expr {
        let mut elements = vec![delimitor()];
        for child in children {
            elements.push(child);
            elements.push(delimitor());
        }
        Expr::sequence(elements)
    }

    /// `WhiteSpaceDelimitedChain` / `WhiteSpaceDelimitedLazyChain`: a [`space_delimitor`]
    /// before, between and after the children.
    pub fn white_space_delimited(children: impl IntoIterator<Item = Expr>) -> Expr {
        delimited(space_delimitor, children)
    }

    /// `ParenthesesParser(inner)`: `(` inner `)` delimited by spaces; inner is captured as [`INNER`].
    pub fn parentheses(inner: Expr) -> Expr {
        white_space_delimited([
            ascii::left_parenthesis(),
            inner.capture(INNER),
            ascii::right_parenthesis(),
        ])
    }

    /// `NamedParenthesesParser`: name `(` inner `)` delimited by spaces; inner is captured as [`INNER`].
    pub fn named_parentheses(name: Expr, inner: Expr) -> Expr {
        white_space_delimited([
            name,
            ascii::left_parenthesis(),
            inner.capture(INNER),
            ascii::right_parenthesis(),
        ])
    }

    /// `QuotedParser.QuotedContentsParser(quote)`: escapes or any code point but `quote`.
    pub fn quoted_contents(quote: fn() -> Expr) -> Expr {
        Expr::choice([escape_in_quoted(), quote().invert_match()]).repeat_java(0, None)
    }

    /// `QuotedParser(quote)`: the quote, [`quoted_contents`] captured as [`CONTENTS`], the quote.
    /// Each quote is in a Java `ParserWrapper`, which parses it as `Consumed` without inversion.
    pub fn quoted(quote: fn() -> Expr) -> Expr {
        let delimiter = || quote().stop_consume().stop_invert();
        Expr::sequence([
            delimiter(),
            quoted_contents(quote).capture(CONTENTS),
            delimiter(),
        ])
    }

    /// `DoubleQuotedParser`.
    pub fn double_quoted() -> Expr {
        quoted(ascii::double_quote)
    }

    /// `SingleQuotedParser`.
    pub fn single_quoted() -> Expr {
        quoted(elementary::single_quote)
    }

    fn digits() -> Expr {
        posix::digit().repeat_java(1, None)
    }

    /// `ExponentParser`: `e`/`E`, an optional sign, digits.
    pub fn exponent() -> Expr {
        Expr::sequence([
            elementary::e(),
            elementary::sign().optional_java(),
            digits(),
        ])
    }

    /// `elementary.NumberParser`: optional sign, `12.3` | `12.` | `12` | `.3`, optional exponent.
    pub fn number() -> Expr {
        Expr::sequence([
            elementary::sign().optional_java(),
            Expr::choice([
                Expr::sequence([digits(), ascii::point(), digits()]),
                Expr::sequence([digits(), ascii::point()]),
                Expr::sequence([digits()]),
                Expr::sequence([ascii::point(), digits()]),
            ]),
            exponent().optional_java(),
        ])
    }

    /// `clang.IdentifierParser`: a letter or `_`, then letters, digits or `_`.
    pub fn identifier() -> Expr {
        Expr::sequence([
            posix::alphabet_underscore(),
            posix::alphabet_numeric_underscore().repeat_java(0, None),
        ])
    }

    /// `BlockComment`: `/*`, any code points up to a match-only `*/`, `*/`.
    pub fn block_comment() -> Expr {
        Expr::sequence([
            Expr::Literal("/*"),
            elementary::wild_card_string().repeat_java_until(
                Expr::Literal("*/").match_only(),
                0,
                None,
            ),
            Expr::Literal("*/"),
        ])
    }

    /// `LineTerminatorParser`: CRLF, CR, LF or the end of the source.
    pub fn line_terminator() -> Expr {
        Expr::choice([
            Expr::Literal("\r\n"),
            Expr::Literal("\r"),
            Expr::Literal("\n"),
            Expr::Eof,
        ])
    }

    /// `CPPComment`: `//` and any code points up to a match-only [`line_terminator`].
    pub fn cpp_comment() -> Expr {
        Expr::sequence([
            Expr::Literal("//"),
            elementary::wild_card_string().repeat_java_until(
                line_terminator().match_only(),
                0,
                None,
            ),
        ])
    }

    /// `CStyleDelimitor`: zero or more block comments, line comments or space delimitors.
    pub fn cstyle_delimitor() -> Expr {
        Expr::choice([block_comment(), cpp_comment(), space_delimitor()]).repeat_java(0, None)
    }

    /// `CStyleDelimitedLazyChain`: a [`cstyle_delimitor`] before, between and after the children.
    pub fn cstyle_delimited(children: impl IntoIterator<Item = Expr>) -> Expr {
        delimited(cstyle_delimitor, children)
    }

    /// `WildCardInterleaveParser`: zero or more of the parsers or any one code point.
    pub fn wild_card_interleave(parsers: impl IntoIterator<Item = Expr>) -> Expr {
        let mut alternatives: Vec<Expr> = parsers.into_iter().collect();
        alternatives.push(elementary::wild_card_character());
        Expr::choice(alternatives).repeat_java(0, None)
    }
}
