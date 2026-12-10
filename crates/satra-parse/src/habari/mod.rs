mod keyword;
mod lexical;
mod metadata;
mod parser;
mod queries;
mod token;
mod token_list;
mod tokenizer;

pub use self::metadata::Metadata;
use self::parser::Parser;

pub fn parse(filename: &str) -> Metadata {
    Parser::parse(filename)
}
