use std::{cmp::Reverse, collections::BTreeMap};

use scraper::Html;
use serde::{Deserialize, de::IgnoredAny};
use serde_json::value::RawValue;

use super::{Error, Found, Results, WebNovel, search::EXPLICIT_TAGS};

const COVER_WIDTH: &str = "480";
const ALIASES: usize = 8;
const ADAPTATIONS: usize = 4;

#[derive(Deserialize)]
struct Page<'a> {
    #[serde(borrow)]
    data: Vec<&'a RawValue>,
    pagination: Option<Pagination>,
}

#[derive(Deserialize)]
struct Pagination {
    next: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Details {
    data: Series,
}

#[derive(Deserialize)]
struct Suggestion {
    series: Series,
}

#[derive(Deserialize)]
struct Linked {
    id: u32,
    source: Option<Sources>,
}

#[derive(Deserialize)]
struct Series {
    id: u32,
    state: Option<String>,
    merged_with: Option<u32>,
    canonical_url: Option<String>,
    authors: Option<Vec<String>>,
    description: Option<String>,
    published: Option<Published>,
    status: Option<String>,
    content_rating: Option<String>,
    r#type: String,
    original_language: Option<String>,
    rating: Option<f64>,
    rating_count: Option<u32>,
    total_chapters: Option<f64>,
    titles: Option<Vec<Name>>,
    cover: Option<Cover>,
    source: Option<Sources>,
    tags: Option<Vec<Tag>>,
    relationships: Option<Vec<Relation>>,
}

#[derive(Deserialize)]
struct Published {
    start_date: Option<String>,
}

#[derive(Deserialize)]
struct Name {
    language: String,
    title: String,
    #[serde(default)]
    is_primary: bool,
}

#[derive(Deserialize)]
struct Cover {
    url_template: Option<String>,
}

#[derive(Deserialize)]
struct Sources {
    anilist: Option<AniList>,
}

#[derive(Deserialize)]
struct AniList {
    id: Option<u32>,
}

#[derive(Deserialize)]
struct Tag {
    id: u32,
    name: String,
    #[serde(default)]
    is_genre: bool,
    weight: Option<String>,
}

#[derive(Deserialize)]
struct Relation {
    to_series_id: u32,
    relation_type: String,
}

pub(super) fn results(body: &[u8], mature: bool) -> Result<Results, Error> {
    let page: Page = serde_json::from_slice(body)?;

    Ok(Results {
        has_more: page.pagination.is_some_and(|page| page.next.is_some()),
        novels: readable::<Series>(&page.data)
            .filter_map(|series| series.novel(mature))
            .collect(),
    })
}

pub(super) fn similar(body: &[u8], mature: bool) -> Result<Vec<WebNovel>, Error> {
    let page: Page = serde_json::from_slice(body)?;

    Ok(readable::<Suggestion>(&page.data)
        .filter_map(|suggestion| suggestion.series.novel(mature))
        .collect())
}

pub(super) fn details(body: &[u8], mature: bool) -> Result<Found, Error> {
    let series = serde_json::from_slice::<Details>(body)?.data;

    Ok(match (series.state.as_deref(), series.merged_with) {
        (Some("merged"), Some(id)) => Found::Moved(id),
        _ => series
            .novel(mature)
            .map_or(Found::Nothing, |novel| Found::Novel(Box::new(novel))),
    })
}

pub(super) fn anilist_ids(body: &[u8], _mature: bool) -> Result<BTreeMap<u32, u32>, Error> {
    let page: Page = serde_json::from_slice(body)?;

    Ok(readable::<Linked>(&page.data)
        .filter_map(|series| Some((series.id, series.source?.anilist?.id?)))
        .collect())
}

fn readable<'a, T: Deserialize<'a>>(entries: &[&'a RawValue]) -> impl Iterator<Item = T> {
    entries
        .iter()
        .filter_map(|entry| serde_json::from_str(entry.get()).ok())
}

impl Series {
    fn is_allowed(&self, mature: bool) -> bool {
        let rated = match self.content_rating.as_deref() {
            Some("safe") => true,
            Some("suggestive") => mature,
            _ => false,
        };
        let explicit = self
            .tags
            .iter()
            .flatten()
            .any(|tag| EXPLICIT_TAGS.iter().any(|(_, id)| *id == tag.id));

        rated && !explicit
    }

    fn novel(self, mature: bool) -> Option<WebNovel> {
        if self.r#type != "novel" || !self.is_allowed(mature) {
            return None;
        }

        let mut names = names(
            self.titles.unwrap_or_default(),
            self.original_language.as_deref().unwrap_or_default(),
        )
        .into_iter();

        let title = names.next()?;
        let is_complete = self.status.as_deref() == Some("completed");

        Some(WebNovel {
            id: self.id,
            title,
            url: self.canonical_url.unwrap_or_default(),
            cover: self
                .cover
                .and_then(|cover| cover.url_template)
                .map(|address| {
                    address
                        .replace("{width}", COVER_WIDTH)
                        .replace("{format}", "jpg")
                })
                .unwrap_or_default(),
            banner: String::new(),
            description: self.description.as_deref().map(prose).unwrap_or_default(),
            year: self
                .published
                .and_then(|published| published.start_date)
                .and_then(|date| date.split('-').next().map(str::to_owned))
                .unwrap_or_default(),
            score: self
                .rating
                .filter(|rating| *rating > 0.0)
                .map(|rating| format!("{:.1}", rating / 10.0))
                .unwrap_or_default(),
            votes: self.rating_count.unwrap_or_default(),
            genres: genres(self.tags.unwrap_or_default()),
            aliases: names.collect(),
            authors: self.authors.unwrap_or_default(),
            status: self
                .status
                .as_deref()
                .map(status)
                .unwrap_or_default()
                .to_owned(),
            chapters: self
                .total_chapters
                .filter(|chapters| is_complete && *chapters >= 1.0)
                .map(|chapters| chapters as u32),
            anilist: self
                .source
                .and_then(|source| source.anilist)
                .and_then(|anilist| anilist.id),
            adaptations: self
                .relationships
                .unwrap_or_default()
                .into_iter()
                .filter(|relation| relation.relation_type == "adaptation")
                .map(|relation| relation.to_series_id)
                .take(ADAPTATIONS)
                .collect(),
        })
    }
}

fn names(mut titles: Vec<Name>, original: &str) -> Vec<String> {
    let tongue = |language: &str| language.split('-').next().map(str::to_owned);
    let origin = tongue(original);

    let rank = |name: &Name| {
        if name.language == "en" {
            0
        } else if name.language.ends_with("-Latn") {
            1
        } else if tongue(&name.language) == origin {
            2
        } else {
            3
        }
    };

    titles.sort_by_key(|name| (rank(name), !name.is_primary));

    let known = titles.iter().take_while(|name| rank(name) < 3).count();

    titles.truncate(known.max(1));

    let mut names = Vec::<String>::new();

    for name in titles {
        let title = plain_title(&name.title);

        if !title.is_empty()
            && names.len() <= ALIASES
            && !names
                .iter()
                .any(|known| known.to_lowercase() == title.to_lowercase())
        {
            names.push(title.to_owned());
        }
    }

    names
}

fn plain_title(title: &str) -> &str {
    let title = title.trim();

    match title.rsplit_once(" (") {
        Some((name, note)) if note.to_ascii_lowercase().ends_with("novel)") => name.trim_end(),
        _ => title,
    }
}

fn genres(tags: Vec<Tag>) -> Vec<String> {
    let mut genres = tags
        .into_iter()
        .filter(|tag| tag.is_genre)
        .collect::<Vec<_>>();

    genres.sort_by_key(|tag| {
        Reverse(match tag.weight.as_deref() {
            Some("core") => 4,
            Some("defining") => 3,
            Some("recurrent") => 2,
            Some("incidental") => 1,
            _ => 0,
        })
    });

    genres.into_iter().map(|tag| tag.name).collect()
}

fn status(key: &str) -> &'static str {
    match key {
        "completed" => "Complete",
        "releasing" => "Ongoing",
        "hiatus" => "On hiatus",
        "cancelled" => "Cancelled",
        "upcoming" => "Announced",
        _ => "",
    }
}

