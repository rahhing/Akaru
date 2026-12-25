use std::collections::BTreeSet;

use akaru_app::{LibraryRootId, link::LinkPreferences, streaming::StreamingSettings};

use super::{sources::Provider, *};

const BEFORE: &[&str] = &[
    "navigation.expand",
    "navigation.keep-expanded",
    "navigation.solid",
    "navigation.hide-menu",
    "motion.reduce",
    "discord",
    "discord.cover-art",
    "discord.reading",
    "open.appearance",
    "appearance.navigation-style",
    "appearance.navigation-transparency",
    "appearance.navigation-blur",
    "appearance.continue-card-size",
    "appearance.media-card-size",
    "appearance.hide-spoilers",
    "home.backdrop",
    "home.section:",
    "home.libraries",
    "home.no-libraries",
    "home.loading",
    "home.pin:",
    "home.refresh",
    "home.reset",
    "library.remove:",
    "library.add",
    "open.inbox",
    "live-tv.enabled",
    "live-tv.servers",
    "live-tv.guide",
    "read-aloud",
    "manga.mode",
    "manga.fit",
    "manga.direction",
    "manga.stretch",
    "manga.gap",
    "manga.gap-shadow",
    "manga.progress",
    "manga.offset",
    "manga.zoom",
    "books.mode",
    "books.theme",
    "books.size",
    "books.line",
    "books.margins",
    "books.width",
    "binge.intro",
    "binge.recap",
    "binge.credits",
    "binge.next",
    "player.opengl",
    "player.details",
    "streaming.show-online",
    "streaming.online-provider",
    "streaming.dub",
    "streaming.show-torrents",
    "streaming.torrent-provider",
    "streaming.resolution",
    "streaming.auto",
    "streaming.client",
    "streaming.edit-client",
    "streaming.show-debrid",
    "streaming.active-debrid",
    "streaming.account:0",
    "streaming.account:1",
    "streaming.account:2",
    "streaming.account:3",
    "streaming.extensions",
    "autodl.enabled",
    "autodl.target",
    "open.autodl",
    "downloads.folder",
    "downloads.folder-reset",
    "downloads.concurrency",
    "downloads.per-server",
    "downloads.free",
    "shortcuts.reset",
    "transfer.export",
    "transfer.import",
    "about.version",
    "link.enabled",
    "link.library",
    "link.remote",
    "link.host",
    "link.open",
];

const REMOVED: &[&str] = &[
    "navigation.solid",
    "navigation.hide-menu",
    "appearance.navigation-blur",
    "player.details",
    "streaming.show-online",
    "streaming.show-torrents",
    "streaming.show-debrid",
];

const NEW_CONTROLS: &[&str] = &[
    "appearance.theme",
    "appearance.themes",
    "appearance.accent",
    "appearance.custom-accent",
    "appearance.background",
    "appearance.style",
    "player.style",
    "player.pause-screen",
    "player.audio-language",
    "player.subtitle-language",
    "player.subtitles",
    "player.subtitle-size",
    "navigation.labels",
    "navigation.position",
    "open.accounts",
    "open.servers",
    "open.requests",
    "sources.torrents",
    "sources.online",
    "sources.manga",
    "sources.novels",
    "sources.catalogs",
    "more:theme",
    "more:downloads",
    "more:books",
    "more:manga",
    "more:shortcuts",
];

fn inventory() -> Vec<SettingRow> {
    let state = State::default();
    let roots = [LibraryRoot::new(
        LibraryRootId::new("films"),
        "/Media/Films",
    )];
    let streaming = StreamingSettings {
        torrent_client: TorrentClient::QBittorrent,
        ..Default::default()
    };
    let presence = PresencePreferences {
        discord: true,
        ..Default::default()
    };
    let providers = ["Nyaa", "AnimeTosho"].map(|name| Provider {
        id: name.to_lowercase(),
        name: name.to_owned(),
    });
    let sources = Sources {
        offered: [1; 5],
        torrents: providers.to_vec(),
        online: providers.to_vec(),
        ..Default::default()
    };
    let downloads = EngineSettings {
        custom_root: Some("/Media/Downloads".into()),
        ..Default::default()
    };
    let link = LinkPreferences {
        enabled: true,
        ..Default::default()
    };
    let bindings = shortcuts::bindings().collect::<Vec<_>>();
    let mut rows = Vec::new();

    for mut group in [
        appearance_rows(&state.settings),
        home_rows(&state),
        library_rows(&roots, false),
        live_tv_rows(true),
        player_rows(&Default::default(), &state.settings),
        reading_rows(state.manga, state.books),
        source_rows(&sources, &streaming, Some([true; 4])),
        streaming_rows(&streaming),
        download_rows(&downloads, None),
        auto_download_rows(&Default::default(), &streaming),
        app_rows(presence),
        link_rows(&link, &roots),
        transfer_rows(),
        shortcut_rows(&bindings, &state.settings),
        about_rows(),
    ] {
        arrange(&mut group, &[], true);
        rows.extend(group);
    }

    let loading = State {
        home_loading: true,
        home_libraries: vec![HomeLibraryChoice {
            source: HomeLibrary::Local("films".into()),
            name: "Films".into(),
            detail: "On this device".into(),
        }],
        ..Default::default()
    };

    rows.extend(
        home_rows(&loading)
            .into_iter()
            .filter(|row| row.id == "home.loading" || row.id.starts_with("home.pin:")),
    );
    rows
}

