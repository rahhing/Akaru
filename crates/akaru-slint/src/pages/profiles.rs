use std::{cell::RefCell, rc::Rc};

use akaru_focus::Focus;
use slint::ComponentHandle;

use super::{Context, Controller};
use crate::{
    AppWindow, Ids, ProfilesData,
    focus::{self, PageFocus},
    profiles::Profiles,
};

pub struct ProfilePickerController {
    ctx: Rc<Context>,
    focus: RefCell<PageFocus>,
}

impl ProfilePickerController {
    pub fn open(ctx: &Rc<Context>, ui: &AppWindow, profiles: &Rc<Profiles>) -> Rc<Self> {
        let ids = ui.global::<Ids>();
        let data = ui.global::<ProfilesData>();

        data.set_menu_open(false);
        data.set_busy(false);
        profiles.refresh();

        Rc::new(Self {
            ctx: ctx.clone(),
            focus: RefCell::new(PageFocus::bare(focus::section(ids.get_profiles()))),
        })
    }
}

impl Controller for ProfilePickerController {
    fn focus(&self) -> &RefCell<PageFocus> {
        &self.focus
    }

    fn activate(&self, _ui: &AppWindow, _focus: Focus) -> bool {
        false
    }

    fn back(&self) -> bool {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<ProfilesData>();

            if data.get_unlocking() >= 0 {
                data.set_unlocking(-1);
                data.set_pin("".into());
                data.set_notice("".into());
                return true;
            }
        }

        self.ctx.app.active_profile().is_none()
    }

    fn leave(&self) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            let data = ui.global::<ProfilesData>();

            data.set_unlocking(-1);
            data.set_pin("".into());
        }
    }
}
