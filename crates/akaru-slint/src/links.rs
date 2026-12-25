use std::rc::Rc;

use akaru_app::{DeepLink, Route, RouteError};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::router::Router;

const CHOOSE_FIRST: &str = "Choose a profile first, then use the link again.";

pub fn follow(router: &Rc<Router>, mut links: UnboundedReceiver<String>) {
    let router = Rc::downgrade(router);

    let _listener = slint::spawn_local(async move {
        while let Some(link) = links.recv().await {
            let Some(router) = router.upgrade() else {
                return;
            };

            open(&router, &link);
        }
    });
}

fn open(router: &Rc<Router>, link: &str) {
    let ctx = router.context();
    let link = match read(link) {
        Ok(link) => link,
        Err(error) => {
            ctx.toast(&crate::text::explain(&error));
            return;
        }
    };
    let knows_its_profile = match &link {
        DeepLink::Open { profile } => profile.is_some(),
        DeepLink::Play(link) => link.profile.is_some(),
        DeepLink::Invite(_) => true,
        _ => false,
    };

    if knows_its_profile || ctx.app.active_profile().is_some() {
        router.open_desktop_route(Route::from(link));
    } else if link != (DeepLink::Open { profile: None }) {
        ctx.toast(CHOOSE_FIRST);
    }
}

fn read(link: &str) -> Result<DeepLink, RouteError> {
    match DeepLink::parse(link)? {
        DeepLink::ExternalPlayerReturn { .. } => Err(RouteError::Host),
        link => Ok(link),
    }
}

#[cfg(test)]
mod tests {
    use akaru_app::{DeepLink, RouteError};

    use super::read;

    #[test]
    fn only_a_link_to_akaru_is_followed() {
        let long = format!("akaru://open?profile={}", "a".repeat(DeepLink::MAX_LENGTH));

        assert_eq!(read("akaru://open"), Ok(DeepLink::Open { profile: None }));

        for (link, problem) in [
            ("https://example.com/open", RouteError::Scheme),
            ("file:///etc/hosts", RouteError::Scheme),
            ("akaru://settings", RouteError::Host),
            ("akaru://external-player/success/1", RouteError::Host),
            ("akaru://link?invite=1234", RouteError::Invite),
            (&long, RouteError::TooLong),
        ] {
            assert_eq!(read(link), Err(problem), "{link}");
        }
    }
}
