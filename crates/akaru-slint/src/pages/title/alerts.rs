use super::*;
use akaru_app::{AvailabilityAlert, LibraryId, ServerId};
const AUDIO: [&str; 7] = ["", "en", "ja", "sv", "es", "fr", "de"];
const HEIGHT: [u32; 4] = [0, 720, 1080, 2160];

#[derive(Default)]
pub(super) struct AlertState {
    choices: RefCell<Vec<(ServerId, LibraryId)>>,
    generation: Cell<u64>,
}

impl TitleController {
    fn current_alert(&self) -> Option<AvailabilityAlert> {
        self.ctx
            .app
            .tracking()
            .ok()?
            .availability_alerts()
            .ok()?
            .into_iter()
            .find(|r| r.key == self.key)
    }

    pub(super) fn connect_alerts(self: &Rc<Self>, ui: &AppWindow) {
        let data = ui.global::<TitleData>();
        data.set_alert_open(false);
        data.set_can_alert(
            !self.ctx.offline.get()
                && self.card.borrow().kind != TitleKind::Manga
                && !matches!(self.key, TitleKey::Custom { .. }),
        );
        data.set_alert_on(data.get_can_alert() && self.current_alert().is_some());
        let weak = Rc::downgrade(self);
        data.on_edit_alert(move || {
            if let Some(page) = weak.upgrade() {
                page.edit_alert();
            }
        });
        let weak = Rc::downgrade(self);
        data.on_save_alert(move |enabled| {
            if let Some(page) = weak.upgrade() {
                page.save_alert(enabled);
            }
        });
    }

    fn edit_alert(self: &Rc<Self>) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<TitleData>();
        if !data.get_can_alert() {
            return;
        }
        let current = self.current_alert();
        let wanted = current.as_ref().and_then(|r| r.library.clone());
        data.set_alert_on(current.is_some());
        data.set_alert_audio(
            current
                .as_ref()
                .and_then(|r| AUDIO.iter().position(|v| *v == r.audio))
                .unwrap_or_default() as i32,
        );
        data.set_alert_height(
            current
                .as_ref()
                .and_then(|r| HEIGHT.iter().position(|v| *v == r.min_height))
                .unwrap_or_default() as i32,
        );
        data.set_alert_library(0);
        data.set_alert_libraries(ModelRc::new(VecModel::from(vec![SharedString::from(
            "Any server library",
        )])));
        data.set_alert_busy(true);
        data.set_alert_open(true);
        let generation = self.alerts.generation.get().wrapping_add(1);
        self.alerts.generation.set(generation);
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);
        self.ctx.spawn(
            async move {
                let mut rows = Vec::new();
                let _ = tokio::time::timeout(std::time::Duration::from_secs(8), async {
                    for server in app.restore_servers().await.unwrap_or_default() {
                        for library in app
                            .server_libraries(server.id.clone())
                            .await
                            .unwrap_or_default()
                        {
                            rows.push((
                                (library.server, library.id),
                                format!("{} · {}", server.name, library.name),
                            ));
                        }
                    }
                })
                .await;
                rows
            },
            move |mut rows| {
                let Some(page) = weak.upgrade() else { return };
                let Some(ui) = page.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<TitleData>();
                if !data.get_alert_open() || page.alerts.generation.get() != generation {
                    return;
                }
                if let Some(id) = &wanted
                    && !rows.iter().any(|(key, _)| key == id)
                {
                    rows.push((id.clone(), "Saved library · unavailable".into()));
                }
                let selected = rows
                    .iter()
                    .position(|(key, _)| Some(key) == wanted.as_ref())
                    .map_or(0, |i| i + 1);
                let mut names = vec![SharedString::from("Any server library")];
                names.extend(
                    rows.iter()
                        .map(|(_, name)| SharedString::from(name.as_str())),
                );
                *page.alerts.choices.borrow_mut() = rows.into_iter().map(|(key, _)| key).collect();
                data.set_alert_libraries(ModelRc::new(VecModel::from(names)));
                data.set_alert_library(selected as i32);
                data.set_alert_busy(false);
            },
        );
    }

    fn save_alert(&self, enabled: bool) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<TitleData>();
        if !data.get_alert_open() || (enabled && data.get_alert_busy()) {
            return;
        }
        let rule = if enabled {
            let library = match data.get_alert_library() {
                0 => None,
                n if n > 0 => {
                    let Some(pair) = self.alerts.choices.borrow().get(n as usize - 1).cloned()
                    else {
                        return;
                    };
                    Some(pair)
                }
                _ => return,
            };
            let Some(audio) = AUDIO.get(data.get_alert_audio() as usize) else {
                return;
            };
            let Some(&min_height) = HEIGHT.get(data.get_alert_height() as usize) else {
                return;
            };
            AvailabilityAlert {
                key: self.key.clone(),
                library,
                audio: audio.to_string(),
                min_height,
            }
        } else if let Some(rule) = self.current_alert() {
            rule
        } else {
            data.set_alert_on(false);
            data.set_alert_open(false);
            return;
        };
        match self
            .ctx
            .app
            .tracking()
            .and_then(|p| p.set_availability_alert(&rule, enabled))
        {
            Ok(true) => {
                data.set_alert_on(enabled);
                data.set_alert_open(false);
                self.ctx.toast_success(if enabled {
                    "Availability alert saved"
                } else {
                    "Alert removed"
                });
            }
            Ok(false) => self
                .ctx
                .toast("Check your saved alerts. You can follow up to 32 titles."),
            Err(_) => self.ctx.toast("Could not save this availability alert."),
        }
    }
}
