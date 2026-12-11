use std::{future::Future, time::Duration};

use crate::{Item, Page, PageRequest, ServerResult};

pub async fn collect_music_pages<F: Future<Output = ServerResult<Page<Item>>>>(
    mut fetch: impl FnMut(PageRequest) -> F,
) -> ServerResult<Vec<Item>> {
    let mut request = PageRequest {
        offset: 0,
        limit: 100,
    };
    let mut items = Vec::new();

    loop {
        let page = fetch(request).await?;
        let count = u32::try_from(page.items.len()).unwrap_or_default();

        if count == 0 || (page.total.is_none() && items.ends_with(&page.items)) {
            return Ok(items);
        }

        items.extend(page.items);

        let Some(next) = request.offset.checked_add(count) else {
            return Ok(items);
        };

        if page
            .total
            .map_or(count < request.limit, |total| next >= total)
        {
            return Ok(items);
        }

        request.offset = next;
    }
}

pub fn lyrics_as_lrc<'a>(
    lines: impl IntoIterator<Item = (Option<Duration>, &'a str)>,
) -> Option<String> {
    let mut result = String::new();

    for (time, line) in lines {
        if let Some(time) = time {
            let minutes = time.as_secs() / 60;
            let seconds = time.as_secs() % 60;
            let millis = time.subsec_millis();

            result.push_str(&format!("[{minutes:02}:{seconds:02}.{millis:03}]"));
        }

        result.push_str(line);
        result.push('\n');
    }

    (!result.trim().is_empty()).then_some(result)
}
