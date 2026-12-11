use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;
use url::Url;

use crate::{
    MetadataError,
    lookup::{LookupMatch, LookupProvider, TitleLookup, text, year},
    sources::path,
};

const MEDIA: [&str; 14] = [
    "Q11424",
    "Q5398426",
    "Q581714",
    "Q63952888",
    "Q202866",
    "Q506240",
    "Q1259759",
    "Q220898",
    "Q24856",
    "Q20650540",
    "Q526877",
    "Q117467246",
    "Q229390",
    "Q1261214",
];
const SERIES: [&str; 6] = [
    "Q5398426",
    "Q581714",
    "Q63952888",
    "Q1259759",
    "Q526877",
    "Q117467246",
];
const HINTS: [&str; 6] = [
    "film",
    "series",
    "anime",
    "television",
    "miniseries",
    "movie",
];

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    search: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    id: String,
    description: Option<String>,
}

#[derive(Deserialize)]
struct Entities {
    #[serde(default)]
    entities: BTreeMap<String, Entity>,
}

#[derive(Default, Deserialize)]
struct Entity {
    #[serde(default)]
    labels: BTreeMap<String, Label>,
    #[serde(default)]
    descriptions: BTreeMap<String, Label>,
    #[serde(default)]
    claims: BTreeMap<String, Vec<Claim>>,
}

#[derive(Deserialize)]
struct Label {
    value: String,
}

#[derive(Deserialize)]
struct Claim {
    mainsnak: Snak,
}

#[derive(Deserialize)]
struct Snak {
    datavalue: Option<Datum>,
}

#[derive(Deserialize)]
struct Datum {
    value: Value,
}

impl Entity {
    fn label(&self) -> Option<String> {
        self.labels
            .get("en")
            .and_then(|label| text(Some(label.value.clone())))
    }

    fn values(&self, property: &str) -> impl Iterator<Item = &Value> {
        self.claims
            .get(property)
            .into_iter()
            .flatten()
            .filter_map(|claim| claim.mainsnak.datavalue.as_ref())
            .map(|datum| &datum.value)
    }

    fn items(&self, property: &str) -> Vec<String> {
        self.values(property)
            .filter_map(|value| value["id"].as_str().map(str::to_owned))
            .collect()
    }

    fn first_string(&self, property: &str) -> Option<String> {
        self.values(property)
            .find_map(|value| value.as_str().map(str::to_owned))
    }

    fn first_time(&self, property: &str) -> Option<u16> {
        self.values(property)
            .filter_map(|value| year(value["time"].as_str()))
            .min()
    }
}

pub(super) async fn search(
    lookup: &TitleLookup,
    query: &str,
) -> Result<Vec<LookupMatch>, MetadataError> {
    let mut url = Url::parse(&lookup.endpoints.wikidata)?;

    url.query_pairs_mut()
        .append_pair("action", "wbsearchentities")
        .append_pair("search", query)
        .append_pair("language", "en")
        .append_pair("uselang", "en")
        .append_pair("type", "item")
        .append_pair("limit", "20")
        .append_pair("format", "json");

    let found: Search = lookup
        .fetch(LookupProvider::Wikidata, url, "application/json")
        .await?;
    let hinted: BTreeSet<String> = found
        .search
        .iter()
        .filter(|found| {
            found.description.as_deref().is_some_and(|description| {
                let description = description.to_ascii_lowercase();

                HINTS.iter().any(|hint| description.contains(hint))
            })
        })
        .map(|found| found.id.clone())
        .collect();
    let ids: Vec<String> = found.search.into_iter().map(|found| found.id).collect();

    if ids.is_empty() {
        return Ok(Vec::new());
    }

    let found = entities(lookup, &ids, "labels|descriptions|claims").await?;
    let media: Vec<(&String, &Entity)> = ids
        .iter()
        .filter_map(|id| Some((id, found.get(id)?)))
        .filter(|(id, entity)| {
            entity
                .items("P31")
                .iter()
                .any(|kind| MEDIA.contains(&kind.as_str()))
                || hinted.contains(*id)
        })
        .collect();
    let related: Vec<String> = media
        .iter()
        .flat_map(|(_, entity)| {
            entity
                .items("P136")
                .into_iter()
                .take(4)
                .chain(entity.items("P272").into_iter().take(1))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(50)
        .collect();
    let labels = if related.is_empty() {
        BTreeMap::new()
    } else {
        entities(lookup, &related, "labels").await?
    };
    let label = |id: &String| labels.get(id).and_then(Entity::label);

    Ok(media
        .into_iter()
        .filter_map(|(id, entity)| {
            let title = entity.label().or_else(|| {
                entity
                    .values("P1476")
                    .find_map(|value| value["text"].as_str().map(str::to_owned))
            })?;
            let original = entity
                .values("P1476")
                .find_map(|value| value["text"].as_str().map(str::to_owned))
                .filter(|original| original != &title);
            let series = entity
                .items("P31")
                .iter()
                .any(|kind| SERIES.contains(&kind.as_str()));
            let poster = entity
                .first_string("P3383")
                .or_else(|| entity.first_string("P18"))
                .and_then(|file| commons(&lookup.endpoints.commons, &file, 500));

            Some(LookupMatch {
                id: id.clone(),
                title,
                original_title: original,
                year: entity
                    .first_time("P577")
                    .or_else(|| entity.first_time("P580")),
                overview: entity
                    .descriptions
                    .get("en")
                    .and_then(|label| text(Some(label.value.clone()))),
                poster,
                backdrop: None,
                genres: entity
                    .items("P136")
                    .iter()
                    .take(4)
                    .filter_map(label)
                    .collect(),
                studio: entity.items("P272").first().and_then(label),
                content_rating: None,
                format: Some(if series { "Series" } else { "Film" }.to_owned()),
                page: Some(format!("https://www.wikidata.org/wiki/{id}")),
            })
        })
        .collect())
}

async fn entities(
    lookup: &TitleLookup,
    ids: &[String],
    props: &str,
) -> Result<BTreeMap<String, Entity>, MetadataError> {
    let mut url = Url::parse(&lookup.endpoints.wikidata)?;

    url.query_pairs_mut()
        .append_pair("action", "wbgetentities")
        .append_pair("ids", &ids.join("|"))
        .append_pair("props", props)
        .append_pair("languages", "en")
        .append_pair("format", "json");

    let found: Entities = lookup
        .fetch(LookupProvider::Wikidata, url, "application/json")
        .await?;

    Ok(found.entities)
}

fn commons(base: &str, file: &str, width: u32) -> Option<String> {
    let mut url = path(base, &[&file.replace(' ', "_")]).ok()?;

    url.query_pairs_mut()
        .append_pair("width", &width.to_string());

    Some(url.to_string())
}
