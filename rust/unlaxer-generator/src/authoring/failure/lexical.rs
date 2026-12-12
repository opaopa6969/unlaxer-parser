//! Syntax-only LexicalBodyParser leaf. Value validation belongs to the mapper.
use super::text;

struct Parser<'a> {
    source: &'a str,
    at: usize,
    depth: usize,
}
impl Parser<'_> {
    fn peek(&mut self) -> char {
        loop {
            while let Some(c) = self.source[self.at..]
                .chars()
                .next()
                .filter(|c| text::regex_space(*c))
            {
                self.at += c.len_utf8();
            }
            let rest = &self.source[self.at..];
            self.at += if rest.starts_with("//") {
                rest.find(['\r', '\n']).unwrap_or(rest.len())
            } else if let Some(length) = super::graph::block_comment(rest) {
                length
            } else {
                break;
            };
        }
        self.source[self.at..].chars().next().unwrap_or('\0')
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() != c {
            false
        } else {
            self.at += c.len_utf8();
            true
        }
    }
    fn require(&mut self, c: char) -> Option<()> {
        self.eat(c).then_some(())
    }
    fn identifier(&mut self) -> Option<&str> {
        let c = self.peek();
        if !c.is_ascii_alphabetic() && c != '_' {
            return None;
        }
        let start = self.at;
        self.at += self.source[start..]
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        Some(&self.source[start..self.at])
    }
    fn integer(&mut self) -> Option<i32> {
        self.peek();
        let start = self.at;
        self.at += self.source[start..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        self.source[start..self.at].parse().ok()
    }
    fn quoted(&mut self) -> Option<()> {
        self.require('\'')?;
        while let Some(c) = self.source[self.at..].chars().next() {
            self.at += c.len_utf8();
            if c == '\'' {
                return Some(());
            }
            if c == '\\' {
                self.at += self.source[self.at..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8);
            }
        }
        None
    }
    fn expression(&mut self) -> Option<()> {
        self.depth += 1;
        if self.depth > 128 {
            return None;
        }
        loop {
            let mut count = 0;
            loop {
                let c = self.peek();
                if !matches!(c, '\'' | '(' | '[' | '{' | '_') && !c.is_ascii_alphabetic() {
                    break;
                }
                self.element()?;
                count += 1;
            }
            if count == 0 {
                return None;
            }
            if !self.eat('|') {
                break;
            }
        }
        self.depth -= 1;
        Some(())
    }
    fn element(&mut self) -> Option<()> {
        self.atom()?;
        if self.eat('?') || self.eat('*') || self.eat('+') {
            return Some(());
        }
        let saved = self.at;
        if self.eat('{') {
            if !self.peek().is_ascii_digit() {
                self.at = saved;
                return Some(());
            }
            let min = self.integer()?;
            let max = if self.eat(',') {
                if self.peek().is_ascii_digit() {
                    self.integer()?
                } else {
                    -1
                }
            } else {
                min
            };
            self.require('}')?;
            if max >= 0 && min > max {
                return None;
            }
        }
        Some(())
    }
    fn atom(&mut self) -> Option<()> {
        if self.peek() == '\'' {
            return self.quoted();
        }
        for (left, right) in [('(', ')'), ('[', ']'), ('{', '}')] {
            if self.eat(left) {
                self.expression()?;
                return self.require(right);
            }
        }
        let name = self.identifier()?.to_string();
        if [
            "LOOKAHEAD",
            "NEGATIVE_LOOKAHEAD",
            "CAPTURE",
            "SAME_AS",
            "NEGATION",
            "CHAR_RANGE",
        ]
        .contains(&name.as_str())
            && self.eat('(')
        {
            match name.as_str() {
                "LOOKAHEAD" | "NEGATIVE_LOOKAHEAD" => self.expression()?,
                "CAPTURE" => {
                    self.identifier()?;
                    self.require(',')?;
                    self.expression()?;
                }
                "SAME_AS" => {
                    self.identifier()?;
                }
                "NEGATION" => self.quoted()?,
                "CHAR_RANGE" => {
                    self.quoted()?;
                    self.require(',')?;
                    self.quoted()?;
                }
                _ => unreachable!(),
            }
            return self.require(')');
        }
        if !["ANY", "XID_IDENTIFIER", "EOF", "BOF", "BOL", "EOL"].contains(&name.as_str()) {
            while self.eat('.') {
                self.identifier()?;
            }
        }
        Some(())
    }
}
pub(super) fn end(source: &str, at: usize) -> Option<usize> {
    let mut p = Parser {
        source,
        at,
        depth: 0,
    };
    p.expression()?;
    p.require(';')?;
    Some(p.at)
}
