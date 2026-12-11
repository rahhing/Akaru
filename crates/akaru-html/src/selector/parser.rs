use regex::Regex;
use thiserror::Error;

use super::{
    AttributeOperation, AttributeSelector, Combinator, NthSelector, Selector, SelectorGroup,
    matching::simple_lowercase,
};

const MAX_NESTING: usize = 16;
const MAX_COMPOUND_SELECTORS: usize = 128;

const PSEUDO_ELEMENTS: [&str; 11] = [
    "after",
    "backdrop",
    "before",
    "cue",
    "first-letter",
    "first-line",
    "grammar-error",
    "marker",
    "placeholder",
    "selection",
    "spelling-error",
];

#[derive(Debug, Error)]
pub enum SelectorError {
    #[error("expected a selector at byte {position}")]
    ExpectedSelector { position: usize },
    #[error("expected an identifier at byte {position}")]
    ExpectedIdentifier { position: usize },
    #[error("expected a name at byte {position}")]
    ExpectedName { position: usize },
    #[error("invalid escape sequence at byte {position}")]
    InvalidEscape { position: usize },
    #[error("escaped line ending outside a string at byte {position}")]
    EscapedLineEnding { position: usize },
    #[error("unterminated string starting at byte {position}")]
    UnterminatedString { position: usize },
    #[error("line ending inside a string at byte {position}")]
    LineEndingInString { position: usize },
    #[error("unterminated regular expression starting at byte {position}")]
    UnterminatedPattern { position: usize },
    #[error("invalid regular expression {pattern:?}")]
    InvalidPattern {
        pattern: String,
        #[source]
        source: regex::Error,
    },
    #[error("unexpected end inside an attribute selector at byte {position}")]
    UnterminatedAttributeSelector { position: usize },
    #[error("expected an attribute operator at byte {position}")]
    ExpectedAttributeOperator { position: usize },
    #[error("attribute operator {operator:?} is not supported")]
    UnsupportedAttributeOperator { operator: String },
    #[error("expected ']' at byte {position}")]
    ExpectedClosingBracket { position: usize },
    #[error("expected '(' at byte {position}")]
    ExpectedOpeningParenthesis { position: usize },
    #[error("expected ')' at byte {position}")]
    ExpectedClosingParenthesis { position: usize },
    #[error("unexpected end inside a pseudo-class at byte {position}")]
    UnterminatedPseudoClass { position: usize },
    #[error("unknown pseudo-class :{name}")]
    UnknownPseudoClass { name: String },
    #[error("pseudo-element ::{name} cannot select nodes")]
    PseudoElement { name: String },
    #[error("invalid an+b expression at byte {position}")]
    InvalidNth { position: usize },
    #[error("integer out of range at byte {position}")]
    IntegerOutOfRange { position: usize },
    #[error("unexpected input at byte {position}")]
    TrailingInput { position: usize },
    #[error("selector nesting exceeds {limit} levels")]
    NestingTooDeep { limit: usize },
    #[error("selector has more than {limit} compound selectors")]
    TooManyCompoundSelectors { limit: usize },
}

pub(super) fn parse_group(source: &str) -> Result<SelectorGroup, SelectorError> {
    let mut parser = Parser {
        source,
        bytes: source.as_bytes(),
        position: 0,
        nesting: 0,
        compound_selectors: 0,
    };

    let group = parser.parse_selector_group()?;

    if parser.position < parser.bytes.len() {
        return Err(SelectorError::TrailingInput {
            position: parser.position,
        });
    }
    Ok(group)
}

struct Parser<'source> {
    source: &'source str,
    bytes: &'source [u8],
    position: usize,
    nesting: usize,
    compound_selectors: usize,
}

fn is_hex_digit(byte: u8) -> bool {
    byte.is_ascii_hexdigit()
}

fn is_name_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte > 127
}

fn is_name_char(byte: u8) -> bool {
    is_name_start(byte) || byte == b'-' || byte.is_ascii_digit()
}

