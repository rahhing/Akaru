use std::time::Duration;

use slint::{Color, ComponentHandle, ModelRc, PhysicalSize, VecModel};

use super::{Shots, motion::motion_shots, profile, still, trackers};
use crate::{
    AccountsData, AutoDownloaderData, AutoField, AutoListRow, AutoRuleRow, DownloadQueueRow,
    DownloadsData, ExtensionCardData, ExtensionGroupData, ExtensionNote, ExtensionPreferenceData,
    ExtensionsData, InboxFileRow, InboxGroupRow, InboxPreview, InboxRootRow, InboxSuggestion,
    MatchInboxData, NavigationEdge, OnboardingData, PageKind, ProfilesData, SavedDownloadCard,
    ShellLayout, SignInData, SignInStep, SyncRuleRow,
};

fn settle(shots: &Shots) {
    for _ in 0..18 {
        shots.advance(Duration::from_millis(40));
    }
}

fn populate_downloads(shots: &Shots) {
    let data = shots.ui.global::<DownloadsData>();

    data.set_tab(0);
    data.set_offline_mode(false);
    data.set_summary("3 queued · 2 saved · 4.8 GB used".into());
    data.set_storage_detail("4.8 GB saved offline across 1 title".into());
    data.set_download_path("/home/me/Downloads/akaru".into());
    data.set_queue(ModelRc::new(VecModel::from(vec![
        DownloadQueueRow {
            key: "plex:living-room:204".into(),
            title: "Planet Earth · Episode 4: Caves".into(),
            subtitle: "Living Room (Plex) · 1080p".into(),
            status: "Downloading".into(),
            progress: 0.64,
            progress_text: "64% · 1.4 GB / 2.2 GB".into(),
            speed: "18.4 MB/s".into(),
            running: true,
            paused: false,
            failed: false,
            waiting: false,
            leaving: false,
            tone: Color::from_argb_u8(255, 117, 188, 160),
        },
        DownloadQueueRow {
            key: "plex:living-room:205".into(),
            title: "Planet Earth · Episode 5: Deserts".into(),
            subtitle: "Living Room (Plex) · 1080p".into(),
            status: "Waiting for Living Room (Plex)".into(),
            progress: 0.0,
            progress_text: "0% · 0 B".into(),
            speed: "".into(),
            running: false,
            paused: false,
            failed: false,
            waiting: true,
            leaving: false,
            tone: Color::from_argb_u8(255, 221, 170, 109),
        },
        DownloadQueueRow {
            key: "manga:seanime:ch12".into(),
            title: "Frieren · Chapter 12".into(),
            subtitle: "Mangafire · Original".into(),
            status: "Paused".into(),
            progress: 0.5,
            progress_text: "50% · 12/24 files".into(),
            speed: "".into(),
            running: false,
            paused: true,
            failed: false,
            waiting: false,
            leaving: false,
            tone: Color::from_argb_u8(255, 151, 165, 188),
        },
    ])));
    data.set_saved(ModelRc::new(VecModel::from(vec![SavedDownloadCard {
        key: "Planet Earth".into(),
        title: "Planet Earth".into(),
        detail: "2 items offline".into(),
        size: "4.8 GB".into(),
        cover: still(120),
    }])));
    data.set_rules(ModelRc::new(VecModel::from(vec![SyncRuleRow {
        id: 1,
        title: "Planet Earth".into(),
        summary: "Keep 3 unwatched episodes · no specials".into(),
        enabled: true,
    }])));
}

