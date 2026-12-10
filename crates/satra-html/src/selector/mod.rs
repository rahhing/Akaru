mod matching;
mod parser;

use regex::Regex;

pub use self::parser::SelectorError;
use crate::tree::{NodeId, Tree};

#[derive(Debug)]
pub(crate) struct SelectorGroup(Vec<Selector>);

#[derive(Debug)]
enum Selector {
    Universal,
    Tag(String),
    Id(String),
    Class(String),
    Attribute(AttributeSelector),
    Never,
    Not(SelectorGroup),
    Has(SelectorGroup),
    HasChild(SelectorGroup),
    Contains {
        needle: String,
        own_text: bool,
    },
    Matches {
        pattern: Regex,
        own_text: bool,
    },
    Nth(NthSelector),
    OnlyChild {
        of_type: bool,
    },
    Input,
    Empty,
    Root,
    Link,
    Lang(String),
    Enabled,
    Disabled,
    Checked,
    Compound(Vec<Selector>),
    Combined {
        left: Box<Selector>,
        combinator: Combinator,
        right: Box<Selector>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
    Adjacent,
    General,
}

#[derive(Debug)]
struct AttributeSelector {
    key: String,
    operation: AttributeOperation,
    ignore_case: bool,
}

#[derive(Debug)]
enum AttributeOperation {
    Exists,
    Equals(String),
    NotEquals(String),
    Includes(String),
    DashMatch(String),
    Prefix(String),
    Suffix(String),
    Substring(String),
    Pattern(Regex),
}

#[derive(Clone, Copy, Debug)]
struct NthSelector {
    step: i64,
    offset: i64,
    from_end: bool,
    of_type: bool,
}

pub(crate) struct Matcher {
    group: Option<SelectorGroup>,
}

impl Matcher {
    pub(crate) fn compile(selector: &str) -> Matcher {
        Matcher {
            group: parser::parse_group(selector).ok(),
        }
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.group.is_some()
    }

    pub(crate) fn matches(&self, tree: &Tree, node: NodeId) -> bool {
        self.group
            .as_ref()
            .is_some_and(|group| group.matches(tree, node))
    }
}

pub fn validate_selector(selector: &str) -> Result<(), SelectorError> {
    parser::parse_group(selector).map(|_| ())
}
