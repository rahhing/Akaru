use std::rc::Rc;

use super::Router;
use crate::navigation::Page;

impl Router {
    pub fn open_desktop_route(self: &Rc<Self>, mut route: akaru_app::Route) {
        let reference = match &route {
            akaru_app::Route::Open { profile } => profile.clone(),
            akaru_app::Route::Play { link } => link.profile.clone(),
            _ => None,
        };
        let Some(reference) = reference else {
            self.show_desktop_page(route, false);
            return;
        };
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.ctx.spawn(
            async move {
                let profiles = app.list_profiles().await?;
                let Some(profile) = akaru_app::resolve_link_profile(&profiles, &reference) else {
                    return Ok(None);
                };
                let active = app
                    .active_profile()
                    .is_some_and(|active| active.id == profile.id);

                if !active {
                    app.switch_profile(profile.id.clone(), None).await?;
                }

                Ok::<_, akaru_app::ProfileError>(Some((profile.id.clone(), !active)))
            },
            move |result| {
                let Some(router) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(Some((profile, switched))) => {
                        if let akaru_app::Route::Play { link } = &mut route {
                            link.profile = Some(profile.to_string());
                        }

                        router.show_desktop_page(route, switched);
                    }
                    Ok(None) => router
                        .ctx
                        .toast("That link is for a profile that isn’t on this device."),
                    Err(akaru_app::ProfileError::PinRequired(_)) => {
                        router.open(Page::Profiles);
                        router
                            .ctx
                            .toast("Open that profile first, then use the link again.");
                    }
                    Err(error) => router.ctx.toast(&crate::text::explain(&error)),
                }
            },
        );
    }

    fn show_desktop_page(&self, route: akaru_app::Route, switched: bool) {
        match Page::from_route(route) {
            Ok(page) if switched => self.reset(page),
            Ok(page) => self.open(page),
            Err(error) => self.ctx.toast(&crate::text::explain(&error)),
        }
    }
}
