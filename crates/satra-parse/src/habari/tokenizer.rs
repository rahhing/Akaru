use crate::{
    go_compat::text::rune_count,
    habari::{
        lexical::{
            is_crc32, is_number, is_number_like, is_ordinal_number, is_resolution, is_year_number,
        },
        token::{TokenCategory, TokenKind},
        token_list::{TokenId, TokenList},
    },
};

pub(super) const BRACKET_PAIRS: [(char, char); 7] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('\u{300C}', '\u{300D}'),
    ('\u{300E}', '\u{300F}'),
    ('\u{3010}', '\u{3011}'),
    ('\u{FF08}', '\u{FF09}'),
];
const SEPARATORS: [char; 10] = [
    '-', '+', '~', '&', '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2014}', '\u{2015}',
];
const DELIMITERS: [char; 5] = [' ', '_', '.', '|', ','];
const FULL_WIDTH_ASCII: std::ops::RangeInclusive<u32> = 0xFF01..=0xFF5E;
const FULL_WIDTH_OFFSET: u32 = 0xFEE0;

pub(super) fn is_matching_closing_bracket(opening: &str, closing: &str) -> bool {
    BRACKET_PAIRS
        .iter()
        .find(|(open, _)| open.to_string() == opening)
        .is_some_and(|(_, close)| close.to_string() == closing)
}

pub(super) fn tokenize(list: &mut TokenList, filename: &str) {
    let ids = split_into_tokens(list, filename);

    mark_enclosed_tokens(list, &ids);
    for &id in &ids {
        classify_kind(list, id);
    }

    list.fill(ids);
}

fn split_into_tokens(list: &mut TokenList, filename: &str) -> Vec<TokenId> {
    let mut ids = Vec::new();
    let mut unknown_run: Option<String> = None;

    for character in filename.chars().map(normalize_full_width) {
        if let Some(category) = structural_category(character) {
            flush_unknown_run(list, &mut unknown_run, &mut ids);

            let id = list.create(character.to_string());

            list.get_mut(id).category = category;
            ids.push(id);
        } else if character == '\0' {
            flush_unknown_run(list, &mut unknown_run, &mut ids);
        } else {
            unknown_run.get_or_insert_with(String::new).push(character);
        }
    }
    flush_unknown_run(list, &mut unknown_run, &mut ids);

    ids
}

fn flush_unknown_run(list: &mut TokenList, run: &mut Option<String>, ids: &mut Vec<TokenId>) {
    if let Some(value) = run.take() {
        ids.push(list.create(value));
    }
}

fn normalize_full_width(character: char) -> char {
    let code = u32::from(character);

    if FULL_WIDTH_ASCII.contains(&code) {
        return char::from_u32(code - FULL_WIDTH_OFFSET).unwrap_or(character);
    }
    character
}

fn structural_category(character: char) -> Option<TokenCategory> {
    if BRACKET_PAIRS.iter().any(|&(open, _)| open == character) {
        return Some(TokenCategory::OpeningBracket);
    }
    if BRACKET_PAIRS.iter().any(|&(_, close)| close == character) {
        return Some(TokenCategory::ClosingBracket);
    }
    if SEPARATORS.contains(&character) {
        return Some(TokenCategory::Separator);
    }
    if DELIMITERS.contains(&character) {
        return Some(TokenCategory::Delimiter);
    }
    None
}

fn mark_enclosed_tokens(list: &mut TokenList, ids: &[TokenId]) {
    let mut open_bracket: Option<String> = None;
    let mut pending: Vec<TokenId> = Vec::new();

    for &id in ids {
        let token = list.get(id);

        if token.is_opening_bracket() {
            if open_bracket.is_none() {
                open_bracket = Some(token.value.clone());
            }
            continue;
        }

        let Some(opening) = open_bracket.as_deref() else {
            continue;
        };
        let is_foreign_parenthesis = (token.value == "(" || token.value == ")") && opening != "(";

        if token.is_unknown() || is_foreign_parenthesis {
            pending.push(id);
            continue;
        }

        if token.is_closing_bracket() && is_matching_closing_bracket(opening, &token.value) {
            open_bracket = None;
            for enclosed in pending.drain(..) {
                list.get_mut(enclosed).enclosed = true;
            }
        }
    }
}

fn classify_kind(list: &mut TokenList, id: TokenId) {
    let value = list.get(id).value.as_str();
    let kind = if is_crc32(value) {
        TokenKind::Crc32
    } else if is_resolution(value) {
        TokenKind::PossibleVideoResolution
    } else if is_number(value) && is_year_number(value) {
        TokenKind::Year
    } else if is_number(value) {
        TokenKind::Number
    } else if is_number_like(value) {
        TokenKind::NumberLike
    } else if is_ordinal_number(value) {
        TokenKind::OrdinalNumber
    } else if rune_count(value) > 1 {
        TokenKind::Word
    } else {
        TokenKind::Character
    };

    list.get_mut(id).kind = kind;
}
