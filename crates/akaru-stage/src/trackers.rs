use serde_json::json;

use crate::{
    hall::{Answer, Asked},
    words::{EPISODES, SERIES},
};

pub(crate) fn answer(asked: &Asked) -> Answer {
    Answer::Json(match asked.parts().as_slice() {
        ["v2", "anime", id] => json!({
            "id": id.parse::<u32>().unwrap_or(0),
            "title": SERIES,
            "num_episodes": EPISODES.len(),
            "my_list_status": {"status": "watching", "num_episodes_watched": 0},
        }),
        parts if parts.contains(&"users") => json!({"data": [], "paging": {}}),
        _ => json!({}),
    })
}
