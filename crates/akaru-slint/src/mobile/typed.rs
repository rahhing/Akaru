use std::ops::Range;

pub struct Typed {
    pub count: i32,
    pub text: String,
    pub cursor: i32,
    pub anchor: i32,
    pub word: Range<i32>,
}

impl Typed {
    pub fn place(&self, units: i32) -> i32 {
        let mut left = units;

        self.text
            .chars()
            .take_while(|letter| {
                let fits = left > 0;

                left -= letter.len_utf16() as i32;
                fits
            })
            .map(|letter| letter.len_utf8() as i32)
            .sum()
    }
}

pub struct Typing {
    count: i32,
    waiting: Option<Typed>,
}

impl Typing {
    pub const fn new() -> Self {
        Self {
            count: 0,
            waiting: None,
        }
    }

    pub fn hear(&mut self, text: String, cursor: i32, anchor: i32, word: Range<i32>) {
        self.count = self.count.wrapping_add(1);
        self.waiting = Some(Typed {
            count: self.count,
            text,
            cursor,
            anchor,
            word,
        });
    }

    pub fn take_newest(&mut self) -> Option<Typed> {
        self.waiting.take()
    }

    pub fn is_newest(&self, count: i32) -> bool {
        self.count == count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hear_word(typing: &mut Typing, word: &str) {
        let end = word.encode_utf16().count() as i32;

        typing.hear(word.to_owned(), end, end, 0..end);
    }

    #[test]
    fn letters_that_pile_up_are_written_once() {
        let mut typing = Typing::new();

        for word in ["O", "Or", "Orb"] {
            hear_word(&mut typing, word);
        }

        let newest = typing.take_newest().expect("something was typed");

        assert_eq!(newest.text, "Orb");
        assert_eq!(newest.word, 0..3);
        assert_eq!((newest.cursor, newest.anchor), (3, 3));
        assert!(typing.take_newest().is_none());
    }

    #[test]
    fn a_word_is_given_back_only_until_the_next_letter() {
        let mut typing = Typing::new();

        hear_word(&mut typing, "Orb");

        let written = typing.take_newest().expect("something was typed");

        assert!(typing.is_newest(written.count));

        hear_word(&mut typing, "Orbi");

        assert!(!typing.is_newest(written.count));
    }

    #[test]
    fn places_count_bytes_where_android_counts_units() {
        let mut typing = Typing::new();

        hear_word(&mut typing, "né🎬x");

        let typed = typing.take_newest().expect("something was typed");

        assert_eq!(typed.place(0), 0);
        assert_eq!(typed.place(2), 3);
        assert_eq!(typed.place(4), 7);
        assert_eq!(typed.place(5), 8);
    }
}
