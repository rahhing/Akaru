use serde::{Deserialize, Serialize};

use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Category {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

impl Category {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::Two => "two",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }
}

pub(crate) struct Rule {
    pub(crate) categories: &'static [Category],
    pub(crate) expression: &'static str,
}

impl Rule {
    pub(crate) fn fixed_count(&self, category: Category) -> bool {
        matches!(
            (self.expression, category),
            ("n != 1", Category::One)
                | (POLISH, Category::One)
                | (ARABIC, Category::Zero | Category::One | Category::Two)
        )
    }
}

const POLISH: &str =
    "n == 1 ? 0 : (n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14)) ? 1 : 2";
const RUSSIAN: &str = "(n % 10 == 1 && n % 100 != 11) ? 0 : (n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14)) ? 1 : 2";
const ARABIC: &str = "n == 0 ? 0 : n == 1 ? 1 : n == 2 ? 2 : (n % 100 >= 3 && n % 100 <= 10) ? 3 : (n % 100 >= 11 && n % 100 <= 99) ? 4 : 5";

pub(crate) fn rule(locale: &str) -> Result<Rule, Error> {
    use Category::{Few, Many, One, Other, Two, Zero};

    let (categories, expression): (&[_], _) = match locale {
        "ja" | "ko" | "zh" | "zh-Hant" => (&[Other], "0"),
        "fr" | "pt" => (&[One, Other], "n > 1"),
        "pl" => (&[One, Few, Many], POLISH),
        "ru" => (&[One, Few, Many], RUSSIAN),
        "ar" => (&[Zero, One, Two, Few, Many, Other], ARABIC),
        "az" | "bg" | "da" | "de" | "en" | "es" | "hu" | "it" | "kk" | "nb" | "nl" | "sv"
        | "tr" | "uz" => (&[One, Other], "n != 1"),
        _ => return Err(Error::UnsupportedLocale(locale.into())),
    };

    Ok(Rule {
        categories,
        expression,
    })
}
