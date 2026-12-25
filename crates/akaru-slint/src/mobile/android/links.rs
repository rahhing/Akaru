use std::sync::OnceLock;

use akaru_app::DeepLink;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::java;

const LONGEST: usize = DeepLink::MAX_LENGTH + 1;

static LINKS: OnceLock<UnboundedSender<String>> = OnceLock::new();

pub fn links() -> Option<UnboundedReceiver<String>> {
    let (arrive, links) = unbounded_channel();

    LINKS.set(arrive).ok()?;
    came_back();

    Some(links)
}

pub fn came_back() {
    if let Some(links) = LINKS.get()
        && let Some(link) = opened_link()
    {
        let _heard = links.send(link);
    }
}

fn opened_link() -> Option<String> {
    java::with_akaru(|env, activity| {
        let link = activity.take_link(env, LONGEST as i32)?;

        if link.is_null() {
            return Ok(None);
        }

        Ok(Some(link.try_to_string(env)?))
    })
    .inspect_err(|error| eprintln!("akaru-slint: links: {error}"))
    .ok()
    .flatten()
}
