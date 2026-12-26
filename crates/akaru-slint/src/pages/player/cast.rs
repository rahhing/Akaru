use std::{cell::RefCell, rc::Rc};

use akaru_app::TitleKey;
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use tokio::task::AbortHandle;

use super::PlayerController;
use crate::{TitlePersonRow, VideoData, artwork::Kind};

const LOADING: &str = "Looking for the characters…";
const NOBODY: &str = "There is no character list for this title.";
const OFFLINE: &str = "The character list needs the internet.";

#[derive(Default)]
pub(super) struct Cast {
    title: RefCell<Option<TitleKey>>,
    people: RefCell<Rc<VecModel<TitlePersonRow>>>,
    task: RefCell<Option<AbortHandle>>,
}

impl Cast {
    pub(super) fn change_item(&self) {
        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
            self.title.take();
        }
    }

    pub(super) fn artwork(&self, url: &str, image: &Image) {
        let people = self.people.borrow().clone();

        for row in 0..people.row_count() {
            if let Some(mut person) = people
                .row_data(row)
                .filter(|person| person.portrait_url == url)
            {
                person.portrait = image.clone();
                people.set_row_data(row, person);
            }
        }
    }
}

impl PlayerController {
    pub(super) fn cast_open(&self) -> bool {
        self.ctx
            .ui
            .upgrade()
            .is_some_and(|ui| ui.global::<VideoData>().get_cast_open())
    }

    pub(super) fn close_cast(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<VideoData>().set_cast_open(false);
        }
    }

    pub(super) fn toggle_cast(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };
        let data = ui.global::<VideoData>();

        if data.get_cast_open() {
            data.set_cast_open(false);
            return;
        }

        data.set_facts_open(false);
        self.ask_for_cast(&data);
        data.set_cast_open(true);
    }

    pub(super) fn cast_follows_the_item(&self) {
        self.cast.change_item();

        if let Some(ui) = self.ctx.ui.upgrade()
            && ui.global::<VideoData>().get_cast_open()
        {
            self.ask_for_cast(&ui.global::<VideoData>());
        }
    }

    pub(super) fn ask_for_cast(&self, data: &VideoData<'_>) {
        let title = self.playing_title();

        if title.is_some() && *self.cast.title.borrow() == title {
            return;
        }

        self.cast.change_item();
        self.cast.title.take();
        self.about.hear(None);
        self.show_people(data, Vec::new());

        if self.ctx.is_offline() {
            data.set_cast_note(OFFLINE.into());
            return;
        }

        let Some(title) = title else {
            data.set_cast_note(NOBODY.into());
            return;
        };

        self.cast.title.replace(Some(title.clone()));

        let app = self.ctx.app.clone();
        let weak = self.me.clone();

        data.set_cast_note(LOADING.into());
        self.cast.task.replace(Some(self.ctx.spawn(
            async move { app.title_presentation(&title).await },
            move |presentation| {
                let Some(controller) = weak.upgrade().filter(|page| !page.left.get()) else {
                    return;
                };
                let Some(ui) = controller.ctx.ui.upgrade() else {
                    return;
                };
                let data = ui.global::<VideoData>();

                if presentation.is_none() {
                    controller.cast.title.take();
                }

                controller.about.hear(presentation.as_ref());

                let people = presentation
                    .map(|presentation| presentation.characters)
                    .unwrap_or_default();

                controller.cast.task.take();
                data.set_cast_note(if people.is_empty() { NOBODY } else { "" }.into());
                controller.show_people(
                    &data,
                    people
                        .into_iter()
                        .map(|person| {
                            let url = person
                                .portrait
                                .filter(|url| url.starts_with("https://"))
                                .unwrap_or_default();

                            TitlePersonRow {
                                name: person.name.into(),
                                detail: person.detail.into(),
                                portrait: controller.ctx.cards.artwork.image(&url, Kind::Cover),
                                portrait_url: url.into(),
                            }
                        })
                        .collect(),
                );
                controller.describe_title(&data);
            },
        )));
    }

    fn show_people(&self, data: &VideoData<'_>, people: Vec<TitlePersonRow>) {
        let model = Rc::new(VecModel::from(people));

        self.cast.people.replace(model.clone());
        data.set_cast(ModelRc::from(model));
    }
}