fn prose(markdown: &str) -> String {
    let mut lines = Vec::new();

    for line in markdown.lines() {
        let line = line.trim_start_matches('#').trim();
        let link = line.find("https://").or_else(|| line.find("http://"));

        if link.is_none() && !opens_the_links(line) {
            if !line.chars().all(|c| matches!(c, '-' | '*' | '_' | '=')) {
                lines.push(line);
            }
            continue;
        }

        let text = &line[..link.unwrap_or_default()];
        let text = text.rsplit_once('[').map_or(text, |(text, _)| text).trim();

        if !text.is_empty() && !text.ends_with(':') {
            lines.push(text);
        }
        if !lines.is_empty() {
            break;
        }
    }

    let text = without_emphasis(&lines.join(" "));

    if ["</", "<br", "&"].iter().any(|mark| text.contains(mark)) {
        words(Html::parse_fragment(&text).root_element().text())
    } else {
        words([text.as_str()])
    }
}

fn words<'a>(text: impl IntoIterator<Item = &'a str>) -> String {
    text.into_iter()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn opens_the_links(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    let heading = line.trim_matches(['*', '_', ' ', '[', ':']);

    matches!(
        heading,
        "links" | "original novel" | "official english" | "raws"
    ) || ["original web", "official translation", "color="]
        .iter()
        .any(|start| heading.starts_with(start))
}

fn without_emphasis(text: &str) -> String {
    let mut plain = ["[b]", "[/b]", "[i]", "[/i]", "[u]", "[/u]"]
        .into_iter()
        .fold(text.to_owned(), |text, markup| text.replace(markup, ""));
    let mut before = None;
    let mut after = plain.chars().skip(1).collect::<Vec<_>>().into_iter();

    plain.retain(|c| {
        let next = after.next();
        let inside_a_word = before.is_some_and(char::is_alphanumeric)
            && next.is_some_and(|next: char| next.is_alphanumeric());

        before = Some(c);
        c != '*' || inside_a_word
    });
    plain
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{WebNovel, anilist_ids, details, names, prose, results, similar};
    use crate::mangabaka::{Found, search::EXPLICIT_TAGS};

    fn record() -> Value {
        json!({
            "id": 51, "state": "active", "merged_with": null, "type": "novel",
            "canonical_url": "https://mangabaka.org/novel/51/The-Quiet-Spire",
            "authors": ["Cloud"], "description": "A *lost* **tower** &amp; a key.\n\n(Source: Press)",
            "published": {"start_date": "2023-04-01", "end_date": null},
            "status": "completed", "content_rating": "safe", "original_language": "ko",
            "rating": 86.4, "rating_count": 18, "total_chapters": 109,
            "titles": [
                {"language": "ko", "title": "고요한 첨탑", "is_primary": true},
                {"language": "en", "title": "Still Towers", "is_primary": false},
                {"language": "en", "title": "The Quiet Spire (Web Novel)", "is_primary": true},
                {"language": "ko-Latn", "title": "Goyohan Cheomtap", "is_primary": true},
                {"language": "fr", "title": "La Flèche", "is_primary": true}
            ],
            "cover": {"url_template": "https://cdn.example.invalid/w{width}/spire.{format}"},
            "source": {"anilist": {"id": 7}},
            "tags": [
                {"id": 6, "name": "Comedy", "is_genre": true, "weight": "incidental"},
                {"id": 94, "name": "Isekai", "is_genre": false, "weight": "core"},
                {"id": 36, "name": "Fantasy", "is_genre": true, "weight": "defining"}
            ],
            "relationships": [
                {"to_series_id": 90, "relation_type": "adaptation"},
                {"to_series_id": 91, "relation_type": "side_story"}
            ]
        })
    }

    fn list(entries: Value, next: Value) -> Vec<u8> {
        json!({"status": 200, "pagination": {"count": 9, "next": next}, "data": entries})
            .to_string()
            .into_bytes()
    }

    fn novel(changes: Value) -> Option<WebNovel> {
        let mut entry = record();

        for (key, value) in changes.as_object().unwrap() {
            entry[key] = value.clone();
        }

        results(&list(json!([entry]), Value::Null), false)
            .unwrap()
            .novels
            .pop()
    }

    #[test]
    fn a_novel_keeps_what_a_page_shows() {
        let spire = novel(json!({})).unwrap();

        assert_eq!(
            spire,
            WebNovel {
                id: 51,
                title: "The Quiet Spire".into(),
                url: "https://mangabaka.org/novel/51/The-Quiet-Spire".into(),
                cover: "https://cdn.example.invalid/w480/spire.jpg".into(),
                description: "A lost tower & a key. (Source: Press)".into(),
                year: "2023".into(),
                score: "8.6".into(),
                votes: 18,
                genres: vec!["Fantasy".into(), "Comedy".into()],
                aliases: vec![
                    "Still Towers".into(),
                    "Goyohan Cheomtap".into(),
                    "고요한 첨탑".into()
                ],
                authors: vec!["Cloud".into()],
                status: "Complete".into(),
                chapters: Some(109),
                anilist: Some(7),
                adaptations: vec![90],
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_novel_without_facts_is_still_a_novel() {
        let bare = novel(json!({
            "authors": null, "description": null, "published": null, "status": "unknown",
            "rating": null, "rating_count": null, "total_chapters": null, "cover": null,
            "source": null, "tags": null, "relationships": null, "canonical_url": null
        }))
        .unwrap();

        assert_eq!(
            bare,
            WebNovel {
                id: 51,
                title: "The Quiet Spire".into(),
                aliases: bare.aliases.clone(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn chapters_are_counted_once_a_story_has_ended() {
        let ongoing = novel(json!({"status": "releasing"})).unwrap();

        assert_eq!(ongoing.status, "Ongoing");
        assert_eq!(ongoing.chapters, None);
    }

    #[test]
    fn unsafe_results_are_filtered_even_if_returned_by_the_server() {
        for (name, id) in EXPLICIT_TAGS {
            let tags = json!([{"id": id, "name": name, "is_genre": true, "weight": "core"}]);

            assert!(novel(json!({"tags": tags})).is_none(), "{name}");
        }

        for (rating, general, mature) in [
            (json!("safe"), 1, 1),
            (json!("suggestive"), 0, 1),
            (json!("erotica"), 0, 0),
            (json!("pornographic"), 0, 0),
            (Value::Null, 0, 0),
        ] {
            let mut entry = record();

            entry["content_rating"] = rating;

            let body = list(json!([entry]), Value::Null);

            assert_eq!(results(&body, false).unwrap().novels.len(), general);
            assert_eq!(results(&body, true).unwrap().novels.len(), mature);
        }
    }

    #[test]
    fn an_unreadable_entry_does_not_hide_the_others() {
        let mut comic = record();

        comic["type"] = json!("manhwa");

        let body = list(
            json!([{"id": "seven"}, comic, record()]),
            json!("https://api.example.invalid/2"),
        );
        let found = results(&body, false).unwrap();

        assert_eq!(found.novels.len(), 1);
        assert!(found.has_more);
        assert!(
            !results(&list(json!([]), Value::Null), false)
                .unwrap()
                .has_more
        );
    }

    #[test]
    fn a_merged_novel_leads_to_the_one_that_replaced_it() {
        let mut entry = record();
        let read = |entry: &Value| {
            let body = json!({"status": 200, "data": entry}).to_string();

            details(body.as_bytes(), false).unwrap()
        };

        assert!(matches!(read(&entry), Found::Novel(novel) if novel.id == 51));

        entry["state"] = json!("merged");
        entry["merged_with"] = json!(52);

        assert_eq!(read(&entry), Found::Moved(52));

        entry["state"] = json!("active");
        entry["type"] = json!("manga");

        assert_eq!(read(&entry), Found::Nothing);
    }

    #[test]
    fn similar_novels_and_linked_ids_are_read_from_their_own_shapes() {
        let alike = list(
            json!([{"score": 0.4, "shared_tags": [], "series": record()}]),
            Value::Null,
        );
        let linked = list(
            json!([
                {"id": 90, "source": {"anilist": {"id": 3}}},
                {"id": 91, "source": {"anilist": {"id": null}}}
            ]),
            Value::Null,
        );

        assert_eq!(similar(&alike, false).unwrap()[0].id, 51);
        assert_eq!(
            anilist_ids(&linked, false)
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            [(90, 3)]
        );
    }

    #[test]
    fn a_title_is_read_in_english_before_any_other_language() {
        let pick = |titles: Value, original: &str| {
            names(serde_json::from_value(titles).unwrap(), original)
                .into_iter()
                .next()
                .unwrap_or_default()
        };

        for (titles, title) in [
            (json!([{"language": "zh", "title": "难"}]), "难"),
            (
                json!([{"language": "zh", "title": "难"}, {"language": "zh-Latn", "title": "Nan"}]),
                "Nan",
            ),
            (
                json!([{"language": "ru", "title": "Башня"}, {"language": "zh-Hans", "title": "难"}]),
                "难",
            ),
            (json!([{"language": "ru", "title": "Башня"}]), "Башня"),
            (json!([]), ""),
        ] {
            assert_eq!(pick(titles, "zh-Hans-CN"), title);
        }
    }

    #[test]
    fn prose_survives_link_lists_wherever_they_stand() {
        for text in [
            "A bird returns.\n**Original Novel:**  \n[Read](https://example.invalid)",
            "A bird returns. [Original Web Novel](https://example.invalid)",
            "A bird returns.\n[color=red] **  Links **  [/color]",
            "A bird returns.\n---\nRaws: https://example.invalid",
            "[Original](https://example.invalid)\n\n**Official English:**\n\nA bird returns.",
            "## A *bird* returns.",
        ] {
            assert_eq!(prose(text), "A bird returns.", "{text}");
        }
    }

    #[test]
    fn brackets_stars_and_angles_inside_a_story_stay() {
        for text in [
            "[You have devoured a skill.] He laughs.",
            "What the h*ck is <Sherlock Holmes> to her?",
        ] {
            assert_eq!(prose(text), text);
        }
    }
}
