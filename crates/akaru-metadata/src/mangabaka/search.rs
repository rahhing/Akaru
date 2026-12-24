use url::form_urlencoded::Serializer;

const WEB_NOVEL: u32 = 427;
const PER_LIST: u32 = 50;
const PER_QUERY: u32 = 24;
const GENRES: [(&str, u32); 22] = [
    ("Action", 39),
    ("Adventure", 37),
    ("Boys Love", 180),
    ("Comedy", 6),
    ("Drama", 31),
    ("Ecchi", 21),
    ("Fantasy", 36),
    ("Girls Love", 4),
    ("Historical", 45),
    ("Horror", 44),
    ("Mahou Shoujo", 17),
    ("Martial Arts", 29),
    ("Mecha", 11),
    ("Music", 27),
    ("Mystery", 32),
    ("Psychological", 18),
    ("Romance", 9),
    ("Sci-Fi", 1),
    ("Slice of Life", 7),
    ("Sports", 30),
    ("Supernatural", 22),
    ("Thriller", 19),
];

pub(super) const EXPLICIT_TAGS: [(&str, u32); 5] = [
    ("Adult", 46),
    ("Hentai", 10),
    ("Lolicon", 28),
    ("Shotacon", 35),
    ("Smut", 41),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Genre(u32);

impl Genre {
    pub fn named(name: &str) -> Option<Self> {
        GENRES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, tag)| Self(*tag))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Week,
    Month,
    Popular,
    Rating,
    Newest,
    Match,
}

impl Order {
    const fn key(self) -> &'static str {
        match self {
            Self::Week => "trending_7d",
            Self::Month => "trending_30d",
            Self::Popular => "popularity_asc",
            Self::Rating => "score_desc",
            Self::Newest => "published_start_date_desc",
            Self::Match => "relevance_desc",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Korean,
    Chinese,
    Japanese,
}

impl Origin {
    const fn languages(self) -> &'static [&'static str] {
        match self {
            Self::Korean => &["ko"],
            Self::Chinese => &[
                "zh",
                "zh-Hans",
                "zh-Hans-CN",
                "zh-Hant",
                "zh-Hant-HK",
                "zh-Hant-TW",
            ],
            Self::Japanese => &["ja"],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub order: Order,
    pub origin: Option<Origin>,
    pub genre: Option<Genre>,
    pub query: String,
    pub page: u32,
}

impl Search {
    pub(super) fn path(&self, mature: bool) -> String {
        let text = self.query.trim();
        let limit = if text.is_empty() { PER_LIST } else { PER_QUERY };

        let mut path = Question::new("search");

        path.ask("type", "novel")
            .ask("tag", WEB_NOVEL)
            .ask("sort_by", self.order.key())
            .ask("limit", limit)
            .ask("page", self.page.max(1));

        if let Some(tag) = self.genre {
            path.ask("tag", tag.0);
        }
        for language in self.origin.into_iter().flat_map(Origin::languages) {
            path.ask("original_language", language);
        }
        if self.order == Order::Newest {
            path.ask("status_not", "upcoming");
        }
        if !text.is_empty() {
            path.ask("q", text);
        }

        path.safe(mature).full()
    }
}

pub(super) struct Question(Serializer<'static, String>);

impl Question {
    pub(super) fn new(what: &str) -> Self {
        let path = format!("{what}?");
        let start = path.len();

        Self(Serializer::for_suffix(path, start))
    }

    pub(super) fn ask(&mut self, name: &str, value: impl ToString) -> &mut Self {
        self.0.append_pair(name, &value.to_string());
        self
    }

    pub(super) fn safe(mut self, mature: bool) -> Self {
        self.ask("content_rating", "safe");
        if mature {
            self.ask("content_rating", "suggestive");
        }
        for (_, tag) in EXPLICIT_TAGS {
            self.ask("tag_not", tag);
        }
        self
    }

    pub(super) fn full(mut self) -> String {
        self.ask("schema", "full");
        self.plain()
    }

    pub(super) fn plain(mut self) -> String {
        self.0.finish()
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::{EXPLICIT_TAGS, Genre, Order, Origin, Search};

    fn asked(search: &Search, mature: bool) -> Vec<(String, String)> {
        let path = search.path(mature);

        assert!(path.starts_with("search?"));

        Url::parse(&format!("https://example.invalid/{path}"))
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect()
    }

    fn values<'a>(pairs: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        pairs
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn a_list_asks_for_its_order_genre_language_and_page() {
        let pairs = asked(
            &Search {
                order: Order::Month,
                origin: Some(Origin::Korean),
                genre: Genre::named("Fantasy"),
                page: 2,
                ..Search::default()
            },
            false,
        );

        assert_eq!(values(&pairs, "type"), ["novel"]);
        assert_eq!(values(&pairs, "tag"), ["427", "36"]);
        assert_eq!(values(&pairs, "sort_by"), ["trending_30d"]);
        assert_eq!(values(&pairs, "original_language"), ["ko"]);
        assert_eq!(values(&pairs, "page"), ["2"]);
        assert_eq!(values(&pairs, "limit"), ["50"]);
        assert_eq!(values(&pairs, "q"), Vec::<&str>::new());
        assert_eq!(values(&pairs, "status_not"), Vec::<&str>::new());
    }

    #[test]
    fn words_are_escaped_and_sorted_by_how_well_they_match() {
        let pairs = asked(
            &Search {
                order: Order::Match,
                query: " Spire & Sea? ".into(),
                ..Search::default()
            },
            false,
        );

        assert_eq!(values(&pairs, "q"), ["Spire & Sea?"]);
        assert_eq!(values(&pairs, "sort_by"), ["relevance_desc"]);
        assert_eq!(values(&pairs, "page"), ["1"]);
    }

    #[test]
    fn explicit_novels_are_never_asked_for() {
        let excluded = EXPLICIT_TAGS.map(|(_, tag)| tag.to_string());

        for (mature, ratings) in [(false, vec!["safe"]), (true, vec!["safe", "suggestive"])] {
            let pairs = asked(&Search::default(), mature);

            assert_eq!(values(&pairs, "content_rating"), ratings);
            assert_eq!(values(&pairs, "tag_not"), excluded);
        }
    }

    #[test]
    fn announced_novels_are_not_new_ones() {
        let search = Search {
            order: Order::Newest,
            ..Search::default()
        };

        assert_eq!(values(&asked(&search, false), "status_not"), ["upcoming"]);
    }
}