fn populate_extensions(shots: &Shots) {
    let data = shots.ui.global::<ExtensionsData>();
    let lavender = Color::from_argb_encoded(0xffc7c2ff);
    let green = Color::from_argb_encoded(0xff8adab0);
    let amber = Color::from_argb_encoded(0xfffcd34d);
    let orange = Color::from_argb_encoded(0xffebad7d);
    let gray = Color::from_argb_encoded(0xffb7b7bf);

    let archive = ExtensionCardData {
        key: 0,
        name: "Archive Index".into(),
        author: "Archive contributors".into(),
        version: "2.4.0".into(),
        kind: "Anime torrent".into(),
        description:
            "Search seasonal releases and browse recent uploads from the community archive.".into(),
        icon_kind: 1,
        trust: "Bundled".into(),
        trust_tone: lavender,
        status: "Update available".into(),
        status_tone: green,
        installed: true,
        update: true,
        docs: true,
        code: true,
        ..Default::default()
    };
    let screening = ExtensionCardData {
        key: 1,
        name: "Night Screening".into(),
        author: "Screening collective".into(),
        version: "1.1.3".into(),
        kind: "Online streaming".into(),
        description: "Stream episodes with configurable audio and subtitle preferences.".into(),
        icon_kind: 2,
        trust: "Trusted".into(),
        trust_tone: Color::from_argb_encoded(0xffb8cdea),
        status: "Enabled".into(),
        status_tone: green,
        installed: true,
        ..Default::default()
    };
    let chapters = ExtensionCardData {
        key: 2,
        name: "Chapter Shelf".into(),
        author: "Shelf contributors".into(),
        version: "0.9.2".into(),
        kind: "Manga".into(),
        description: "Find chapters across community translations in multiple languages.".into(),
        icon_kind: 3,
        trust: "Unverified".into(),
        trust_tone: amber,
        status: "Invalid".into(),
        status_tone: orange,
        installed: true,
        broken: true,
        ..Default::default()
    };
    let palette = ExtensionCardData {
        key: 3,
        name: "After Dusk".into(),
        author: "Studio Meridian".into(),
        version: "1.0.0".into(),
        kind: "Palettes".into(),
        description: "A slate palette with indigo accents and warmer interface text.".into(),
        icon_kind: 9,
        trust: "Bundled".into(),
        trust_tone: lavender,
        status: "Disabled".into(),
        status_tone: gray,
        installed: true,
        ..Default::default()
    };

    data.set_tab(0);
    data.set_update_count(1);
    data.set_groups(ModelRc::new(VecModel::from(vec![ExtensionGroupData {
        title: "Installed".into(),
        cards: ModelRc::new(VecModel::from(vec![
            archive.clone(),
            screening,
            chapters,
            palette,
        ])),
    }])));
    data.set_detail(archive);
    data.set_detail_installed(true);
    data.set_detail_enabled(true);
    data.set_detail_updatable(true);
    data.set_language("English · Multi".into());
    data.set_permissions(ModelRc::new(VecModel::from(vec![
        ExtensionNote {
            text: "Connect to public websites".into(),
            tone: gray,
        },
        ExtensionNote {
            text: "Known domains · archive.example.org".into(),
            tone: gray,
        },
    ])));
    data.set_provider_summary("Smart search".into());
    data.set_preferences(ModelRc::new(VecModel::from(vec![
        ExtensionPreferenceData {
            key: "mirror".into(),
            label: "Preferred mirror".into(),
            kind: 2,
            selected: 0,
            options: ModelRc::new(VecModel::from(vec!["Primary".into(), "Secondary".into()])),
            option_values: ModelRc::new(VecModel::from(vec!["primary".into(), "secondary".into()])),
            ..Default::default()
        },
        ExtensionPreferenceData {
            key: "recent".into(),
            label: "Show recent uploads".into(),
            kind: 1,
            value: "true".into(),
            ..Default::default()
        },
        ExtensionPreferenceData {
            key: "token".into(),
            label: "Access token".into(),
            kind: 3,
            has_secret: true,
            ..Default::default()
        },
    ])));
}

