use std::{
    collections::BTreeMap,
    ops::RangeInclusive,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

use akaru_net::{ClientProfile, ScopedClient};
use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::sync::Semaphore;

use super::{
    Aired, CACHE_LIFETIME, STALE_LIFETIME, SchedulePage, Title, anilist_discover_document, save,
    saved_schedule,
};

const PAGE_ROWS: usize = 50;
const USUAL_PAGES: usize = 2;
const LAST_PAGE: usize = 8;

pub(super) fn airings(pages: impl IntoIterator<Item = SchedulePage>) -> Vec<Aired> {
    let mut schedule_seen = std::collections::HashSet::new();

    let mut scheduled = pages
        .into_iter()
        .flat_map(|page| page.airing_schedules)
        .flatten()
        .filter_map(|row| {
            let item = row.media?;

            if item.is_adult
                || item.kind.as_deref() != Some("ANIME")
                || item.country_of_origin.as_deref() != Some("JP")
                || item.format.as_deref() == Some("TV_SHORT")
                || !schedule_seen.insert((item.id, row.episode, row.airing_at))
            {
                return None;
            }
            Some(Aired {
                title: Title::from(item),
                episode: row.episode,
                aired_at: row.airing_at,
            })
        })
        .collect::<Vec<_>>();

    scheduled.sort_by_key(|row| row.aired_at);

    scheduled
}

#[derive(Deserialize)]
struct Week {
    data: BTreeMap<String, SchedulePage>,
    #[serde(default)]
    errors: Vec<super::RemoteError>,
}

fn read(body: &[u8]) -> Option<Vec<Aired>> {
    let week = serde_json::from_slice::<Week>(body).ok()?;
    (week.errors.is_empty() && !week.data.is_empty()).then(|| airings(week.data.into_values()))
}

fn page_name(page: usize) -> String {
    format!("p{page}")
}

fn request(start: i64, end: i64, pages: RangeInclusive<usize>) -> Vec<u8> {
    let mut query = String::from("query Schedule($since:Int,$until:Int){");

    for page in pages {
        query.push_str(&format!(
            "{}:Page(page:{page},perPage:{PAGE_ROWS})",
            page_name(page)
        ));
        query.push_str("{airingSchedules(airingAt_greater:$since,airingAt_lesser:$until,sort:TIME){episode airingAt media{...scheduledMedia}}}");
    }
    query.push_str("} fragment scheduledMedia on Media {id type countryOfOrigin format isAdult popularity title{userPreferred english romaji} coverImage{extraLarge large} bannerImage episodes}");
    serde_json::to_vec(&serde_json::json!({
        "query": query, "variables": { "since": start - 1, "until": end }
    }))
    .unwrap_or_default()
}

async fn whole_week<Fut: Future<Output = Option<Vec<u8>>>>(
    start: i64,
    end: i64,
    fetch: impl Fn(Vec<u8>) -> Fut,
) -> Option<(Vec<u8>, Vec<Aired>)> {
    let mut data = Map::new();
    let mut pages = 1..=USUAL_PAGES;

    loop {
        let last = *pages.end();
        let body = fetch(request(start, end, pages)).await?;

        read(&body)?;

        let Value::Object(mut answer) = serde_json::from_slice(&body).ok()? else {
            return None;
        };
        let Some(Value::Object(part)) = answer.remove("data") else {
            return None;
        };
        let full = part
            .get(&page_name(last))
            .and_then(|page| page["airingSchedules"].as_array())
            .is_some_and(|rows| rows.len() >= PAGE_ROWS);

        data.extend(part);
        if !full || last >= LAST_PAGE {
            let body = serde_json::to_vec(&serde_json::json!({ "data": data })).ok()?;
            let rows = read(&body)?;

            return Some((body, rows));
        }
        pages = last + 1..=last + 1;
    }
}

pub(crate) async fn weeks(
    directory: &Path,
    ranges: &[(i64, i64)],
    online: bool,
) -> (Vec<Aired>, bool) {
    let client = online
        .then(|| ScopedClient::new(ClientProfile::default()).ok())
        .flatten();
    let client = client.as_ref();

    weeks_with(directory, ranges, client.is_some(), |body| async move {
        anilist_discover_document(client?, body).await.ok()
    })
    .await
}

async fn weeks_with<Fut: Future<Output = Option<Vec<u8>>>>(
    directory: &Path,
    ranges: &[(i64, i64)],
    online: bool,
    fetch: impl Fn(Vec<u8>) -> Fut,
) -> (Vec<Aired>, bool) {
    static LOAD: Semaphore = Semaphore::const_new(1);

    let saved = saved_schedule(directory).unwrap_or_default();
    let mut entries = Vec::new();
    let mut missing = false;
    let mut available = online;

    for &(start, end) in ranges {
        let covered = saved.schedule_available
            && saved
                .scheduled
                .first()
                .is_some_and(|row| row.aired_at <= start)
            && saved
                .scheduled
                .last()
                .is_some_and(|row| row.aired_at >= end);
        let discover = || {
            saved
                .scheduled
                .iter()
                .filter(|row| (start..end).contains(&row.aired_at))
                .cloned()
        };

        if covered {
            entries.extend(discover());
            continue;
        }

        let path = directory.join(format!("anilist-week-{start}-{end}.json"));
        let _slot = if available {
            LOAD.acquire().await.ok()
        } else {
            None
        };
        let saved_at = std::fs::metadata(&path)
            .ok()
            .and_then(|meta| meta.modified().ok());
        let age = saved_at.and_then(|time| time.elapsed().ok());
        let ended = u64::try_from(end)
            .ok()
            .map(|end| UNIX_EPOCH + Duration::from_secs(end));

        let final_answer = saved_at.zip(ended).is_some_and(|(saved, end)| saved >= end);
        let lifetime = if final_answer {
            STALE_LIFETIME
        } else {
            CACHE_LIFETIME
        };
        let cached = age
            .filter(|age| *age <= STALE_LIFETIME)
            .and_then(|_| read(&std::fs::read(&path).ok()?));

        if age.is_some_and(|age| age <= lifetime)
            && let Some(rows) = cached
        {
            entries.extend(rows);
            continue;
        }
        if available {
            if let Some((body, rows)) = whole_week(start, end, &fetch).await {
                save(directory, &path, &body);
                entries.extend(rows);
                continue;
            }
            available = false;
        }
        missing = true;
        entries.extend(discover());
        entries.extend(cached.into_iter().flatten());
    }

    (entries, missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn concurrent_months_share_discover_coverage_and_fetch_each_missing_week_once() {
        let dir = tempfile::tempdir().unwrap();
        let body = br#"{"data":{"trending":{"media":[]},"aired":{"airingSchedules":[]},"airing1":{"airingSchedules":[
          {"airingAt":90,"episode":1,"media":{"type":"ANIME","id":9,"countryOfOrigin":"JP","title":{"english":"First"}}},
          {"airingAt":105,"episode":2,"media":{"type":"ANIME","id":9,"countryOfOrigin":"JP","title":{"english":"First"}}},
          {"airingAt":210,"episode":3,"media":{"type":"ANIME","id":9,"countryOfOrigin":"JP","title":{"english":"First"}}}
        ]}}}"#;

        std::fs::write(dir.path().join(super::super::CACHE_FILE), body).unwrap();

        let calls = std::cell::Cell::new(0);
        let calls = &calls;
        let fetch = |body: Vec<u8>| async move {
            let query: serde_json::Value = serde_json::from_slice(&body).unwrap();

            assert_eq!(query["variables"]["since"], 199);
            assert_eq!(query["variables"]["until"], 300);

            calls.set(calls.get() + 1);
            tokio::task::yield_now().await;
            Some(br#"{"data":{"p1":{"airingSchedules":[]}}}"#.to_vec())
        };
        let load = || weeks_with(dir.path(), &[(100, 200), (200, 300)], true, fetch);
        let (one, two) = tokio::join!(load(), load());

        assert_eq!(calls.get(), 1);
        for (events, missing) in [one, two] {
            assert!(!missing);
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].aired_at, 105);
        }
    }

    #[tokio::test]
    async fn a_busy_week_asks_only_for_the_pages_it_has() {
        const NOW: i64 = 4_000_000_000;

        let dir = tempfile::tempdir().unwrap();
        let asked = std::cell::RefCell::new(Vec::new());
        let asked = &asked;
        let fetch = |body: Vec<u8>| async move {
            let query: Value = serde_json::from_slice(&body).unwrap();
            let query = query["query"].as_str().unwrap();
            let mut data = Map::new();

            for (page, rows) in [(1, 50), (2, 50), (3, 6), (4, 0)] {
                if !query.contains(&format!("p{page}:Page(page:{page},")) {
                    continue;
                }

                let rows: Vec<_> = (0..rows)
                    .map(|row| {
                        serde_json::json!({
                            "airingAt": NOW + 1, "episode": 1,
                            "media": {
                                "type": "ANIME", "id": page * 100 + row,
                                "countryOfOrigin": "JP", "title": { "english": "Show" }
                            }
                        })
                    })
                    .collect();

                asked.borrow_mut().push(page);
                data.insert(
                    page_name(page),
                    serde_json::json!({ "airingSchedules": rows }),
                );
            }
            serde_json::to_vec(&serde_json::json!({ "data": data })).ok()
        };
        let range = [(NOW, NOW + 7 * 86400)];

        let (rows, missing) = weeks_with(dir.path(), &range, true, fetch).await;

        assert!(!missing);
        assert_eq!(rows.len(), 106);
        assert_eq!(asked.take(), [1, 2, 3]);

        let (rows, missing) = weeks_with(dir.path(), &range, true, fetch).await;

        assert!(!missing);
        assert_eq!(rows.len(), 106);
        assert!(asked.take().is_empty());
    }

    #[tokio::test]
    async fn a_week_saved_after_it_ended_stays_fresh() {
        const END: i64 = 1_700_000_000;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("anilist-week-100-{END}.json"));
        let saved = std::time::SystemTime::now() - CACHE_LIFETIME - Duration::from_secs(60);

        std::fs::write(&path, br#"{"data":{"p1":{"airingSchedules":[]}}}"#).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(saved)
            .unwrap();

        let (_, missing) = weeks_with(dir.path(), &[(100, END)], true, |_| async {
            panic!("a finished week never changes")
        })
        .await;

        assert!(!missing);
    }

    #[tokio::test]
    async fn weekly_schedule_reuses_fresh_cache_and_filters_adult_titles() {
        let dir = tempfile::tempdir().unwrap();
        let body = br#"{"data":{"p1":{"airingSchedules":[
          {"airingAt":101,"episode":3,"media":{"type":"ANIME","id":9,"countryOfOrigin":"JP","title":{"english":"Safe"},"popularity":250}},
          {"airingAt":102,"episode":1,"media":{"type":"ANIME","id":10,"countryOfOrigin":"JP","title":{"english":"Excluded"},"isAdult":true}}
        ]}}}"#;

        std::fs::write(dir.path().join("anilist-week-100-200.json"), body).unwrap();

        let (rows, missing) = weeks(dir.path(), &[(100, 200)], false).await;

        assert!(!missing);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title.popularity, 250);
        assert!(read(br#"{"data":{},"errors":[{"message":"Unavailable"}]}"#).is_none());
    }
}
