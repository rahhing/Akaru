use std::{cell::RefCell, num::NonZeroUsize, rc::Rc};

use akaru_focus::{Flow, Focus, Row};
use slint::{ComponentHandle, Model};

use super::{Context, Controller};
use crate::{
    AppWindow, Ids, ProfilesData,
    focus::{self, PageFocus},
    keys::Pressed,
    profiles::Profiles,
};

const TILES: i32 = 0;
const LEAVE: i32 = 1;

pub struct ProfilePickerController {
    ctx: Rc<Context>,
    profiles: Rc<Profiles>,
    focus: RefCell<PageFocus>,
}

impl ProfilePickerController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, profiles: &Rc<Profiles>) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let data = ui.global::<ProfilesData>();

        data.set_menu_open(false);
        data.set_busy(false);
        profiles.refresh();

        let controller = Rc::new(Self {
            ctx: ctx.clone(),
            profiles: profiles.clone(),
            focus: RefCell::new(PageFocus::bare(focus::section(ids.get_profiles()))),
        });

        controller.place(ui);
        controller
    }

    fn place(&self, ui: &AppWindow) {
        let data = ui.global::<ProfilesData>();
        let columns = usize::try_from(data.get_columns())
            .ok()
            .and_then(NonZeroUsize::new)
            .unwrap_or(NonZeroUsize::MIN);

        let tiles = Row::new(
            focus::row(TILES),
            Flow::Grid { columns },
            focus::indexed(data.get_profiles().row_count() + 1),
        );
        let leave = data
            .get_can_leave()
            .then(|| Row::new(focus::row(LEAVE), Flow::Horizontal, focus::indexed(1)));

        self.focus
            .borrow_mut()
            .set_rows([tiles].into_iter().chain(leave));
    }
}

impl Controller for ProfilePickerController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, focus: Focus) -> bool {
        if focus.row == focus::row(LEAVE) {
            self.ctx.back();
        } else {
            self.profiles.pick(focus::item_value(focus));
        }

        true
    }

    fn key(&self, ui: &AppWindow, _pressed: &Pressed) -> Option<bool> {
        self.place(ui);
        None
    }

    fn back(&self) -> bool {
        self.profiles.cancel_pin() || self.ctx.app.active_profile().is_none()
    }

    fn leave(&self) {
        self.profiles.cancel_pin();
    }
}
