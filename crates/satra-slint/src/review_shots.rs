use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use slint::{
    ComponentHandle, Image, Model, ModelRc, PhysicalSize, Rgba8Pixel, SharedPixelBuffer, VecModel,
};

use super::{Pump, save, setup};
use crate::{
    AccountsData, AppWindow, Episode, EpisodeSourceRow, HomeData, HomeRail, HoverCard, MenuRow,
    OnboardingData, Options, PageKind, Poster, ProfileCard, ProfilesData, SignInData, SignInStep,
    TitleData, TitleHeader, TrackerCard, TrackerMark, VideoData, VideoMenuKind,
};

const PLEX_CODE: &str = "p1j0uo92u61jte5j91z8xxzet";
const PLEX_LINK: &str = "https://app.plex.tv/auth#?clientID=00000000-0000-0000-0000-000000000000&code=p1j0uo92u61jte5j91z8xxzet&context%5Bdevice%5D%5Bproduct%5D=Satra";

struct Shots {
    pump: Pump,
    ui: AppWindow,
    output: PathBuf,
    size: PhysicalSize,
}

impl Shots {
    fn take(&self, name: &str) {
        self.pump.run_for(Duration::from_millis(700));
        save(&self.output.join(name), &self.pump, self.size).unwrap();
    }
}

fn trackers() -> ModelRc<TrackerCard> {
    let cards: Vec<_> = [
        ("MyAnimeList", TrackerMark::Myanimelist),
        ("Trakt", TrackerMark::Trakt),
        ("Simkl", TrackerMark::Simkl),
        ("MDBList", TrackerMark::Mdblist),
    ]
    .into_iter()
    .map(|(title, mark)| TrackerCard {
        mark,
        title: title.into(),
        state: "Not set up".into(),
        connected: false,
    })
    .collect();

    ModelRc::new(VecModel::from(cards))
}

fn still(hue: u8) -> Image {
    let (width, height) = (480, 270);

    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);

    for (index, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = u32::try_from(index).unwrap() % width;
        let y = u32::try_from(index).unwrap() / width;

        let shade = u8::try_from((x + y) * 160 / (width + height)).unwrap();

        *pixel = Rgba8Pixel::new(shade / 2 + hue / 3, shade / 3, hue / 2 + shade / 2, 255);
    }

    Image::from_rgba8(pixels)
}

fn wide(id: i32, series: &str, season: i32, episode: i32, title: &str, progress: f32) -> Episode {
    Episode {
        key: id,
        id,
        series: series.into(),
        season,
        episode,
        title: title.into(),
        thumbnail: still(u8::try_from(id * 40 % 255).unwrap()),
        progress,
        left: if progress > 0.0 {
            format!("{}m left", (24.0 * (1.0 - progress)).ceil()).into()
        } else {
            "".into()
        },
        ..Default::default()
    }
}

fn profile(key: i32, name: &str, hue: i32, locked: bool, current: bool) -> ProfileCard {
    ProfileCard {
        key,
        name: name.into(),
        initial: name.chars().next().unwrap_or_default().to_string().into(),
        avatar: Image::default(),
        has_avatar: false,
        locked,
        current,
        hue,
    }
}

fn pictured(key: i32, name: &str, current: bool) -> ProfileCard {
    ProfileCard {
        avatar: still(200),
        has_avatar: true,
        ..profile(key, name, 0, false, current)
    }
}

fn rail(kind: i32, row: i32, title: &str, episodes: Vec<Episode>) -> HomeRail {
    HomeRail {
        kind,
        row,
        title: title.into(),
        episodes: ModelRc::new(VecModel::from(episodes)),
        ..Default::default()
    }
}

