use serde_json::Value;

use crate::{
    TrackerClient, TrackerError, TrackerService,
    transport::{RequestBody, check_status, decode},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccountHistoryTotals {
    pub titles: Option<u64>,
    pub movies: Option<u64>,
    pub episodes: Option<u64>,
    pub minutes: Option<u64>,
}

impl TrackerClient {
    pub async fn account_history_totals(&self) -> Result<AccountHistoryTotals, TrackerError> {
        let route = match self.service() {
            TrackerService::Trakt => "users/me/stats",
            TrackerService::Simkl => "sync/all-items",
            TrackerService::Mdblist => "user/stats",
            service => return Err(TrackerError::Unsupported(service)),
        };
        let response = self.request("GET", route, &[], RequestBody::Empty).await?;
        let response = check_status(response)?;
        let value: Value = decode(&response)?;
        totals(self.service(), &value).ok_or(TrackerError::HistoryStatsPayload)
    }
}

fn totals(service: TrackerService, data: &Value) -> Option<AccountHistoryTotals> {
    let add = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
    };
    let result = match service {
        TrackerService::Trakt => AccountHistoryTotals {
            titles: add(
                data["movies"]["watched"].as_u64(),
                data["shows"]["watched"].as_u64(),
            ),
            movies: data["movies"]["plays"].as_u64(),
            episodes: data["episodes"]["plays"].as_u64(),
            minutes: add(
                data["movies"]["minutes"].as_u64(),
                data["episodes"]["minutes"].as_u64(),
            ),
        },
        TrackerService::Simkl => {
            let movie_rows = data["movies"].as_array();
            let show_rows = data["shows"].as_array();
            let anime_rows = data["anime"].as_array();
            let count = |rows: &Vec<Value>| {
                rows.iter()
                    .filter(|value| {
                        value["status"] == "completed"
                            || value["last_watched_at"].as_str().is_some()
                    })
                    .count() as u64
            };
            let episodes = |rows: &Vec<Value>| {
                rows.iter()
                    .filter_map(|row| row["watched_episodes_count"].as_u64())
                    .fold(0_u64, u64::saturating_add)
            };
            AccountHistoryTotals {
                titles: add(
                    movie_rows.map(count),
                    add(show_rows.map(count), anime_rows.map(count)),
                ),
                movies: movie_rows.map(count),
                episodes: add(show_rows.map(episodes), anime_rows.map(episodes)),
                minutes: None,
            }
        }
        TrackerService::Mdblist => {
            let data = data.get("stats").unwrap_or(data);
            AccountHistoryTotals {
                titles: data["total_watched"].as_u64(),
                movies: data["movies_watched"]
                    .as_u64()
                    .or_else(|| data["movies"]["watched"].as_u64()),
                episodes: data["episodes_watched"]
                    .as_u64()
                    .or_else(|| data["episodes"]["watched"].as_u64()),
                minutes: data["minutes_watched"].as_u64(),
            }
        }
        TrackerService::Mal => return None,
    };
    (result != AccountHistoryTotals::default()).then_some(result)
}
