use std::sync::Arc;

use akaru_app::{
    App, SettingsTab,
    link::{Link, LinkPreferences, PairStatus},
};
use slint::{ComponentHandle, Model, PhysicalSize};

use super::{Live, PHONE, TABLET, another_app, runs_alone, theatre::make_clip};
use crate::{LinkData, PageKind, VideoData, navigation::Page};

const ALONE: &str = "pair";
const FILE: &str = "Harbour Lights - 01.mkv";

struct Computer {
    link: Arc<Link>,
    _app: App,
    _folder: tempfile::TempDir,
}

impl Computer {
    async fn start() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let app = another_app(folder.path()).await;
        let shared = folder.path().join("Shared");

        std::fs::create_dir_all(&shared).unwrap();
        make_clip(&shared.join(FILE));
        std::fs::remove_file(shared.join(FILE).with_extension("srt")).unwrap();
        crate::prepare_profile(&app).await.unwrap();
        app.finish_profile_setup().await.unwrap();

        let (root, _) = app.add_library_root(shared).await.unwrap();
        let profile = app.active_profile().unwrap().id;

        app.set_link_preferences(
            profile,
            LinkPreferences {
                enabled: true,
                shared_root: Some(root.id),
                companion_remote: false,
            },
        )
        .await
        .unwrap();

        Self {
            link: app.start_link().await.unwrap(),
            _app: app,
            _folder: folder,
        }
    }
}

fn plays_from_a_paired_computer(size: PhysicalSize) {
    let live = Live::new(size);
    let data = live.ui.global::<LinkData>();
    let video = live.ui.global::<VideoData>();
    let computer = live.session.runtime.block_on(Computer::start());

    live.start(Page::Settings(SettingsTab::AkaruLink), PageKind::Settings);
    live.press_named("Use Akaru Link");
    live.until("Akaru Link", || live.app.active_link().is_some());
    live.rest();
    live.take("live", "link-settings");
    live.session.router.open(Page::Home);
    live.rest();
    live.show_places(true);
    live.press_named("Akaru Link");
    live.until("the sheet", || data.get_open());
    live.wait(super::MOVEMENT);
    live.take("live", "link");

    let invite = live
        .session
        .runtime
        .block_on(async { computer.link.invite() })
        .unwrap();

    live.press_named("Join an invite");
    live.write("Invite address", &invite.address);
    live.write("Pairing code", &invite.code);
    live.take("live", "link-join");
    live.press_named("Continue");
    live.until("the question on the computer", || {
        matches!(invite.pairing.status(), PairStatus::Confirm { .. })
    });
    live.until("the question", || live.named("Confirm device").is_some());
    live.wait(super::MOVEMENT);
    live.take("live", "link-confirm");
    invite.pairing.confirm(true).unwrap();
    live.press_named("Confirm device");
    live.until("the paired computer", || {
        data.get_devices().iter().any(|device| device.online)
    });
    live.wait(super::MOVEMENT);
    live.take("live", "link-paired");
    live.press_named("Library");
    live.until("the shared film", || data.get_files().row_count() == 1);
    live.wait(super::MOVEMENT);
    live.take("live", "link-library");
    live.press_named("Play");
    live.until("the film", || {
        live.ui.get_page() == PageKind::Player && video.get_progress() > 0.02
    });
    live.wait(super::SHORT_MOVEMENT);
    live.take("live", "link-player");
    live.press_named("Back");
    live.until("the page before", || live.ui.get_page() != PageKind::Player);
}

#[test]
fn a_paired_computer_shares_its_library_with_a_phone() {
    if runs_alone(ALONE, "a_paired_computer_shares_its_library_with_a_phone") {
        plays_from_a_paired_computer(PHONE);
    }
}

#[test]
fn a_paired_computer_shares_its_library_with_a_tablet() {
    if runs_alone(ALONE, "a_paired_computer_shares_its_library_with_a_tablet") {
        plays_from_a_paired_computer(TABLET);
    }
}
