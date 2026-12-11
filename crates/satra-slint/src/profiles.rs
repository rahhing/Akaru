use std::{cell::RefCell, io::Cursor, path::Path, rc::Rc};

use image::{ImageFormat, imageops::FilterType};
use satra_app::{MAX_AVATAR_BYTES, Profile, ProfileError, ProfileId, ProfilePin};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::{
    AppWindow, OnboardingData, ProfileCard, ProfilesData,
    navigation::Page,
    pages::Context,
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
                profiles.ctx.open(Page::Profiles);
            }
        });

        let weak = Rc::downgrade(&profiles);

        data.on_save_name(move |name| {
            if let Some(profiles) = weak.upgrade() {
                profiles.rename(name.to_string());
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

                    data.set_editor_open(false);
                    data.set_confirm_delete(false);
                    data.set_notice("".into());
                }
            }
        });

        profiles.refresh();
        profiles
    }

    pub fn count(&self) -> usize {
        self.listed.borrow().len()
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
                        Err(error) => profiles.ctx.toast(&error.to_string()),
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
        if let Some(ui) = self.data() {
            ui.global::<ProfilesData>().set_notice(text.into());
            ui.global::<OnboardingData>().set_notice(text.into());
        }
    }

    fn busy(&self, busy: bool) {
        if let Some(ui) = self.data() {
            ui.global::<ProfilesData>().set_busy(busy);
            ui.global::<OnboardingData>().set_busy(busy);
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
            if let Some(ui) = self.data() {
                let data = ui.global::<ProfilesData>();

                data.set_pin("".into());
                data.set_notice("".into());
                data.set_unlocking_name(profile.display_name.as_str().into());
                data.set_unlocking(key);
            }

            self.ctx.open(Page::Profiles);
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
                    Err(ProfileError::IncorrectPin(_)) => {
                        profiles.notice("That PIN is not right. Try again.");
                    }
                    Err(ProfileError::PinFormat) => {
                        profiles.notice("A PIN has four digits.");
                    }
                    Err(error) => profiles.notice(&error.to_string()),
                }
            },
        ));
    }

    fn entered(self: &Rc<Self>, profile: &Profile) {
        if let Some(ui) = self.data() {
            let data = ui.global::<ProfilesData>();

            data.set_unlocking(-1);
            data.set_pin("".into());
            data.set_notice("".into());
            data.set_menu_open(false);
        }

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
                    Err(error) => profiles.ctx.toast(&error.to_string()),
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

    pub fn rename(self: &Rc<Self>, name: String) {
        let unchanged = self
            .ctx
            .app
            .active_profile()
            .is_some_and(|profile| profile.display_name == name.trim());

        if unchanged {
            return;
        }

        self.change(move |app| async move { app.rename_profile(name).await }, "");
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
                    Err(ProfileError::EmptyName) => profiles.notice("Enter a name first."),
                    Err(error) => profiles.notice(&error.to_string()),
                }
            },
        ));
    }

    fn change<F, W>(self: &Rc<Self>, work: W, done: &'static str)
    where
        W: FnOnce(std::sync::Arc<satra_app::App>) -> F,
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
                Err(ProfileError::EmptyName) => profiles.notice("A profile needs a name."),
                Err(ProfileError::PinFormat) => profiles.notice("A PIN has four digits."),
                Err(error) => profiles.notice(&error.to_string()),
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
                    Err(error) => profiles.notice(&format!("{error}.")),
                }
            },
        ));
    }

    pub fn remove_picture(self: &Rc<Self>) {
        self.change(|app| async move { app.set_profile_avatar(None).await }, "");
    }

    fn save_pin(self: &Rc<Self>, pin: &str) {
        if pin.len() != 4 || !pin.bytes().all(|byte| byte.is_ascii_digit()) {
            self.notice("A PIN has four digits.");
            return;
        }

        if let Some(ui) = self.data() {
            ui.global::<ProfilesData>().set_editor_pin("".into());
        }

        let pin = ProfilePin::new(pin.to_owned());

        self.change(
            move |app| async move { app.set_profile_pin(Some(pin)).await },
            "PIN saved. Satra asks for it before opening this profile.",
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
                                let data = ui.global::<ProfilesData>();

                                data.set_editor_open(false);
                                data.set_confirm_delete(false);
                            }

                            profiles.refresh();
                            profiles.ctx.reset(Page::Profiles);
                        }
                        Err(error) => profiles.notice(&error.to_string()),
                    }
                }),
        );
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

    use image::{ImageFormat, Rgba, RgbaImage};
    use satra_app::ProfileId;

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