#[test]
#[ignore = "renders interface screens for visual review into SATRA_REVIEW_SHOTS"]
fn review_screens() {
    let output = PathBuf::from(
        std::env::var_os("SATRA_REVIEW_SHOTS").expect("SATRA_REVIEW_SHOTS names a folder"),
    );

    std::fs::create_dir_all(&output).unwrap();

    let size = std::env::var("SATRA_REVIEW_SIZE").unwrap_or_else(|_| "1440x900".to_owned());
    let options = Options::parse(["--size".to_owned(), size].into_iter()).unwrap();
    let (pump, ui) = setup(&options).unwrap();
    let size = PhysicalSize::new(options.width, options.height);

    let shots = Shots {
        pump,
        ui,
        output,
        size,
    };
    let data = shots.ui.global::<SignInData>();

    crate::frost::connect(&shots.ui);
    shots.ui.set_page(PageKind::SignIn);
    data.set_step(SignInStep::Choose);
    shots.take("01-choose.png");

    data.set_backend("Plex".into());
    data.set_step(SignInStep::Plex);
    data.set_busy(true);
    data.set_status("Getting a sign-in link from plex.tv…".into());
    shots.take("02-plex-requesting.png");

    data.set_busy(false);
    data.set_code(PLEX_CODE.into());
    data.set_link(PLEX_LINK.into());
    data.set_status("Waiting for you to allow Satra on plex.tv".into());
    shots.take("03-plex-waiting.png");

    data.set_code("".into());
    data.set_link("".into());
    data.set_error("Plex could not be reached. Check your connection and try again.".into());
    data.set_status("Plex could not be reached. Check your connection and try again.".into());
    shots.take("04-plex-failed.png");

    data.set_error("".into());
    data.set_backend("Jellyfin".into());
    data.set_quick_connect_offered(true);
    data.set_step(SignInStep::Server);
    shots.take("05-jellyfin.png");

    data.set_server_url("https://media.example.org".into());
    data.set_username("viewer".into());
    data.set_error("The server rejected the sign-in credentials.".into());
    shots.take("06-jellyfin-error.png");

    data.set_error("".into());
    data.set_backend("Emby".into());
    data.set_quick_connect_offered(false);
    shots.take("07-emby.png");

    data.set_backend("Jellyfin".into());
    data.set_step(SignInStep::QuickConnect);
    data.set_code("482913".into());
    data.set_status("Waiting for you to approve the code".into());
    shots.take("08-quick-connect.png");

    data.set_step(SignInStep::Connected);
    data.set_status("Connected to Living Room.".into());
    shots.take("09-connected.png");

    let accounts = shots.ui.global::<AccountsData>();

    shots.ui.set_page(PageKind::Accounts);
    shots.ui.set_menu_current(-1);
    accounts.set_account_state("Local lists on this device".into());
    accounts.set_trackers(trackers());
    shots.take("10-accounts.png");

    accounts.set_flow(1);
    shots.take("11-accounts-waiting.png");

    accounts.set_flow(2);
    shots.take("11-accounts-token.png");

    accounts.set_flow(0);

    let home = shots.ui.global::<HomeData>();

    shots.ui.set_page(PageKind::Home);
    shots.ui.set_menu_current(0);
    home.set_rails(ModelRc::new(VecModel::from(vec![
        rail(
            1,
            1,
            "Continue Watching",
            vec![
                wide(1, "Planet Earth", 2, 4, "From Deserts to Grasslands", 0.42),
                wide(2, "Inglourious Basterds", 0, 0, "2009", 0.7),
                wide(3, "Frieren: Beyond Journey's End", 1, 15, "Episode 15", 0.1),
            ],
        ),
        rail(
            1,
            2,
            "Next Up",
            vec![
                wide(4, "Mob Psycho 100", 3, 2, "Discord ~Splitting~", 0.0),
                wide(5, "Bocchi the Rock!", 1, 6, "Flashing Before My Eyes", 0.0),
            ],
        ),
    ])));
    shots.take("12-home.png");

    let hover = shots.ui.global::<HoverCard>();

    hover.invoke_show(
        Poster {
            id: 9,
            title: "BLEACH".into(),
            format_line: "2004 - Anime".into(),
            cover: still(30),
            banner: still(200),
            has_banner: true,
            banner_url: "banner".into(),
            action: "Watch".into(),
            progress: 0.04,
            progress_text: "12/366".into(),
            score: 82,
            score_text: "82%".into(),
            ..Default::default()
        },
        140.0,
        330.0,
        226.0,
        410.0,
    );
    shots.take("13-hover-banner.png");

    hover.invoke_show(
        Poster {
            id: 10,
            title: "Heart of the Beast".into(),
            format_line: "2026 - Movie".into(),
            cover: still(120),
            has_banner: true,
            banner_url: "missing".into(),
            action: "Play".into(),
            ..Default::default()
        },
        140.0,
        330.0,
        226.0,
        410.0,
    );
    shots.take("14-hover-cover.png");

    hover.set_open(false);

    let title = shots.ui.global::<TitleData>();

    shots.ui.set_page(PageKind::Title);
    title.set_header(TitleHeader {
        id: 11,
        title: "Planet Earth".into(),
        kind: "show".into(),
        format_line: "2006 - Documentary".into(),
        synopsis: "A journey across the planet's habitats.".into(),
        cover: still(60),
        banner: still(240),
        banner_url: "banner".into(),
        playable: true,
        play_label: "Play".into(),
        ..Default::default()
    });
    title.set_source_episode("S2 E4".into());
    title.set_source_rows(ModelRc::new(VecModel::from(vec![
        EpisodeSourceRow {
            name: "Living Room".into(),
            quality: "2160p HDR".into(),
            place: "Plex".into(),
            local: false,
        },
        EpisodeSourceRow {
            name: "This device".into(),
            quality: "1080p".into(),
            place: "Downloads".into(),
            local: true,
        },
    ])));
    title.set_source_drawer(true);
    shots.take("15-title-sources.png");

    title.set_source_drawer(false);

    let profiles = shots.ui.global::<ProfilesData>();
    let everyone = vec![
        pictured(0, "Jordan", true),
        profile(1, "Sam", 2, true, false),
        profile(2, "Kids", 4, false, false),
    ];

    profiles.set_profiles(ModelRc::new(VecModel::from(everyone.clone())));
    profiles.set_current(everyone[0].clone());
    profiles.set_can_delete(true);
    shots.ui.set_page(PageKind::Profiles);
    shots.take("16-profiles.png");

    profiles.set_unlocking(1);
    profiles.set_unlocking_name("Sam".into());
    profiles.set_pin("12".into());
    shots.take("17-profiles-pin.png");

    profiles.set_unlocking(-1);
    profiles.set_pin("".into());
    shots.ui.set_page(PageKind::Home);
    profiles.set_menu_open(true);
    shots.take("18-profile-menu.png");

    profiles.set_menu_open(false);
    profiles.set_editor_name("Jordan".into());
    profiles.set_editor_open(true);
    shots.take("19-profile-editor.png");

    profiles.set_confirm_delete(true);
    shots.take("20-profile-editor-delete.png");

    profiles.set_confirm_delete(false);
    profiles.set_editor_open(false);

    let home = shots.ui.global::<HomeData>();

    shots.ui.set_page(PageKind::Home);
    home.set_no_sources(true);
    home.set_rails(ModelRc::new(VecModel::from(Vec::<HomeRail>::new())));
    home.set_continue_watching(ModelRc::new(VecModel::from(Vec::<Episode>::new())));
    shots.take("12-home-empty.png");

    home.set_no_sources(false);

    let onboarding = shots.ui.global::<OnboardingData>();

    onboarding.set_profile(profile(0, "Jordan", 0, false, true));
    onboarding.set_name("Jordan".into());
    shots.ui.set_page(PageKind::Onboarding);

    for step in 0..5 {
        onboarding.set_step(step);

        if step == 2 {
            onboarding.set_anilist(1);
            shots.take("21-onboarding-2-waiting.png");
            onboarding.set_anilist(2);
            onboarding.set_anilist_account("jordan".into());
        }

        if step == 3 {
            onboarding.set_servers(ModelRc::new(VecModel::from(vec![
                slint::SharedString::from("Living Room (Plex)"),
            ])));
            onboarding.set_folders(ModelRc::new(VecModel::from(vec![
                slint::SharedString::from("/home/me/Videos/Anime"),
            ])));
        }

        shots.take(&format!("21-onboarding-{step}.png"));
    }

    review_player(&shots);
}

