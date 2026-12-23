use std::{cell::RefCell, io::Cursor, path::Path, rc::Rc};

use akaru_app::{
    DeleteProfileError, MAX_AVATAR_BYTES, Profile, ProfileError, ProfileId, ProfilePin,
};
use image::{ImageFormat, imageops::FilterType};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::{
    AppWindow, OnboardingData, ProfileCard, ProfilesData,
    navigation::Page,
    pages::{Context, title::capitalized},
    picker::{self, PickerError},
};

const AVATAR_SIDE: u32 = 256;
pub const NEW_PROFILE: &str = "New profile";
const AVATAR_HUES: u32 = 6;

#[derive(Debug, thiserror::Error)]
pub enum PictureError {
    #[error(transparent)]
    Picker(#[from] PickerError),
    #[error("the picture could not be read")]
    Read(#[source] std::io::Error),
    #[error("the picture is not a PNG, JPEG or WebP image")]
    Decode(#[source] image::ImageError),
    #[error("the picture could not be prepared")]
    Encode(#[source] image::ImageError),
    #[error("the prepared picture is larger than {MAX_AVATAR_BYTES} bytes")]
    TooLarge,
    #[error(transparent)]
    Profile(#[from] ProfileError),
}

type Pictures = Vec<(ProfileId, SharedPixelBuffer<Rgba8Pixel>)>;

pub struct Profiles {
    ctx: Rc<Context>,
    listed: RefCell<Vec<Profile>>,
    pictures: RefCell<Vec<(ProfileId, Image)>>,
}

impl Profiles {
    pub fn connect(ctx: &Rc<Context>, ui: &AppWindow) -> Rc<Self> {
        let profiles = Rc::new(Self {
            ctx: ctx.clone(),
            listed: RefCell::new(Vec::new()),
            pictures: RefCell::new(Vec::new()),
        });
        let data = ui.global::<ProfilesData>();

        let weak = Rc::downgrade(&profiles);

        data.on_pick(move |index| {
            if let Some(profiles) = weak.upgrade() {
                profiles.pick(index);
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_cancel_pin(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.cancel_pin();
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_leave_picker(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.ctx.back();
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_switch_to(move |key| {
            if let Some(profiles) = weak.upgrade() {
                profiles.switch_to(key);
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_unlock(move |key, pin| {
            if let Some(profiles) = weak.upgrade() {
                profiles.unlock(key, pin.as_str());
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_add_profile(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.add_profile();
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_edit_profile(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.edit_profile();
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_manage(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.open_picker();
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_finish_editing(move |name| {
            if let Some(profiles) = weak.upgrade() {
                profiles.finish_editing(name.to_string());
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_choose_picture(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.choose_picture();
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_remove_picture(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.remove_picture();
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_save_pin(move |pin| {
            if let Some(profiles) = weak.upgrade() {
                profiles.save_pin(pin.as_str());
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_remove_pin(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.change(
                    |app| async move { app.set_profile_pin(None).await },
                    "PIN removed.",
                );
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_delete_profile(move || {
            if let Some(profiles) = weak.upgrade() {
                profiles.delete_profile();
            }
        });

        data.on_close_editor({
            let weak = ui.as_weak();

            move || {
                if let Some(ui) = weak.upgrade() {
                    let data = ui.global::<ProfilesData>();

                    close_editor(&data);
                }
            }
        });

        profiles.refresh();
        profiles
    }

    pub fn has_others(&self, active: Option<&ProfileId>) -> bool {
        self.listed
            .borrow()
            .iter()
            .any(|profile| Some(&profile.id) != active)
    }

    pub fn refresh(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        drop(self.ctx.spawn(
            async move {
                let profiles = app.list_profiles().await?;
                let mut pictures: Pictures = Vec::new();

                for profile in profiles.iter().filter(|profile| profile.avatar.is_some()) {
                    if let Some(bytes) = app.profile_avatar(profile.id.clone()).await?
                        && let Some(buffer) = decoded(&bytes)
                    {
                        pictures.push((profile.id.clone(), buffer));
                    }
                }

                Ok::<_, ProfileError>((profiles, pictures))
            },
            move |result| {
                if let Some(profiles) = weak.upgrade() {
                    match result {
                        Ok((listed, pictures)) => profiles.show(listed, pictures),
                        Err(error) => profiles.ctx.toast(&problem(&error)),
                    }
                }
            },
        ));
    }

    fn show(&self, listed: Vec<Profile>, pictures: Pictures) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        *self.pictures.borrow_mut() = pictures
            .into_iter()
            .map(|(id, buffer)| (id, Image::from_rgba8(buffer)))
            .collect();
        *self.listed.borrow_mut() = listed;

        let active = self.ctx.app.active_profile().map(|profile| profile.id);
        let cards: Vec<_> = self
            .listed
            .borrow()
            .iter()
            .enumerate()
            .map(|(index, profile)| self.card(index, profile, active.as_ref()))
            .collect();
        let current = cards
            .iter()
            .find(|card| card.current)
            .cloned()
            .unwrap_or_default();
        let data = ui.global::<ProfilesData>();

        data.set_can_delete(cards.len() > 1);
        data.set_profiles(ModelRc::new(VecModel::from(cards)));
        data.set_current(current.clone());
        ui.global::<OnboardingData>().set_profile(current);
    }

    fn card(&self, index: usize, profile: &Profile, active: Option<&ProfileId>) -> ProfileCard {
        let avatar = self
            .pictures
            .borrow()
            .iter()
            .find(|(id, _)| *id == profile.id)
            .map(|(_, image)| image.clone());

        ProfileCard {
            key: i32::try_from(index).unwrap_or(i32::MAX),
            name: profile.display_name.as_str().into(),
            initial: initial(&profile.display_name).into(),
            has_avatar: avatar.is_some(),
            avatar: avatar.unwrap_or_default(),
            locked: profile.pin_required,
            current: active == Some(&profile.id),
            hue: hue(&profile.id),
        }
    }

    fn profile(&self, key: i32) -> Option<Profile> {
        usize::try_from(key)
            .ok()
            .and_then(|index| self.listed.borrow().get(index).cloned())
    }

    fn data(&self) -> Option<AppWindow> {
        self.ctx.ui.upgrade()
    }

    fn notice(&self, text: &str) {
        self.say(text, false);
    }

    fn fail(&self, text: &str) {
        self.say(text, true);
    }

    fn say(&self, text: &str, failed: bool) {
        if let Some(ui) = self.data() {
            let data = ui.global::<ProfilesData>();

            data.set_notice_failed(failed);
            data.set_notice(text.into());
            ui.global::<OnboardingData>().set_notice(text.into());
        }
    }

    fn busy(&self, busy: bool) {
        if let Some(ui) = self.data() {
            ui.global::<ProfilesData>().set_busy(busy);
            ui.global::<OnboardingData>().set_busy(busy);
        }
    }

    pub fn pick(self: &Rc<Self>, index: i32) {
        match self.profile(index) {
            Some(profile) if profile.pin_required => self.ask_for_pin(index),
            Some(_) => self.switch_to(index),
            None => self.add_profile(),
        }
    }

    fn ask_for_pin(&self, key: i32) {
        if let Some(ui) = self.data() {
            let data = ui.global::<ProfilesData>();

            data.set_pin("".into());
            data.set_notice("".into());
            data.set_unlocking(key);
        }
    }

    pub fn cancel_pin(&self) -> bool {
        self.data().is_some_and(|ui| {
            let data = ui.global::<ProfilesData>();
            let asking = data.get_unlocking() >= 0;

            data.set_unlocking(-1);
            data.set_pin("".into());
            data.set_notice("".into());
            asking
        })
    }

    fn open_picker(&self) {
        self.allow_leaving(true);
        self.ctx.open(Page::Profiles);
    }

    fn allow_leaving(&self, allowed: bool) {
        if let Some(ui) = self.data() {
            ui.global::<ProfilesData>().set_can_leave(allowed);
        }
    }

    fn switch_to(self: &Rc<Self>, key: i32) {
        let Some(profile) = self.profile(key) else {
            return;
        };

        if self.ctx.app.active_profile().map(|active| active.id) == Some(profile.id.clone()) {
            self.ctx.reset(Page::Home);
            return;
        }

        if profile.pin_required {
            self.ask_for_pin(key);
            self.open_picker();
            return;
        }

        self.switch(profile.id, None);
    }

    fn unlock(self: &Rc<Self>, key: i32, pin: &str) {
        if let Some(profile) = self.profile(key) {
            self.switch(profile.id, Some(ProfilePin::new(pin.to_owned())));
        }
    }

    fn switch(self: &Rc<Self>, id: ProfileId, pin: Option<ProfilePin>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.busy(true);
        drop(self.ctx.spawn(
            async move { app.switch_profile(id, pin).await },
            move |result| {
                let Some(profiles) = weak.upgrade() else {
                    return;
                };

                profiles.busy(false);

                match result {
                    Ok(profile) => profiles.entered(&profile),
                    Err(error) => {
                        if let Some(ui) = profiles.data() {
                            ui.global::<ProfilesData>().set_pin("".into());
                        }

                        profiles.fail(&problem(&error));
                    }
                }
            },
        ));
    }

    fn entered(self: &Rc<Self>, profile: &Profile) {
        if let Some(ui) = self.data() {
            let data = ui.global::<ProfilesData>();

            data.set_menu_open(false);
        }

        self.cancel_pin();
        self.allow_leaving(false);

        self.refresh();
        self.ctx.reset(if profile.set_up {
            Page::Home
        } else {
            Page::Onboarding
        });
    }

    fn add_profile(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.busy(true);
        drop(self.ctx.spawn(
            async move {
                let profile = app.create_profile(NEW_PROFILE.to_owned(), None).await?;

                app.switch_profile(profile.id, None).await
            },
            move |result| {
                let Some(profiles) = weak.upgrade() else {
                    return;
                };

                profiles.busy(false);

                match result {
                    Ok(profile) => profiles.entered(&profile),
                    Err(error) => profiles.ctx.toast(&problem(&error)),
                }
            },
        ));
    }

    fn edit_profile(&self) {
        let Some(ui) = self.data() else {
            return;
        };
        let data = ui.global::<ProfilesData>();
        let name = self
            .ctx
            .app
            .active_profile()
            .map(|profile| profile.display_name)
            .unwrap_or_default();

        data.set_editor_name(name.into());
        data.set_editor_pin("".into());
        data.set_confirm_delete(false);
        data.set_notice("".into());
        data.set_editor_open(true);
    }

    fn finish_editing(self: &Rc<Self>, name: String) {
        let unchanged = self
            .ctx
            .app
            .active_profile()
            .is_some_and(|profile| profile.display_name == name.trim());

        let ui = self.ctx.ui.clone();
        let close = move || {
            if let Some(ui) = ui.upgrade() {
                close_editor(&ui.global::<ProfilesData>());
            }
        };

        if unchanged {
            close();
        } else {
            self.rename_then(name, close);
        }
    }

    pub fn rename_then(self: &Rc<Self>, name: String, then: impl FnOnce() + 'static) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.busy(true);
        drop(self.ctx.spawn(
            async move { app.rename_profile(name).await },
            move |result| {
                let Some(profiles) = weak.upgrade() else {
                    return;
                };

                profiles.busy(false);

                match result {
                    Ok(_) => {
                        profiles.notice("");
                        profiles.refresh();
                        then();
                    }
                    Err(error) => profiles.fail(&problem(&error)),
                }
            },
        ));
    }

    fn change<F, W>(self: &Rc<Self>, work: W, done: &'static str)
    where
        W: FnOnce(std::sync::Arc<akaru_app::App>) -> F,
        F: Future<Output = Result<Profile, ProfileError>> + Send + 'static,
    {
        let future = work(self.ctx.app.clone());
        let weak = Rc::downgrade(self);

        self.busy(true);
        drop(self.ctx.spawn(future, move |result| {
            let Some(profiles) = weak.upgrade() else {
                return;
            };

            profiles.busy(false);

            match result {
                Ok(_) => {
                    profiles.notice(done);
                    profiles.refresh();
                }
                Err(error) => profiles.fail(&problem(&error)),
            }
        }));
    }

    pub fn choose_picture(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.notice("");
        drop(self.ctx.spawn(
            async move {
                let Some(path) = picker::picture().await? else {
                    return Ok(None);
                };
                let bytes = tokio::task::spawn_blocking(move || prepared(&path))
                    .await
                    .map_err(|_| PictureError::TooLarge)??;

                Ok::<_, PictureError>(Some(app.set_profile_avatar(Some(bytes)).await?))
            },
            move |result| {
                let Some(profiles) = weak.upgrade() else {
                    return;
                };

                match result {
                    Ok(Some(_)) => profiles.refresh(),
                    Ok(None) => {}
                    Err(error) => profiles.fail(&format!("{}.", capitalized(&error.to_string()))),
                }
            },
        ));
    }

    pub fn remove_picture(self: &Rc<Self>) {
        self.change(|app| async move { app.set_profile_avatar(None).await }, "");
    }

    fn save_pin(self: &Rc<Self>, pin: &str) {
        if pin.len() != 4 || !pin.bytes().all(|byte| byte.is_ascii_digit()) {
            self.fail(&problem(&ProfileError::PinFormat));
            return;
        }

        if let Some(ui) = self.data() {
            ui.global::<ProfilesData>().set_editor_pin("".into());
        }

        let pin = ProfilePin::new(pin.to_owned());

        self.change(
            move |app| async move { app.set_profile_pin(Some(pin)).await },
            "PIN saved. akaru asks for it before opening this profile.",
        );
    }

    fn delete_profile(self: &Rc<Self>) {
        let app = self.ctx.app.clone();
        let weak = Rc::downgrade(self);

        self.busy(true);
        drop(
            self.ctx
                .spawn(async move { app.delete_profile().await }, move |result| {
                    let Some(profiles) = weak.upgrade() else {
                        return;
                    };

                    profiles.busy(false);

                    match result {
                        Ok(_) => {
                            if let Some(ui) = profiles.data() {
                                close_editor(&ui.global::<ProfilesData>());
                            }

                            profiles.allow_leaving(false);
                            profiles.refresh();
                            profiles.ctx.reset(Page::Profiles);
                        }
                        Err(error) => profiles.fail(&deletion_problem(&error)),
                    }
                }),
        );
    }
}

fn deletion_problem(error: &DeleteProfileError) -> String {
    match error {
        DeleteProfileError::Profile(error) => problem(error),
        DeleteProfileError::Media(_) => {
            "The servers of this profile could not be signed out. Try again.".to_owned()
        }
    }
}

fn close_editor(data: &ProfilesData<'_>) {
    data.set_editor_open(false);
    data.set_confirm_delete(false);
    data.set_notice("".into());
}

pub fn problem(error: &ProfileError) -> String {
    match error {
        ProfileError::EmptyName => "Enter a name first.".to_owned(),
        ProfileError::PinFormat => "A PIN has four digits.".to_owned(),
        ProfileError::IncorrectPin(_) => "That PIN is not right. Try again.".to_owned(),
        ProfileError::AvatarTooLarge { .. } => {
            "That picture is too large. Choose a smaller one.".to_owned()
        }
        ProfileError::LastProfile => {
            "akaru needs at least one profile, so this one cannot be deleted.".to_owned()
        }
        ProfileError::Secret(_) | ProfileError::MissingVerifier(_) => {
            "Your system's password store did not answer. Unlock it and try again.".to_owned()
        }
        _ => "That did not work. Close akaru, open it again and retry.".to_owned(),
    }
}

fn initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map_or_else(|| "?".to_owned(), |first| first.to_uppercase().collect())
}

fn hue(id: &ProfileId) -> i32 {
    let sum = id
        .as_str()
        .bytes()
        .fold(0u32, |sum, byte| sum.wrapping_add(u32::from(byte)));

    i32::try_from(sum % AVATAR_HUES).unwrap_or_default()
}

fn decoded(bytes: &[u8]) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let picture = image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .ok()?
        .into_rgba8();

    Some(SharedPixelBuffer::clone_from_slice(
        picture.as_raw(),
        picture.width(),
        picture.height(),
    ))
}

fn prepared(path: &Path) -> Result<Vec<u8>, PictureError> {
    let bytes = std::fs::read(path).map_err(PictureError::Read)?;

    square_png(&bytes)
}

fn square_png(bytes: &[u8]) -> Result<Vec<u8>, PictureError> {
    let picture = image::load_from_memory(bytes).map_err(PictureError::Decode)?;
    let side = picture.width().min(picture.height());

    let left = (picture.width() - side) / 2;
    let top = (picture.height() - side) / 2;

    let square = picture
        .crop_imm(left, top, side, side)
        .resize_exact(AVATAR_SIDE, AVATAR_SIDE, FilterType::Lanczos3)
        .into_rgba8();
    let mut encoded = Cursor::new(Vec::new());

    square
        .write_to(&mut encoded, ImageFormat::Png)
        .map_err(PictureError::Encode)?;

    let encoded = encoded.into_inner();

    if encoded.len() > MAX_AVATAR_BYTES {
        return Err(PictureError::TooLarge);
    }

    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use akaru_app::ProfileId;
    use image::{ImageFormat, Rgba, RgbaImage};

    use super::{AVATAR_SIDE, decoded, hue, initial, square_png};

    #[test]
    fn a_wide_picture_becomes_a_centered_square() {
        let mut wide = RgbaImage::from_pixel(300, 100, Rgba([0, 0, 255, 255]));

        for y in 0..100 {
            for x in 100..200 {
                wide.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            }
        }

        let mut source = Cursor::new(Vec::new());

        wide.write_to(&mut source, ImageFormat::Png).unwrap();

        let square = square_png(source.get_ref()).unwrap();
        let shown = decoded(&square).unwrap();
        let middle = shown.as_slice()[(AVATAR_SIDE * AVATAR_SIDE / 2 + AVATAR_SIDE / 2) as usize];

        assert_eq!((shown.width(), shown.height()), (AVATAR_SIDE, AVATAR_SIDE));
        assert!(middle.r > 200 && middle.b < 60);
    }

    #[test]
    fn something_that_is_not_a_picture_is_refused() {
        assert!(square_png(b"not a picture").is_err());
    }

    #[test]
    fn names_give_an_initial_and_ids_a_stable_hue() {
        let id = ProfileId::new("2f6c");

        assert_eq!(initial("  mika"), "M");
        assert_eq!(initial(""), "?");
        assert_eq!(hue(&id), hue(&ProfileId::new("2f6c")));
        assert!((0..6).contains(&hue(&id)));
    }
}
