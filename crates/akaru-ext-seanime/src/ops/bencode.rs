use std::ops::Range;

const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BencodeError {
    #[error("bencode ended unexpectedly")]
    UnexpectedEnd,
    #[error("unexpected byte at offset {offset}")]
    UnexpectedByte { offset: usize },
    #[error("invalid integer at offset {offset}")]
    InvalidInteger { offset: usize },
    #[error("invalid string length at offset {offset}")]
    InvalidLength { offset: usize },
    #[error("bencode nests deeper than {MAX_DEPTH} levels")]
    TooDeep,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bencode<'a> {
    Integer(i64),
    Bytes(&'a [u8]),
    List(Vec<Node<'a>>),
    Dictionary(Vec<(&'a [u8], Node<'a>)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node<'a> {
    pub value: Bencode<'a>,
    pub span: Range<usize>,
}

impl<'a> Node<'a> {
    pub fn get(&self, key: &[u8]) -> Option<&Node<'a>> {
        match &self.value {
            Bencode::Dictionary(entries) => entries
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, node)| node),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&'a [u8]> {
        match self.value {
            Bencode::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self.value {
            Bencode::Integer(number) => Some(number),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Node<'a>]> {
        match &self.value {
            Bencode::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<String> {
        self.as_bytes()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    }
}

pub fn parse(input: &[u8]) -> Result<Node<'_>, BencodeError> {
    Parser { input, position: 0 }.value(0)
}

struct Parser<'a> {
    input: &'a [u8],
    position: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Result<u8, BencodeError> {
        self.input
            .get(self.position)
            .copied()
            .ok_or(BencodeError::UnexpectedEnd)
    }

    fn value(&mut self, depth: usize) -> Result<Node<'a>, BencodeError> {
        if depth > MAX_DEPTH {
            return Err(BencodeError::TooDeep);
        }

        let start = self.position;
        let value = match self.peek()? {
            b'i' => Bencode::Integer(self.integer()?),
            b'l' => Bencode::List(self.list(depth)?),
            b'd' => Bencode::Dictionary(self.dictionary(depth)?),
            b'0'..=b'9' => Bencode::Bytes(self.bytes()?),
            _ => return Err(BencodeError::UnexpectedByte { offset: start }),
        };

        Ok(Node {
            value,
            span: start..self.position,
        })
    }

    fn integer(&mut self) -> Result<i64, BencodeError> {
        let start = self.position;

        self.position += 1;

        let digits = self.until(b'e')?;

        std::str::from_utf8(digits)
            .ok()
            .and_then(|text| text.parse().ok())
            .ok_or(BencodeError::InvalidInteger { offset: start })
    }

    fn bytes(&mut self) -> Result<&'a [u8], BencodeError> {
        let start = self.position;
        let length: usize = std::str::from_utf8(self.until(b':')?)
            .ok()
            .and_then(|text| text.parse().ok())
            .ok_or(BencodeError::InvalidLength { offset: start })?;

        let end = self
            .position
            .checked_add(length)
            .filter(|end| *end <= self.input.len())
            .ok_or(BencodeError::UnexpectedEnd)?;
        let bytes = &self.input[self.position..end];

        self.position = end;
        Ok(bytes)
    }

    fn list(&mut self, depth: usize) -> Result<Vec<Node<'a>>, BencodeError> {
        self.position += 1;

        let mut items = Vec::new();

        while self.peek()? != b'e' {
            items.push(self.value(depth + 1)?);
        }
        self.position += 1;
        Ok(items)
    }

    fn dictionary(&mut self, depth: usize) -> Result<Vec<(&'a [u8], Node<'a>)>, BencodeError> {
        self.position += 1;

        let mut entries = Vec::new();

        while self.peek()? != b'e' {
            let key = self.bytes()?;
            let value = self.value(depth + 1)?;

            entries.push((key, value));
        }
        self.position += 1;
        Ok(entries)
    }

    fn until(&mut self, terminator: u8) -> Result<&'a [u8], BencodeError> {
        let rest = &self.input[self.position..];
        let length = rest
            .iter()
            .position(|byte| *byte == terminator)
            .ok_or(BencodeError::UnexpectedEnd)?;

        let slice = &rest[..length];

        self.position += length + 1;
        Ok(slice)
    }
}

#[cfg(test)]
mod tests {
    use super::{Bencode, BencodeError, parse};

    #[test]
    fn dictionaries_keep_raw_spans() {
        let input = b"d4:infod4:name3:abce3:numi-7ee";

        let root = parse(input).unwrap();
        let info = root.get(b"info").unwrap();

        assert_eq!(&input[info.span.clone()], b"d4:name3:abce");
        assert_eq!(info.get(b"name").unwrap().as_text().as_deref(), Some("abc"));
        assert_eq!(root.get(b"num").unwrap().as_integer(), Some(-7));
    }

    #[test]
    fn malformed_input_is_rejected() {
        assert_eq!(parse(b"5:abc"), Err(BencodeError::UnexpectedEnd));
        assert_eq!(parse(b"x"), Err(BencodeError::UnexpectedByte { offset: 0 }));
        assert!(matches!(
            parse(b"ie"),
            Err(BencodeError::InvalidInteger { .. })
        ));
        assert!(matches!(parse(&[b'l'; 200]), Err(BencodeError::TooDeep)));
    }

    #[test]
    fn lists_parse_in_order() {
        let root = parse(b"l1:a1:be").unwrap();

        let Bencode::List(items) = root.value else {
            panic!("expected a list");
        };

        assert_eq!(items[0].as_bytes(), Some(&b"a"[..]));
        assert_eq!(items[1].as_bytes(), Some(&b"b"[..]));
    }
}
