use std::rc::Rc;

use akaru_app::{PresenceMedia, PresencePreferences};
use slint::ComponentHandle;

use crate::{AppWindow, DiscordData, pages::Context};

impl Context {
    pub fn load_presence(&self, ui: &AppWindow, preferences: PresencePreferences) {
        self.presence.clear();
        ui.global::<DiscordData>().set_saving(false);

        let private = self.app.private_media();

        if let Err(error) = &private
            && preferences.discord
        {
            self.toast(&format!(
                "Discord sharing is paused. {}",
                crate::text::explain(error)
            ));
        }
        self.presence.set_private(private.ok());
        self.configure_presence(ui, preferences);
    }

    pub fn configure_presence(&self, ui: &AppWindow, preferences: PresencePreferences) {
        let enabled = preferences.discord && self.presence.private.borrow().is_some();

        ui.global::<DiscordData>().set_enabled(enabled);
        self.presence.share_reading(preferences.reading);
        self.presence.share_cover_art(preferences.cover_art);
        self.presence.enable(enabled);
    }

    pub fn bind_privacy(self: &Rc<Self>, ui: &AppWindow, media: PresenceMedia) {
        let data = ui.global::<DiscordData>();
        let weak = Rc::downgrade(self);

        data.set_hidden(self.presence.hidden(&media));
        data.set_bound(true);
        data.on_toggle(move || {
            let Some(ctx) = weak.upgrade() else { return };
            let Some(ui) = ctx.ui.upgrade() else { return };

            ctx.toggle_privacy(&media);
            ui.global::<DiscordData>()
                .set_hidden(ctx.presence.hidden(&media));
        });
    }

    pub fn toggle_privacy(self: &Rc<Self>, media: &PresenceMedia) {
        let Some(ui) = self.ui.upgrade() else { return };
        let data = ui.global::<DiscordData>();

        if !data.get_enabled() || data.get_saving() {
            return;
        }

        let Some(profile) = self.app.active_profile() else {
            return;
        };
        let Some(mut private) = self.presence.private.borrow().clone() else {
            return;
        };
        let app = self.app.clone();
        let owner = profile.id.clone();
        let weak = Rc::downgrade(self);

        private.toggle(media);
        data.set_saving(true);
        self.presence.set_private(Some(private.clone()));
        self.spawn(
            async move { app.set_private_media(owner, private).await },
            move |result| {
                let Some(ctx) = weak.upgrade() else { return };
                let Some(ui) = ctx.ui.upgrade() else { return };

                if !ctx
                    .app
                    .active_profile()
                    .is_some_and(|active| active.id == profile.id)
                {
                    return;
                }

                let data = ui.global::<DiscordData>();

                data.set_saving(false);
                if let Err(error) = result {
                    ctx.presence.set_private(None);
                    ctx.presence.enable(false);
                    data.set_enabled(false);
                    ctx.toast(&format!(
                        "Discord sharing is paused. {}",
                        crate::text::explain(&error)
                    ));
                }
            },
        );
    }
}
