use std::{collections::BTreeMap, path::Path};

use akaru_net::{ClientProfile, ScopedClient};
use serde::Deserialize;
use tokio::sync::Semaphore;

use super::{
    Aired, CACHE_LIFETIME, STALE_LIFETIME, SchedulePage, Title, anilist_discover_document, save,
    saved_schedule,
};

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

fn request(start: i64, end: i64) -> Vec<u8> {
    let mut query = String::from("query Schedule($since:Int,$until:Int){");

    for page in 1..=8 {
        query.push_str(&format!("p{page}:Page(page:{page},perPage:50)"));
        query.push_str("{airingSchedules(airingAt_greater:$since,airingAt_lesser:$until,sort:TIME){episode airingAt media{...scheduledMedia}}}");
    }
    query.push_str("} fragment scheduledMedia on Media {id type countryOfOrigin format isAdult popularity title{userPreferred english romaji} coverImage{extraLarge large} bannerImage episodes}");
    serde_json::to_vec(&serde_json::json!({
        "query": query, "variables": { "since": start - 1, "until": end }
    }))
    .unwrap_or_default()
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
        let age = std::fs::metadata(&path)
            .ok()
            .and_then(|meta| meta.modified().ok()?.elapsed().ok());
        let cached = age
            .filter(|age| *age <= STALE_LIFETIME)
            .and_then(|_| read(&std::fs::read(&path).ok()?));

        if age.is_some_and(|age| age <= CACHE_LIFETIME)
            && let Some(rows) = cached
        {
            entries.extend(rows);
            continue;
        }
        if available {
            if let Some(body) = fetch(request(start, end)).await
                && let Some(rows) = read(&body)
            {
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
