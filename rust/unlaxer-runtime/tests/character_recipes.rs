//! #849: `unlaxer_runtime::recipes` against `conformance/character-recipes/cases.tsv`, which
//! Java's `CharacterRecipeParityTest` measures with the single-character public parsers.
use unlaxer_runtime::recipes::{ascii, elementary, posix};
use unlaxer_runtime::{token::TokenKind, Expr, ParseContext};

fn recipe(name: &str) -> Expr {
    match name {
        "posix.alphabet" => posix::alphabet(),
        "posix.alphabet_numeric" => posix::alphabet_numeric(),
        "posix.alphabet_numeric_underscore" => posix::alphabet_numeric_underscore(),
        "posix.alphabet_underscore" => posix::alphabet_underscore(),
        "posix.ascii" => posix::ascii(),
        "posix.blank" => posix::blank(),
        "posix.colon" => posix::colon(),
        "posix.comma" => posix::comma(),
        "posix.control" => posix::control(),
        "posix.digit" => posix::digit(),
        "posix.dot" => posix::dot(),
        "posix.graph" => posix::graph(),
        "posix.hash" => posix::hash(),
        "posix.lower" => posix::lower(),
        "posix.print" => posix::print(),
        "posix.punctuation" => posix::punctuation(),
        "posix.semicolon" => posix::semicolon(),
        "posix.space" => posix::space(),
        "posix.upper" => posix::upper(),
        "posix.word" => posix::word(),
        "posix.xdigit" => posix::xdigit(),
        "ascii.backslash" => ascii::backslash(),
        "ascii.division" => ascii::division(),
        "ascii.double_quote" => ascii::double_quote(),
        "ascii.equal" => ascii::equal(),
        "ascii.greater_than" => ascii::greater_than(),
        "ascii.left_parenthesis" => ascii::left_parenthesis(),
        "ascii.less_than" => ascii::less_than(),
        "ascii.minus" => ascii::minus(),
        "ascii.plus" => ascii::plus(),
        "ascii.point" => ascii::point(),
        "ascii.right_parenthesis" => ascii::right_parenthesis(),
        "ascii.slash" => ascii::slash(),
        "elementary.e" => elementary::e(),
        "elementary.multiple" => elementary::multiple(),
        "elementary.sign" => elementary::sign(),
        "elementary.single_quote" => elementary::single_quote(),
        "elementary.wild_card_character" => elementary::wild_card_character(),
        "elementary.wild_card_string" => elementary::wild_card_string(),
        // Java MappedSingleCharacterParser("xy_"): an ASCII set.
        "mapped.xy" => Expr::character("xy", |c| matches!(c, 'x' | 'y' | '_')),
        // Its doInvert form: everything else, including every non-ASCII code point.
        "mapped.not_xy" => Expr::character("not xy", |c| !matches!(c, 'x' | 'y' | '_')),
        // PunctuationParser().newWithout("()").
        "mapped.punctuation_without_parentheses" => Expr::character("punctuation", |c| {
            c != '(' && c != ')' && "!\"#$%&'()*+,\\-./:;<=>?@[]^_`{|}~".contains(c)
        }),
        other => panic!("unknown recipe {other}"),
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next().unwrap() {
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            '\\' => out.push('\\'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            other => panic!("escape {other}"),
        }
    }
    out
}

#[test]
fn rust_recipes_match_the_java_table() {
    let kinds = [
        TokenKind::Consumed,
        TokenKind::MatchOnly,
        TokenKind::VirtualConsumed,
        TokenKind::VirtualMatchOnly,
    ];
    let mut rows = 0;
    for row in include_str!("../../../conformance/character-recipes/cases.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let expression = recipe(columns[0]);
        let input = unescape(columns[1]);
        let mut actual = vec![];
        for invert in [false, true] {
            for kind in kinds {
                let mut context = ParseContext::new(&input);
                actual.push(
                    match context.parse_with_token_mode(&expression, kind, invert) {
                        Ok(_) => format!("{}:{}", context.position(), context.matched_position()),
                        Err(_) => "x".to_owned(),
                    },
                );
            }
        }
        assert_eq!(actual, columns[2..], "{row}");
        rows += 1;
    }
    assert_eq!(rows, 42 * 40);
}

use unlaxer_runtime::recipes::composite;

fn composite_recipe(name: &str) -> Expr {
    let ab = || [Expr::Literal("a"), Expr::Literal("b")];
    match name {
        "escape_in_quoted" => composite::escape_in_quoted(),
        "parentheses" => composite::parentheses(posix::digit().repeat_java(1, None)),
        "named_parentheses" => composite::named_parentheses(
            composite::identifier(),
            posix::digit().repeat_java(1, None),
        ),
        "double_quoted" => composite::double_quoted(),
        "single_quoted" => composite::single_quoted(),
        "quoted_contents" => composite::quoted_contents(ascii::double_quote),
        "number" => composite::number(),
        "exponent" => composite::exponent(),
        "identifier" => composite::identifier(),
        "space_delimitor" => composite::space_delimitor(),
        "white_space_delimited_chain" | "white_space_delimited_lazy_chain" => {
            composite::white_space_delimited(ab())
        }
        "block_comment" => composite::block_comment(),
        "cpp_comment" => composite::cpp_comment(),
        "cstyle_delimitor" => composite::cstyle_delimitor(),
        "cstyle_delimited_chain" => composite::cstyle_delimited(ab()),
        // The interleave parser is captured so that a mapper can rebuild Java's
        // getParsedWithConcattedCharcter: runs of other code points between its matches.
        "wild_card_interleave" => {
            composite::wild_card_interleave([Expr::Literal("ab").capture("part")])
        }
        other => panic!("unknown recipe {other}"),
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

/// Java's extraction by parser identity, here by capture name.
fn extract(
    name: &str,
    context: &ParseContext<'_>,
    found: &unlaxer_runtime::ParseMatch,
    input: &str,
) -> String {
    match name {
        "parentheses" | "named_parentheses" => {
            context.captured(composite::INNER).unwrap().to_owned()
        }
        "double_quoted" | "single_quoted" => {
            context.captured(composite::CONTENTS).unwrap().to_owned()
        }
        "wild_card_interleave" => {
            let chars: Vec<char> = input.chars().collect();
            let text = |start: usize, end: usize| chars[start..end].iter().collect::<String>();
            let mut parts = vec![];
            let mut at = found.span.start;
            for capture in found
                .captures
                .iter()
                .filter(|capture| capture.name == "part")
            {
                if capture.span.start > at {
                    parts.push(text(at, capture.span.start));
                }
                parts.push(text(capture.span.start, capture.span.end));
                at = capture.span.end;
            }
            if found.span.end > at {
                parts.push(text(at, found.span.end));
            }
            parts.join("|")
        }
        _ => "-".to_owned(),
    }
}

#[test]
fn rust_composite_recipes_match_the_java_table() {
    let mut rows = 0;
    for row in include_str!("../../../conformance/character-recipes/composites.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let columns: Vec<_> = row.split('\t').collect();
        let expression = composite_recipe(columns[0]);
        let input = unescape(columns[1]);
        let mut actual = vec![];
        let mut extracted = "-".to_owned();
        for kind in [TokenKind::Consumed, TokenKind::MatchOnly] {
            let mut context = ParseContext::new(&input);
            match context.parse_with_token_mode(&expression, kind, false) {
                Ok(found) => {
                    actual.push(format!(
                        "{}:{}",
                        context.position(),
                        context.matched_position()
                    ));
                    if kind == TokenKind::Consumed {
                        extracted = extract(columns[0], &context, &found, &input);
                    }
                }
                Err(_) => actual.push("x".to_owned()),
            }
        }
        actual.push(escape(&extracted));
        assert_eq!(actual, columns[2..], "{row}");
        rows += 1;
    }
    assert_eq!(rows, 105);
}