fn populate_autodl(shots: &Shots) {
    let data = shots.ui.global::<AutoDownloaderData>();
    let field = |id: &str, label: &str, value: &str| AutoField {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        ..Default::default()
    };

    data.set_available(true);
    data.set_pending(2);
    data.set_tab(0);
    data.set_editor(0);
    data.set_rules(ModelRc::new(VecModel::from(vec![
        AutoRuleRow {
            id: "1".into(),
            title: "Glass Harbor".into(),
            detail: "Next missing episode · North · 1080p".into(),
            cover: still(130),
            enabled: true,
        },
        AutoRuleRow {
            id: "2".into(),
            title: "Orbit of Ash".into(),
            detail: "Episode range · 1-12 · North · 1080p".into(),
            cover: still(74),
            enabled: false,
        },
    ])));
    data.set_profiles(ModelRc::new(VecModel::from(vec![AutoListRow {
        id: "1".into(),
        title: "Preferred 1080p".into(),
        detail: "3 conditions · Minimum score 15 · 20 min delay".into(),
        ..Default::default()
    }])));
    data.set_queue(ModelRc::new(VecModel::from(vec![AutoListRow {
        id: "32".into(),
        title: "Orbit of Ash".into(),
        detail: "[North] Orbit of Ash - 04 (1080p)".into(),
        state: "Downloading".into(),
        tone: 1,
        retry: false,
    }])));
    data.set_identity(ModelRc::new(VecModel::from(vec![
        field("anilist", "AniList ID", "9851"),
        field("name", "Title", "Glass Harbor"),
    ])));
    data.set_episodes(ModelRc::new(VecModel::from(vec![
        field("episode-number", "Episode number or range", ""),
        field("offset", "Add to release episode numbers", "-12"),
    ])));
    data.set_filters(ModelRc::new(VecModel::from(vec![
        field("groups", "Release groups", "North"),
        field("resolutions", "Resolutions", "1080"),
    ])));
    data.set_sources(ModelRc::new(VecModel::from(vec![
        field("providers", "Provider IDs", "rss:4"),
    ])));
    data.set_settings(ModelRc::new(VecModel::from(vec![
        field("client-directory", "External client path", "/shared/anime"),
    ])));
    data.set_feed_form(ModelRc::new(VecModel::from(vec![
        field("feed-name", "Name", "North releases"),
        field("feed-url", "Feed URL", "https://example.org/rss"),
    ])));
}

fn populate_match_inbox(shots: &Shots) {
    let data = shots.ui.global::<MatchInboxData>();

    data.set_tabs(ModelRc::new(VecModel::from(vec![
        "To review (2)".into(),
        "Scans".into(),
        "Ignored".into(),
        "Hidden".into(),
        "Issues (1)".into(),
    ])));
    data.set_tab(0);
    data.set_selected(1);
    data.set_roots(ModelRc::new(VecModel::from(vec![InboxRootRow {
        path: "/home/me/Videos/Anime".into(),
        status: "Ready".into(),
    }])));
    data.set_groups(ModelRc::new(VecModel::from(vec![InboxGroupRow {
        folder: "Frieren".into(),
        path: "/home/me/Videos/Anime/Frieren".into(),
        active: true,
        files: ModelRc::new(VecModel::from(vec![InboxFileRow {
            name: "Frieren - 01 (1080p).mkv".into(),
            detail: "Needs review · low confidence".into(),
            selected: true,
            suggestions: ModelRc::new(VecModel::from(vec![InboxSuggestion {
                name: "Frieren: Beyond Journey's End".into(),
                id: "AniList 154587".into(),
                reason: "Score 92 · title +80 · year +12".into(),
            }])),
        }])),
    }])));
    data.set_scan_rows(ModelRc::default());
}