fn is_line_ending(byte: u8) -> bool {
    matches!(byte, b'\r' | b'\n' | b'\x0c')
}

fn is_selector_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c')
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn at_end(&self) -> bool {
        self.position >= self.bytes.len()
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.position)
    }

    fn parse_escape(&mut self) -> Result<char, SelectorError> {
        let escape_start = self.position;

        if self.remaining() < 2 || self.bytes[escape_start] != b'\\' {
            return Err(SelectorError::InvalidEscape {
                position: escape_start,
            });
        }

        let start = escape_start + 1;
        let first = self.bytes[start];

        if is_line_ending(first) {
            return Err(SelectorError::EscapedLineEnding {
                position: escape_start,
            });
        }

        if is_hex_digit(first) {
            let mut end = start;

            while end < start + 6 && end < self.bytes.len() && is_hex_digit(self.bytes[end]) {
                end += 1;
            }

            let value = u32::from_str_radix(&self.source[start..end], 16).unwrap_or(u32::MAX);

            match self.bytes.get(end) {
                Some(b'\r') => {
                    end += 1;
                    if self.bytes.get(end) == Some(&b'\n') {
                        end += 1;
                    }
                }
                Some(b' ' | b'\t' | b'\n' | b'\x0c') => end += 1,
                _ => {}
            }
            self.position = end;
            return Ok(char::from_u32(value).unwrap_or(char::REPLACEMENT_CHARACTER));
        }

        let literal = self.source[start..]
            .chars()
            .next()
            .unwrap_or(char::REPLACEMENT_CHARACTER);

        self.position = start + literal.len_utf8();
        Ok(literal)
    }

    fn parse_identifier(&mut self) -> Result<String, SelectorError> {
        let mut dashes = 0;

        while self.peek() == Some(b'-') {
            self.position += 1;
            dashes += 1;
        }

        match self.peek() {
            Some(byte) if is_name_start(byte) || byte == b'\\' => {}
            _ => {
                return Err(SelectorError::ExpectedIdentifier {
                    position: self.position,
                });
            }
        }

        let name = self.parse_name()?;
        Ok("-".repeat(dashes) + &name)
    }

    fn parse_name(&mut self) -> Result<String, SelectorError> {
        let mut result = String::new();
        let mut index = self.position;

        while let Some(&byte) = self.bytes.get(index) {
            if is_name_char(byte) {
                let start = index;

                while self
                    .bytes
                    .get(index)
                    .is_some_and(|&next| is_name_char(next))
                {
                    index += 1;
                }
                result.push_str(&self.source[start..index]);
            } else if byte == b'\\' {
                self.position = index;
                result.push(self.parse_escape()?);
                index = self.position;
            } else {
                break;
            }
        }

        if result.is_empty() {
            return Err(SelectorError::ExpectedName {
                position: self.position,
            });
        }
        self.position = index;
        Ok(result)
    }

    fn parse_string(&mut self) -> Result<String, SelectorError> {
        let string_start = self.position;

        if self.remaining() < 2 {
            return Err(SelectorError::UnterminatedString {
                position: string_start,
            });
        }

        let quote = self.bytes[string_start];
        let mut index = string_start + 1;
        let mut result = String::new();

        while let Some(&byte) = self.bytes.get(index) {
            if byte == b'\\' {
                match self.bytes.get(index + 1) {
                    Some(b'\r') if self.bytes.get(index + 2) == Some(&b'\n') => {
                        index += 3;
                        continue;
                    }
                    Some(b'\r' | b'\n' | b'\x0c') => {
                        index += 2;
                        continue;
                    }
                    _ => {}
                }
                self.position = index;
                result.push(self.parse_escape()?);
                index = self.position;
            } else if byte == quote {
                break;
            } else if is_line_ending(byte) {
                return Err(SelectorError::LineEndingInString { position: index });
            } else {
                let start = index;

                while self
                    .bytes
                    .get(index)
                    .is_some_and(|&next| next != quote && next != b'\\' && !is_line_ending(next))
                {
                    index += 1;
                }
                result.push_str(&self.source[start..index]);
            }
        }

        if index >= self.bytes.len() {
            return Err(SelectorError::UnterminatedString {
                position: string_start,
            });
        }
        self.position = index + 1;
        Ok(result)
    }

    fn parse_pattern(&mut self) -> Result<Regex, SelectorError> {
        let pattern_start = self.position;

        if self.remaining() < 2 {
            return Err(SelectorError::UnterminatedPattern {
                position: pattern_start,
            });
        }

        let mut open: i64 = 0;
        let mut index = pattern_start;

        while let Some(&byte) = self.bytes.get(index) {
            match byte {
                b'(' | b'[' => open += 1,
                b')' | b']' => {
                    open -= 1;
                    if open < 0 {
                        break;
                    }
                }
                _ => {}
            }
            index += 1;
        }

        if index >= self.bytes.len() {
            return Err(SelectorError::UnterminatedPattern {
                position: pattern_start,
            });
        }

        let pattern = &self.source[pattern_start..index];

        self.position = index;
        Regex::new(pattern).map_err(|source| SelectorError::InvalidPattern {
            pattern: pattern.to_owned(),
            source,
        })
    }

    fn skip_whitespace(&mut self) -> bool {
        let start = self.position;
        let mut index = start;

        while let Some(&byte) = self.bytes.get(index) {
            if is_selector_whitespace(byte) {
                index += 1;
                continue;
            }
            if self.bytes[index..].starts_with(b"/*")
                && let Some(end) = self.source[index + 2..].find("*/")
            {
                index += end + 4;
                continue;
            }
            break;
        }

        self.position = index;
        index > start
    }

    fn consume_parenthesis(&mut self) -> bool {
        if self.peek() == Some(b'(') {
            self.position += 1;
            self.skip_whitespace();
            return true;
        }
        false
    }

    fn consume_closing_parenthesis(&mut self) -> bool {
        let saved = self.position;

        self.skip_whitespace();
        if self.peek() == Some(b')') {
            self.position += 1;
            return true;
        }
        self.position = saved;
        false
    }

    fn expect_parenthesis(&mut self) -> Result<(), SelectorError> {
        if self.consume_parenthesis() {
            Ok(())
        } else {
            Err(SelectorError::ExpectedOpeningParenthesis {
                position: self.position,
            })
        }
    }

    fn expect_closing_parenthesis(&mut self) -> Result<(), SelectorError> {
        if self.consume_closing_parenthesis() {
            Ok(())
        } else {
            Err(SelectorError::ExpectedClosingParenthesis {
                position: self.position,
            })
        }
    }

    fn parse_string_or_identifier(&mut self) -> Result<String, SelectorError> {
        match self.peek() {
            Some(b'\'' | b'"') => self.parse_string(),
            _ => self.parse_identifier(),
        }
    }

    fn parse_attribute_selector(&mut self) -> Result<Selector, SelectorError> {
        self.position += 1;
        self.skip_whitespace();

        let key = self.parse_identifier()?.to_ascii_lowercase();

        self.skip_whitespace();

        let Some(next) = self.peek() else {
            return Err(self.unterminated_attribute());
        };

        if next == b']' {
            self.position += 1;
            return Ok(Selector::Attribute(AttributeSelector {
                key,
                operation: AttributeOperation::Exists,
                ignore_case: false,
            }));
        }

        if self.position + 2 >= self.bytes.len() {
            return Err(self.unterminated_attribute());
        }

        let operator = if next == b'=' {
            "="
        } else if self.bytes[self.position + 1] == b'=' && next.is_ascii() {
            &self.source[self.position..self.position + 2]
        } else {
            return Err(SelectorError::ExpectedAttributeOperator {
                position: self.position,
            });
        };

        self.position += operator.len();

        self.skip_whitespace();
        if self.at_end() {
            return Err(self.unterminated_attribute());
        }

        let operand = if operator == "#=" {
            AttributeOperand::Pattern(self.parse_pattern()?)
        } else {
            AttributeOperand::Text(self.parse_string_or_identifier()?)
        };

        self.skip_whitespace();

        let ignore_case = match self.peek() {
            None => return Err(self.unterminated_attribute()),
            Some(b'i' | b'I') => {
                self.position += 1;
                true
            }
            Some(_) => false,
        };

        self.skip_whitespace();
        match self.peek() {
            None => return Err(self.unterminated_attribute()),
            Some(b']') => self.position += 1,
            Some(_) => {
                return Err(SelectorError::ExpectedClosingBracket {
                    position: self.position,
                });
            }
        }

        let operation = match (operator, operand) {
            (_, AttributeOperand::Pattern(pattern)) => AttributeOperation::Pattern(pattern),
            ("=", AttributeOperand::Text(value)) => AttributeOperation::Equals(value),
            ("!=", AttributeOperand::Text(value)) => AttributeOperation::NotEquals(value),
            ("~=", AttributeOperand::Text(value)) => AttributeOperation::Includes(value),
            ("|=", AttributeOperand::Text(value)) => AttributeOperation::DashMatch(value),
            ("^=", AttributeOperand::Text(value)) => AttributeOperation::Prefix(value),
            ("$=", AttributeOperand::Text(value)) => AttributeOperation::Suffix(value),
            ("*=", AttributeOperand::Text(value)) => AttributeOperation::Substring(value),
            (unsupported, AttributeOperand::Text(_)) => {
                return Err(SelectorError::UnsupportedAttributeOperator {
                    operator: unsupported.to_owned(),
                });
            }
        };

        Ok(Selector::Attribute(AttributeSelector {
            key,
            operation,
            ignore_case,
        }))
    }

    fn unterminated_attribute(&self) -> SelectorError {
        SelectorError::UnterminatedAttributeSelector {
            position: self.position,
        }
    }

    fn parse_pseudo_class(&mut self) -> Result<Selector, SelectorError> {
        self.position += 1;
        if self.at_end() {
            return Err(SelectorError::ExpectedIdentifier {
                position: self.position,
            });
        }

        let double_colon = self.peek() == Some(b':');

        if double_colon {
            self.position += 1;
        }

        let name = self.parse_identifier()?.to_ascii_lowercase();

        if PSEUDO_ELEMENTS.contains(&name.as_str()) {
            return Err(SelectorError::PseudoElement { name });
        }
        if double_colon {
            return Err(SelectorError::UnknownPseudoClass { name });
        }

        let selector = match name.as_str() {
            "not" | "has" | "haschild" => {
                self.expect_parenthesis()?;

                let group = self.parse_selector_group()?;

                self.expect_closing_parenthesis()?;
                match name.as_str() {
                    "not" => Selector::Not(group),
                    "has" => Selector::Has(group),
                    _ => Selector::HasChild(group),
                }
            }
            "contains" | "containsown" => {
                self.expect_parenthesis()?;
                if self.at_end() {
                    return Err(self.unterminated_pseudo_class());
                }

                let needle = simple_lowercase(&self.parse_string_or_identifier()?);

                self.skip_whitespace();
                if self.at_end() {
                    return Err(self.unterminated_pseudo_class());
                }
                self.expect_closing_parenthesis()?;
                Selector::Contains {
                    needle,
                    own_text: name == "containsown",
                }
            }
            "matches" | "matchesown" => {
                self.expect_parenthesis()?;

                let pattern = self.parse_pattern()?;

                if self.at_end() {
                    return Err(self.unterminated_pseudo_class());
                }
                self.expect_closing_parenthesis()?;
                Selector::Matches {
                    pattern,
                    own_text: name == "matchesown",
                }
            }
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                self.expect_parenthesis()?;

                let (step, offset) = self.parse_nth()?;

                self.expect_closing_parenthesis()?;
                Selector::Nth(NthSelector {
                    step,
                    offset,
                    from_end: name == "nth-last-child" || name == "nth-last-of-type",
                    of_type: name == "nth-of-type" || name == "nth-last-of-type",
                })
            }
            "first-child" => Selector::Nth(NthSelector::single(false, false)),
            "last-child" => Selector::Nth(NthSelector::single(true, false)),
            "first-of-type" => Selector::Nth(NthSelector::single(false, true)),
            "last-of-type" => Selector::Nth(NthSelector::single(true, true)),
            "only-child" => Selector::OnlyChild { of_type: false },
            "only-of-type" => Selector::OnlyChild { of_type: true },
            "input" => Selector::Input,
            "empty" => Selector::Empty,
            "root" => Selector::Root,
            "link" => Selector::Link,
            "lang" => {
                self.expect_parenthesis()?;
                if self.at_end() {
                    return Err(self.unterminated_pseudo_class());
                }

                let language = simple_lowercase(&self.parse_identifier()?);

                self.skip_whitespace();
                if self.at_end() {
                    return Err(self.unterminated_pseudo_class());
                }
                self.expect_closing_parenthesis()?;
                Selector::Lang(language)
            }
            "enabled" => Selector::Enabled,
            "disabled" => Selector::Disabled,
            "checked" => Selector::Checked,
            "visited" | "hover" | "active" | "focus" | "target" => Selector::Never,
            _ => return Err(SelectorError::UnknownPseudoClass { name }),
        };
        Ok(selector)
    }

    fn unterminated_pseudo_class(&self) -> SelectorError {
        SelectorError::UnterminatedPseudoClass {
            position: self.position,
        }
    }

    fn parse_integer(&mut self) -> Result<i64, SelectorError> {
        let start = self.position;
        let mut end = start;

        while self.bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        if end == start {
            return Err(SelectorError::InvalidNth { position: start });
        }

        self.position = end;
        self.source[start..end]
            .parse()
            .map_err(|_| SelectorError::IntegerOutOfRange { position: start })
    }

    fn parse_nth(&mut self) -> Result<(i64, i64), SelectorError> {
        let invalid = |position| SelectorError::InvalidNth { position };

        let step = match self.peek() {
            None => return Err(invalid(self.position)),
            Some(b'-') => {
                self.position += 1;
                match self.peek() {
                    Some(byte) if byte.is_ascii_digit() => {
                        let magnitude = self.parse_integer()?;

                        return self.parse_nth_after_number(magnitude.wrapping_neg());
                    }
                    Some(b'n' | b'N') => {
                        self.position += 1;
                        -1
                    }
                    _ => return Err(invalid(self.position)),
                }
            }
            Some(b'+') => {
                self.position += 1;
                match self.peek() {
                    Some(byte) if byte.is_ascii_digit() => {
                        let number = self.parse_integer()?;

                        return self.parse_nth_after_number(number);
                    }
                    Some(b'n' | b'N') => {
                        self.position += 1;
                        1
                    }
                    _ => return Err(invalid(self.position)),
                }
            }
            Some(byte) if byte.is_ascii_digit() => {
                let number = self.parse_integer()?;

                return self.parse_nth_after_number(number);
            }
            Some(b'n' | b'N') => {
                self.position += 1;
                1
            }
            Some(b'o' | b'O' | b'e' | b'E') => {
                let start = self.position;
                let keyword = self.parse_name()?.to_ascii_lowercase();

                return match keyword.as_str() {
                    "odd" => Ok((2, 1)),
                    "even" => Ok((2, 0)),
                    _ => Err(invalid(start)),
                };
            }
            Some(_) => return Err(invalid(self.position)),
        };

        self.parse_nth_offset(step)
    }

    fn parse_nth_after_number(&mut self, number: i64) -> Result<(i64, i64), SelectorError> {
        match self.peek() {
            None => Err(SelectorError::InvalidNth {
                position: self.position,
            }),
            Some(b'n' | b'N') => {
                self.position += 1;
                self.parse_nth_offset(number)
            }
            Some(_) => Ok((0, number)),
        }
    }

    fn parse_nth_offset(&mut self, step: i64) -> Result<(i64, i64), SelectorError> {
        self.skip_whitespace();
        match self.peek() {
            None => Err(SelectorError::InvalidNth {
                position: self.position,
            }),
            Some(b'+') => {
                self.position += 1;
                self.skip_whitespace();
                Ok((step, self.parse_integer()?))
            }
            Some(b'-') => {
                self.position += 1;
                self.skip_whitespace();
                Ok((step, self.parse_integer()?.wrapping_neg()))
            }
            Some(_) => Ok((step, 0)),
        }
    }

    fn parse_compound_selector(&mut self) -> Result<Selector, SelectorError> {
        self.compound_selectors += 1;
        if self.compound_selectors > MAX_COMPOUND_SELECTORS {
            return Err(SelectorError::TooManyCompoundSelectors {
                limit: MAX_COMPOUND_SELECTORS,
            });
        }

        let mut selectors = Vec::new();

        match self.peek() {
            None => {
                return Err(SelectorError::ExpectedSelector {
                    position: self.position,
                });
            }
            Some(b'*') => {
                self.position += 1;
                if self.position + 2 < self.bytes.len()
                    && &self.bytes[self.position..self.position + 2] == b"|*"
                {
                    self.position += 2;
                }
            }
            Some(b'#' | b'.' | b'[' | b':') => {}
            Some(_) => selectors.push(Selector::Tag(self.parse_identifier()?.to_ascii_lowercase())),
        }

        while let Some(byte) = self.peek() {
            let selector = match byte {
                b'#' => {
                    self.position += 1;
                    Selector::Id(self.parse_name()?)
                }
                b'.' => {
                    self.position += 1;
                    Selector::Class(self.parse_identifier()?)
                }
                b'[' => self.parse_attribute_selector()?,
                b':' => self.parse_pseudo_class()?,
                _ => break,
            };

            selectors.push(selector);
        }

        Ok(match selectors.len() {
            0 => Selector::Universal,
            1 => selectors.remove(0),
            _ => Selector::Compound(selectors),
        })
    }

    fn parse_selector(&mut self) -> Result<Selector, SelectorError> {
        self.skip_whitespace();

        let mut result = self.parse_compound_selector()?;

        loop {
            let mut combinator = None;

            if self.skip_whitespace() {
                combinator = Some(Combinator::Descendant);
            }

            match self.peek() {
                None | Some(b',' | b')') => return Ok(result),
                Some(byte @ (b'+' | b'>' | b'~')) => {
                    combinator = Some(match byte {
                        b'+' => Combinator::Adjacent,
                        b'>' => Combinator::Child,
                        _ => Combinator::General,
                    });
                    self.position += 1;
                    self.skip_whitespace();
                }
                Some(_) => {}
            }

            let Some(combinator) = combinator else {
                return Ok(result);
            };
            let right = self.parse_compound_selector()?;

            result = Selector::Combined {
                left: Box::new(result),
                combinator,
                right: Box::new(right),
            };
        }
    }

    fn parse_selector_group(&mut self) -> Result<SelectorGroup, SelectorError> {
        if self.nesting >= MAX_NESTING {
            return Err(SelectorError::NestingTooDeep { limit: MAX_NESTING });
        }
        self.nesting += 1;

        let mut selectors = vec![self.parse_selector()?];

        while self.peek() == Some(b',') {
            self.position += 1;
            selectors.push(self.parse_selector()?);
        }

        self.nesting -= 1;
        Ok(SelectorGroup(selectors))
    }
}

enum AttributeOperand {
    Text(String),
    Pattern(Regex),
}

impl NthSelector {
    fn single(from_end: bool, of_type: bool) -> NthSelector {
        NthSelector {
            step: 0,
            offset: 1,
            from_end,
            of_type,
        }
    }
}
