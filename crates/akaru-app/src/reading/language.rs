use akaru_tts::Language;

use super::{Book, BookBlockKind};

const ENOUGH_LETTERS: usize = 2000;
const UNKNOWN: [&str; 4] = ["und", "mul", "zxx", "mis"];
const WRITTEN_IN_OTHER_LETTERS: [&str; 24] = [
    "am", "ar", "be", "bg", "bn", "el", "fa", "gu", "he", "hi", "hy", "ja", "ka", "ko", "mk", "mr",
    "ru", "sr", "ta", "te", "th", "uk", "ur", "zh",
];

impl Book {
    pub fn language(&self) -> String {
        let letters = self
            .blocks()
            .filter(|block| block.kind != BookBlockKind::Image)
            .flat_map(|block| block.text.chars())
            .filter(|letter| letter.is_alphabetic())
            .take(ENOUGH_LETTERS)
            .collect::<String>();
        let found = Language::of(&letters);

        if found != Language::English {
            return found.code().to_owned();
        }

        self.declared_language
            .as_deref()
            .and_then(main_part)
            .filter(|declared| {
                is_latin(&letters) != WRITTEN_IN_OTHER_LETTERS.contains(&declared.as_str())
            })
            .unwrap_or_else(|| found.code().to_owned())
    }
}

fn main_part(tag: &str) -> Option<String> {
    let language = tag.trim().split(['-', '_']).next()?.to_ascii_lowercase();
    let is_a_code = matches!(language.len(), 2 | 3)
        && language.bytes().all(|letter| letter.is_ascii_lowercase());

    (is_a_code && !UNKNOWN.contains(&language.as_str())).then_some(language)
}

fn is_latin(letters: &str) -> bool {
    let latin = letters
        .chars()
        .filter(|letter| matches!(letter, '\0'..='\u{24f}' | '\u{1e00}'..='\u{1eff}'))
        .count();

    latin * 2 >= letters.chars().count()
}

#[cfg(test)]
mod tests {
    use crate::Book;

    fn language(text: &str, declared: Option<&str>) -> String {
        let mut book = Book::from_html("Test".into(), &format!("<p>{text}</p>")).unwrap();

        book.declared_language = declared.map(str::to_owned);
        book.language()
    }

    #[test]
    fn the_letters_of_a_book_outweigh_what_its_file_says() {
        assert_eq!(language("海は静かだった。", Some("en")), "ja");
        assert_eq!(language("Море было спокойно.", None), "ru");
        assert_eq!(language("The sea was calm.", Some("ja")), "en");
    }

    #[test]
    fn a_book_in_latin_letters_is_in_the_language_its_file_names() {
        assert_eq!(language("Das Meer war ruhig.", Some("de-AT")), "de");
        assert_eq!(language("The sea was calm.", Some("en-GB")), "en");
        assert_eq!(language("The sea was calm.", None), "en");
        assert_eq!(language("The sea was calm.", Some("und")), "en");
        assert_eq!(language("The sea was calm.", Some("English")), "en");
    }

    #[test]
    fn a_book_in_other_letters_needs_a_name_that_fits_them() {
        assert_eq!(language("Η θάλασσα ήταν ήρεμη.", Some("el")), "el");
        assert_eq!(language("Η θάλασσα ήταν ήρεμη.", Some("de")), "en");
    }
}