fn render_pages_b(folder: &str, width: u32, height: u32, animate: bool) {
    let Some(shots) = motion_shots(folder, PhysicalSize::new(width, height)) else {
        return;
    };

    populate_downloads(&shots);
    shots.ui.set_page(PageKind::Downloads);
    settle(&shots);
    shots.take("01-downloads-queue.png");

    shots.ui.global::<DownloadsData>().set_tab(1);
    settle(&shots);
    shots.take("02-downloads-saved.png");

    shots.ui.global::<DownloadsData>().set_settings_open(true);
    settle(&shots);
    shots.take("03-downloads-settings.png");
    shots.ui.global::<DownloadsData>().set_settings_open(false);
    settle(&shots);

    if animate {
        let model = std::rc::Rc::new(VecModel::from(vec![
            DownloadQueueRow {
                key: "a".into(),
                title: "Planet Earth · Episode 4: Caves".into(),
                subtitle: "Living Room (Plex) · 1080p".into(),
                status: "Downloading".into(),
                progress: 0.25,
                progress_text: "25% · 550 MB / 2.2 GB".into(),
                speed: "18.4 MB/s".into(),
                running: true,
                paused: false,
                failed: false,
                waiting: false,
                leaving: false,
                tone: Color::from_argb_u8(255, 117, 188, 160),
            },
            DownloadQueueRow {
                key: "b".into(),
                title: "Frieren · Chapter 12".into(),
                subtitle: "Mangafire · Original".into(),
                status: "Downloading".into(),
                progress: 0.85,
                progress_text: "85% · 20/24 files".into(),
                speed: "6.2 MB/s".into(),
                running: true,
                paused: false,
                failed: false,
                waiting: false,
                leaving: false,
                tone: Color::from_argb_u8(255, 117, 188, 160),
            },
        ]));

        shots.ui.global::<DownloadsData>().set_tab(0);
        shots
            .ui
            .global::<DownloadsData>()
            .set_queue(ModelRc::from(model.clone()));
        settle(&shots);
        if let Some(mut row0) = slint::Model::row_data(&*model, 0) {
            row0.progress = 0.78;
            row0.progress_text = "78% · 1.7 GB / 2.2 GB".into();
            slint::Model::set_row_data(&*model, 0, row0);
        }
        if let Some(mut row1) = slint::Model::row_data(&*model, 1) {
            row1.progress = 1.0;
            row1.progress_text = "100% · Saved".into();
            row1.status = "Saved".into();
            row1.speed = "".into();
            row1.running = false;
            row1.leaving = true;
            slint::Model::set_row_data(&*model, 1, row1);
        }
        shots.strip("strip-downloads-leave", 12);
    }

    populate_extensions(&shots);
    shots.ui.set_page(PageKind::Extensions);
    settle(&shots);
    shots.take("04-extensions-installed.png");

    shots.ui.global::<ExtensionsData>().set_detail_open(true);
    if animate {
        shots.strip("strip-extensions-sheet-open", 12);
    } else {
        settle(&shots);
    }
    shots.take("05-extensions-sheet.png");
    shots.ui.global::<ExtensionsData>().set_detail_open(false);
    if animate {
        shots.strip("strip-extensions-sheet-close", 5);
    } else {
        settle(&shots);
    }

    populate_autodl(&shots);
    shots.ui.set_page(PageKind::AutoDownloader);
    settle(&shots);
    shots.take("06-autodl-rules.png");

    shots.ui.global::<AutoDownloaderData>().set_editor(1);
    shots
        .ui
        .global::<AutoDownloaderData>()
        .set_editor_title("Edit Glass Harbor".into());
    settle(&shots);
    shots.take("07-autodl-editor.png");
    shots.ui.global::<AutoDownloaderData>().set_editor(0);

    populate_match_inbox(&shots);
    shots.ui.set_page(PageKind::MatchInbox);
    settle(&shots);
    shots.take("08-match-inbox.png");

    shots
        .ui
        .global::<InboxPreview>()
        .set_changes(ModelRc::new(VecModel::from(vec![
            "Frieren - 01 (1080p).mkv\n→ Match to AniList 154587".into(),
        ])));
    settle(&shots);
    shots.take("09-match-inbox-preview.png");
    shots
        .ui
        .global::<InboxPreview>()
        .set_changes(ModelRc::default());

    let accounts = shots.ui.global::<AccountsData>();

    accounts.set_account_state("Local lists active".into());
    accounts.set_trackers(trackers());
    shots.ui.set_page(PageKind::Accounts);
    settle(&shots);
    shots.take("10-accounts.png");

    let sign_in = shots.ui.global::<SignInData>();

    sign_in.set_step(SignInStep::Choose);
    shots.ui.set_page(PageKind::SignIn);
    settle(&shots);
    shots.take("11-sign-in-choose.png");

    sign_in.set_backend("Jellyfin".into());
    sign_in.set_quick_connect_offered(true);
    sign_in.set_step(SignInStep::Server);
    if animate {
        shots.strip("strip-sign-in-forward", 14);
    } else {
        settle(&shots);
    }
    sign_in.set_error("The server rejected the sign-in credentials.".into());
    settle(&shots);
    shots.take("12-sign-in-error.png");

    sign_in.set_error("".into());
    sign_in.set_step(SignInStep::QuickConnect);
    sign_in.set_code("482913".into());
    sign_in.set_status("Waiting for you to approve the code".into());
    settle(&shots);
    shots.take("13-sign-in-code.png");

    let onboarding = shots.ui.global::<OnboardingData>();

    onboarding.set_profile(profile(0, "Jordan", 0, false, true));
    onboarding.set_name("Jordan".into());
    onboarding.set_step(0);
    shots.ui.set_page(PageKind::Onboarding);
    settle(&shots);
    shots.take("14-onboarding-0.png");

    onboarding.set_step(1);
    if animate {
        shots.strip("strip-onboarding-forward", 14);
    } else {
        settle(&shots);
    }
    shots.take("15-onboarding-1.png");

    onboarding.set_step(4);
    settle(&shots);
    shots.take("16-onboarding-4.png");

    let profiles = shots.ui.global::<ProfilesData>();
    let everyone = vec![
        profile(0, "Jordan", 0, false, true),
        profile(1, "Sam", 2, true, false),
        profile(2, "Kids", 4, false, false),
    ];

    profiles.set_profiles(ModelRc::new(VecModel::from(everyone)));
    profiles.set_unlocking(-1);
    shots.ui.set_page(PageKind::Profiles);
    settle(&shots);
    shots.take("17-profiles.png");

    profiles.set_unlocking(1);
    profiles.set_unlocking_name("Sam".into());
    profiles.set_notice("Wrong PIN. Try again.".into());
    if animate {
        shots.strip("strip-profiles-pin", 12);
    } else {
        settle(&shots);
    }
    shots.take("18-profiles-pin.png");

    shots
        .ui
        .global::<ShellLayout>()
        .set_edge(NavigationEdge::Left);
    shots.ui.set_page(PageKind::Downloads);
    settle(&shots);
    shots.take("19-downloads-rail-left.png");

    shots
        .ui
        .global::<ShellLayout>()
        .set_edge(NavigationEdge::Bottom);
    settle(&shots);
    shots.take("20-downloads-bar-bottom.png");
}

#[test]
#[ignore = "renders UI-PAGES-B pages and motion strips into AKARU_REVIEW_SHOTS"]
fn review_pages_b_wide() {
    render_pages_b("UI-PAGES-B/1920", 1920, 1080, false);
}

#[test]
#[ignore = "renders UI-PAGES-B pages and motion strips into AKARU_REVIEW_SHOTS"]
fn review_pages_b_regular() {
    render_pages_b("UI-PAGES-B/1440", 1440, 900, true);
}

#[test]
#[ignore = "renders UI-PAGES-B pages and motion strips into AKARU_REVIEW_SHOTS"]
fn review_pages_b_compact() {
    render_pages_b("UI-PAGES-B/1024", 1024, 640, false);
}
