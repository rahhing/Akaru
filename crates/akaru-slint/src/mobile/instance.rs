use std::{convert::Infallible, path::Path, rc::Rc, time::Duration};

use akaru_app::{DeepLink, Route};
use slint::Timer;

use crate::{AppWindow, Session, links, mobile};

pub type InstanceError = Infallible;

pub struct Instance;

impl Instance {
    pub fn acquire(
        _directory: &Path,
        _link: Option<&DeepLink>,
    ) -> Result<Option<Self>, InstanceError> {
        Ok(Some(Self))
    }

    pub fn listen(&self, session: &Session, _ui: &AppWindow, initial: Option<&DeepLink>) {
        if let Some(opened) = mobile::links() {
            links::follow(&session.router, opened);
        }

        let Some(link) = initial.cloned() else {
            return;
        };
        let router = Rc::downgrade(&session.router);

        Timer::single_shot(Duration::ZERO, move || {
            if let Some(router) = router.upgrade() {
                router.open_desktop_route(Route::from(link));
            }
        });
    }
}