#[test]
fn settings_inventory_keeps_every_id_except_the_retired_switches() {
    let mut before: BTreeSet<String> = BEFORE.iter().copied().map(str::to_owned).collect();
    let mut after = BTreeSet::new();
    let mut ids = BTreeSet::new();

    before.extend(LICENSES.iter().map(|(name, _)| format!("license:{name}")));
    before.extend(shortcuts::bindings().map(|binding| format!("shortcut:{}", binding.id)));

    for row in inventory() {
        let id = row.id.as_str();

        assert!(ids.insert(row.id.to_string()), "duplicate setting {id}");

        let family = ["home.section:", "home.pin:", "library.remove:"]
            .into_iter()
            .find(|prefix| id.starts_with(prefix))
            .unwrap_or(id);

        if family == "navigation.labels" {
            after.extend([
                "navigation.expand".into(),
                "navigation.keep-expanded".into(),
            ]);
        }
        after.insert(family.to_owned());
    }

    assert_eq!(
        before.difference(&after).cloned().collect::<BTreeSet<_>>(),
        REMOVED.iter().copied().map(str::to_owned).collect()
    );
    assert_eq!(
        after.difference(&before).cloned().collect::<BTreeSet<_>>(),
        NEW_CONTROLS.iter().copied().map(str::to_owned).collect()
    );
}

#[test]
fn every_choice_has_room_for_its_longest_name() {
    const LETTER: f32 = 7.0;
    const EDGES: f32 = 20.0;
    const USUAL: f32 = 92.0;
    const SIDE_BY_SIDE: usize = 4;

    let choices = inventory().into_iter().filter(|row| {
        row.kind == SettingControl::Choice && row.options.row_count() <= SIDE_BY_SIDE
    });

    for row in choices {
        let space = if row.width > 0.0 {
            row.width / row.options.row_count() as f32
        } else {
            USUAL
        };

        for option in row.options.iter() {
            let needed = option.chars().count() as f32 * LETTER + EDGES;

            assert!(needed <= space, "{}: {option} has {space}", row.id);
        }
    }
}

#[test]
fn search_can_find_a_sentence_keyword_or_choice_inside_closed_options() {
    let mut rows = reading_rows(Default::default(), Default::default());

    arrange(&mut rows, &[], true);

    let catalog = [(SettingsPanel::Reading, rows)];
    for (query, expected) in [
        ("voice", "read-aloud"),
        ("tts", "read-aloud"),
        ("download voices", "read-aloud"),
        ("manga zoom", "manga.zoom"),
        ("larger edge", "manga.fit"),
        ("fit width", "manga.fit"),
        ("sepia", "books.theme"),
        ("books width", "books.width"),
    ] {
        let hits = results(&catalog, query);

        assert!(
            hits.iter().any(|row| row.id == expected
                && row.kind == SettingControl::Result
                && row.detail.contains("Reading")),
            "{query}"
        );
    }
}

#[test]
fn home_slots_track_identity_across_reorders_and_reject_invalid_moves() {
    let mut state = State::default();

    state.home.set_visible(2, false);

    let originals = state.home.items().to_vec();

    for (from, to) in [(2, 0), (0, 7), (3, 5), (1, 0), (7, 2)] {
        assert!(move_section(&mut state, from, to, false));
        for (slot, &position) in state.home_slots.iter().enumerate() {
            assert_eq!(state.home.items()[position], originals[slot]);
        }
    }

    let layout = state.home.clone();

    assert!(!move_section(&mut state, 0, usize::MAX, false));
    assert!(!move_section(&mut state, 99, 2, false));
    assert_eq!(layout, state.home);
    assert!(move_section(&mut state, 2, 3, true));
    assert!(state.home.items()[3].visible);
}