fn review_player(shots: &Shots) {
    let video = shots.ui.global::<VideoData>();
    let regions = Rc::new(RefCell::new(Vec::new()));
    let reported = Rc::clone(&regions);
    let still = std::env::var_os("SATRA_REVIEW_VIDEO")
        .map(|path| Image::load_from_path(&PathBuf::from(path)).unwrap())
        .unwrap_or_else(|| still(130));
    let rows = [
        ("Playback", "", true),
        ("Video enhancement", "Off", false),
        ("Automatic skip", "On", false),
        ("Auto-play next episode", "On", false),
    ]
    .map(|(label, detail, heading)| MenuRow {
        label: label.into(),
        detail: detail.into(),
        heading,
        ..Default::default()
    });

    video.on_frost_changed(move |rects| {
        let visible = rects
            .iter()
            .filter(|rect| rect.width > 0.0 && rect.height > 0.0)
            .collect();

        reported.replace(visible);
    });

    shots.ui.set_page(PageKind::Player);
    video.set_series_title("Orbit of Ash".into());
    video.set_episode_title("Episode 1".into());
    video.set_time_text("00:02 / 00:06".into());
    video.set_progress(0.33);
    video.set_buffered(0.65);
    video.set_still(still);
    video.set_diagnostics("OpenGL underlay · 1440 × 900 · 60 fps".into());
    video.set_menu_rows(ModelRc::new(VecModel::from(Vec::from(rows))));
    shots.take("22-player.png");

    video.set_menu(VideoMenuKind::Settings);
    shots.take("23-player-settings.png");

    {
        let regions = regions.borrow();

        assert_eq!(regions.len(), 2);

        let menu = &regions[1];
        let diagnostics = &regions[0];

        assert_eq!((menu.width, menu.height), (320.0, 176.0));
        assert_eq!(diagnostics.x, menu.x);
        assert_eq!(diagnostics.y + diagnostics.height + 6.0, menu.y);

        println!("Player popup rectangles: {regions:?}");
    }

    if let Some(path) = std::env::var_os("SATRA_REVIEW_FROSTED_VIDEO") {
        video.set_still(Image::load_from_path(&PathBuf::from(path)).unwrap());
        shots.take("24-player-settings-frosted.png");
    }

    video.set_menu(VideoMenuKind::None);
    shots.pump.step();

    assert!(regions.borrow().is_empty());
}
