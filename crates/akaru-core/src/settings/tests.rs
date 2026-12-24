use akaru_store::{Record, RecordError};

use super::{
    AppearanceSettings, CardSize, HomeLayout, MenuItem, NavigationLabels, NavigationPosition,
    NavigationStyle, PlayerStyle, ProfileSettings, ProfileSettingsV12, Rgb, SettingsError,
    SettingsTransferError, ShortcutOverride, StreamingSettings, SubtitleMode,
    legacy::{
        AppearanceSettingsV1, AppearanceSettingsV2, AppearanceSettingsV3, AppearanceSettingsV4,
        InterfaceSettingsV1, NavigationSettingsV1, NavigationSettingsV2, PlayerSettingsV1,
        PlayerSettingsV2, ProfileSettingsV1, ProfileSettingsV2, ProfileSettingsV3,
        ProfileSettingsV4, ProfileSettingsV5, ProfileSettingsV6, ProfileSettingsV7,
        ProfileSettingsV8, ProfileSettingsV10, ProfileSettingsV11,
    },
};

#[test]
fn version_one_records_keep_their_interface_and_gain_default_appearance() {
    let old = ProfileSettingsV1 {
        interface: InterfaceSettingsV1 {
            navigation: NavigationSettingsV1 {
                expand_sidebar_on_hover: true,
                ..Default::default()
            },
            ..Default::default()
        },
        home: Default::default(),
    };
    let payload = postcard::to_allocvec(&old).unwrap();
    let upgraded = ProfileSettings::upgrade(1, &payload).unwrap();

    assert_eq!(upgraded.interface.theme, old.interface.theme);
    assert_eq!(
        upgraded.interface.accessibility,
        old.interface.accessibility
    );
    assert_eq!(
        upgraded.interface.navigation.labels,
        NavigationLabels::OnHover
    );
    assert_eq!(upgraded.home, old.home);
    assert_eq!(
        upgraded.appearance.navigation_position,
        NavigationPosition::Style
    );
    assert!(upgraded.shortcuts.is_empty());
    assert!(ProfileSettings::upgrade(10, &payload).is_err());
}

#[test]
fn version_two_records_keep_player_and_appearance_settings() {
    let appearance = AppearanceSettingsV1 {
        navigation_position: NavigationPosition::Right,
        ..Default::default()
    };
    let old = ProfileSettingsV2 {
        interface: Default::default(),
        home: Default::default(),
        appearance,
        player: PlayerSettingsV1 {
            volume: 39,
            ..Default::default()
        },
        shortcuts: Vec::new(),
    };
    let payload = postcard::to_allocvec(&old).unwrap();
    let upgraded = ProfileSettings::upgrade(2, &payload).unwrap();

    assert_eq!(upgraded.appearance, old.appearance.into());
    assert_eq!(upgraded.player, old.player.clone().into());
    assert_eq!(upgraded.player.volume, 39);
    assert_eq!(upgraded.streaming, Default::default());
}

#[test]
fn version_three_records_keep_everything_and_hide_video_details() {
    let old = ProfileSettingsV3 {
        interface: Default::default(),
        home: Default::default(),
        appearance: Default::default(),
        player: PlayerSettingsV1 {
            volume: 42,
            force_opengl: Some(true),
            ..Default::default()
        },
        shortcuts: Vec::new(),
        streaming: StreamingSettings {
            dub: true,
            ..Default::default()
        },
    };
    let payload = postcard::to_allocvec(&old).unwrap();
    let upgraded = ProfileSettings::upgrade(3, &payload).unwrap();

    assert_eq!(upgraded.player.volume, 42);
    assert_eq!(upgraded.player.force_opengl, Some(true));
    assert!(!upgraded.player.show_video_details);
    assert!(upgraded.streaming.dub);
}

#[test]
fn version_four_records_keep_everything_and_leave_the_sidebar_unpinned() {
    let old = ProfileSettingsV4 {
        interface: InterfaceSettingsV1 {
            navigation: NavigationSettingsV1 {
                expand_sidebar_on_hover: true,
                disable_sidebar_transparency: true,
                ..Default::default()
            },
            ..Default::default()
        },
        home: Default::default(),
        appearance: Default::default(),
        player: PlayerSettingsV2 {
            volume: 57,
            show_video_details: true,
            ..Default::default()
        },
        shortcuts: Vec::new(),
        streaming: Default::default(),
    };
    let payload = postcard::to_allocvec(&old).unwrap();
    let upgraded = ProfileSettings::upgrade(4, &payload).unwrap();
    let navigation = &upgraded.interface.navigation;

    assert_eq!(navigation.labels, NavigationLabels::OnHover);
    assert_eq!(upgraded.appearance.navigation_transparency, 0);
    assert_eq!(upgraded.player.volume, 57);
    assert!(upgraded.player.show_video_details);
}

#[test]
fn version_five_card_sizes_default_to_unchanged() {
    let old = ProfileSettingsV5 {
        interface: Default::default(),
        home: Default::default(),
        appearance: AppearanceSettingsV1 {
            navigation_position: NavigationPosition::Bottom,
            accent: Some(Rgb(1, 2, 3)),
            extension_theme: Some("example".into()),
        },
        player: Default::default(),
        shortcuts: Vec::new(),
        streaming: Default::default(),
    };
    let payload = postcard::to_allocvec(&old).unwrap();
    let upgraded = ProfileSettings::upgrade(5, &payload).unwrap();

    assert_eq!(upgraded.appearance, old.appearance.into());
    assert_eq!(
        upgraded.appearance.continue_watching_card_size,
        CardSize::Default
    );
    assert_eq!(upgraded.appearance.media_card_size, CardSize::Default);
}

#[test]
fn version_six_keeps_card_sizes_and_defaults_to_classic_navigation() {
    let old = ProfileSettingsV6 {
        interface: Default::default(),
        home: Default::default(),
        appearance: AppearanceSettingsV2 {
            navigation_position: NavigationPosition::Right,
            continue_watching_card_size: CardSize::Large,
            media_card_size: CardSize::Compact,
            ..Default::default()
        },
        player: Default::default(),
        shortcuts: Vec::new(),
        streaming: Default::default(),
    };
    let upgraded = ProfileSettings::upgrade(6, &postcard::to_allocvec(&old).unwrap()).unwrap();
    let expected: AppearanceSettings = old.appearance.into();

    assert_eq!(
        upgraded.appearance,
        AppearanceSettings {
            navigation_transparency: 40,
            ..expected
        }
    );
    assert_eq!(
        upgraded.appearance.navigation_style,
        NavigationStyle::Classic
    );
}

#[test]
fn version_seven_preserves_style_and_opens_up_the_navigation() {
    let old = ProfileSettingsV7 {
        interface: Default::default(),
        home: Default::default(),
        appearance: AppearanceSettingsV3 {
            navigation_style: NavigationStyle::Floating,
            navigation_position: NavigationPosition::Right,
            continue_watching_card_size: CardSize::Large,
            ..Default::default()
        },
        player: Default::default(),
        shortcuts: Vec::new(),
        streaming: Default::default(),
    };
    let upgraded = ProfileSettings::upgrade(7, &postcard::to_allocvec(&old).unwrap()).unwrap();

    assert_eq!(
        upgraded.appearance.navigation_style,
        NavigationStyle::Floating
    );
    assert_eq!(upgraded.appearance.navigation_transparency, 40);
    assert_eq!(
        upgraded.appearance.navigation_position,
        NavigationPosition::Right
    );
}

#[test]
fn old_navigation_migrates_in_stored_profiles_and_backups() {
    for (expand, keep, labels) in [
        (false, false, NavigationLabels::OnHover),
        (false, true, NavigationLabels::OnHover),
        (true, false, NavigationLabels::OnHover),
        (true, true, NavigationLabels::Always),
    ] {
        for (version, solid, percent, expected) in [
            (9, false, 0, 40),
            (10, false, 0, 0),
            (10, true, 65, 0),
            (10, false, 65, 65),
            (10, false, 100, 40),
        ] {
            let mut old = ProfileSettingsV10::default();

            let nav = &mut old.interface.navigation;

            nav.expand_sidebar_on_hover = expand;
            nav.keep_sidebar_expanded = keep;
            nav.disable_sidebar_transparency = solid;
            nav.hide_top_navbar = Some(true);
            nav.unpinned_items = vec![MenuItem::Music];
            old.appearance.navigation_position = NavigationPosition::Right;
            old.appearance.navigation_transparency = percent;
            old.appearance._navigation_blur = true;
            old.player.volume = 55;

            let upgraded =
                ProfileSettings::upgrade(version, &postcard::to_allocvec(&old).unwrap()).unwrap();

            assert_eq!(upgraded.interface.navigation.labels, labels);
            assert_eq!(
                upgraded.interface.navigation.unpinned_items,
                old.interface.navigation.unpinned_items
            );
            assert_eq!(upgraded.appearance.navigation_transparency, expected);
            assert_eq!(
                upgraded.appearance.navigation_position,
                NavigationPosition::Right
            );
            assert_eq!(upgraded.player.volume, 55);

            if version == 10 {
                let backup = akaru_export::export_profile_settings(&old).unwrap();

                assert_eq!(ProfileSettings::import(&backup).unwrap(), upgraded);
            }
        }
    }
}

#[test]
fn a_place_nobody_chose_becomes_match_the_style() {
    use NavigationPosition::{Bottom, Left, Right, Style, Top};

    for (stored, expected) in [(Left, Style), (Right, Right), (Top, Top), (Bottom, Bottom)] {
        let mut old = ProfileSettingsV10::default();

        old.appearance.navigation_position = stored;

        let upgraded = ProfileSettings::upgrade(10, &postcard::to_allocvec(&old).unwrap()).unwrap();

        assert_eq!(upgraded.appearance.navigation_position, expected);
    }

    for (stored, expected) in [(Top, Style), (Left, Left), (Right, Right), (Bottom, Bottom)] {
        let mut old = ProfileSettingsV11::default();

        old.appearance.navigation_position = stored;

        let upgraded = ProfileSettings::upgrade(11, &postcard::to_allocvec(&old).unwrap()).unwrap();

        assert_eq!(upgraded.appearance.navigation_position, expected);
    }
}

#[test]
fn new_profiles_match_the_style_and_keep_later_navigation_choices() {
    let mut settings = ProfileSettings::default();

    assert_eq!(
        settings.appearance.navigation_position,
        NavigationPosition::Style
    );
    assert_eq!(settings.appearance.navigation_transparency, 40);
    assert_eq!(settings.interface.navigation.label_choice(), "On hover");

    for (position, choice) in [
        (NavigationPosition::Top, "Icons only"),
        (NavigationPosition::Left, "Icons only"),
        (NavigationPosition::Right, "On hover"),
        (NavigationPosition::Bottom, "Always"),
    ] {
        settings.appearance.navigation_position = position;
        settings.interface.navigation.set_label_choice(choice);
        settings.interface.navigation.set_label_choice("invalid");

        let payload = postcard::to_allocvec(&settings).unwrap();
        let stored: ProfileSettings = postcard::from_bytes(&payload).unwrap();

        assert_eq!(stored, settings);
        assert_eq!(stored.interface.navigation.label_choice(), choice);
        assert_eq!(
            ProfileSettings::import(&stored.export().unwrap()).unwrap(),
            settings
        );
    }
}

#[test]
fn removed_navigation_styles_load_as_classic_without_losing_profile_settings() {
    #[derive(serde::Serialize)]
    struct LegacyAppearance<'a> {
        navigation_position: NavigationPosition,
        accent: Option<Rgb>,
        extension_theme: Option<String>,
        continue_watching_card_size: CardSize,
        media_card_size: CardSize,
        navigation_style: &'a str,
        navigation_transparency: u8,
        navigation_blur: bool,
    }

    #[derive(serde::Serialize)]
    struct LegacyProfile<'a> {
        interface: InterfaceSettingsV1<NavigationSettingsV2>,
        home: HomeLayout,
        appearance: LegacyAppearance<'a>,
        player: PlayerSettingsV2,
        shortcuts: Vec<ShortcutOverride>,
        streaming: StreamingSettings,
    }

    for style in ["glass", "accent", "grouped"] {
        let legacy = LegacyProfile {
            interface: Default::default(),
            home: Default::default(),
            appearance: LegacyAppearance {
                navigation_position: NavigationPosition::Bottom,
                accent: Some(Rgb(31, 83, 177)),
                extension_theme: None,
                continue_watching_card_size: CardSize::Large,
                media_card_size: CardSize::Compact,
                navigation_style: style,
                navigation_transparency: 48,
                navigation_blur: true,
            },
            player: Default::default(),
            shortcuts: Vec::new(),
            streaming: Default::default(),
        };
        let bytes = postcard::to_allocvec(&legacy).unwrap();
        let stored = ProfileSettings::upgrade(10, &bytes).unwrap();
        let exported = akaru_export::export_profile_settings(&legacy).unwrap();
        let imported = ProfileSettings::import(&exported).unwrap();

        assert_eq!(stored, imported);
        assert_eq!(stored.appearance.navigation_style, NavigationStyle::Classic);
        assert_eq!(
            stored.appearance.navigation_position,
            NavigationPosition::Bottom
        );
        assert_eq!(stored.appearance.navigation_transparency, 48);
        assert_eq!(stored.appearance.accent, Some(Rgb(31, 83, 177)));
        assert_eq!(
            stored.appearance.continue_watching_card_size,
            CardSize::Large
        );
        assert_eq!(stored.appearance.media_card_size, CardSize::Compact);
    }
}

#[test]
fn version_eight_keeps_navigation_transparency() {
    let old = ProfileSettingsV8 {
        interface: Default::default(),
        home: Default::default(),
        appearance: AppearanceSettingsV4 {
            navigation_style: NavigationStyle::Floating,
            navigation_position: NavigationPosition::Bottom,
            navigation_transparency: 75,
            ..Default::default()
        },
        player: Default::default(),
        shortcuts: vec![],
        streaming: Default::default(),
    };
    let upgraded = ProfileSettings::upgrade(8, &postcard::to_allocvec(&old).unwrap()).unwrap();

    assert_eq!(upgraded.appearance, old.appearance.into());
    assert_eq!(upgraded.appearance.navigation_transparency, 75);
}

#[test]
fn version_eleven_keeps_everything_and_starts_with_the_usual_style() {
    let mut old = ProfileSettingsV11::default();

    old.interface.navigation.labels = NavigationLabels::Always;
    old.appearance.navigation_position = NavigationPosition::Bottom;
    old.appearance.navigation_transparency = 0;
    old.appearance.media_card_size = CardSize::Large;
    old.player.volume = 35;
    old.player.audio_language = "ja".into();
    old.player.show_video_details = true;

    let payload = postcard::to_allocvec(&old).unwrap();
    let upgraded = ProfileSettings::upgrade(11, &payload).unwrap();
    let backup = akaru_export::export_profile_settings(&old).unwrap();

    assert_eq!(upgraded.appearance.style, "");
    assert_eq!(
        upgraded.appearance.navigation_position,
        NavigationPosition::Bottom
    );
    assert_eq!(upgraded.appearance.navigation_transparency, 0);
    assert_eq!(upgraded.appearance.media_card_size, CardSize::Large);
    assert_eq!(upgraded.player.style, PlayerStyle::Match);
    assert!(upgraded.player.pause_screen);
    assert_eq!(upgraded.player.volume, 35);
    assert_eq!(upgraded.player.audio_language, "ja");
    assert!(upgraded.player.show_video_details);
    assert_eq!(upgraded.interface, old.interface);
    assert_eq!(ProfileSettings::import(&backup).unwrap(), upgraded);
}

#[test]
fn version_twelve_starts_in_english_unless_a_language_was_chosen() {
    for (stored, expected) in [("", "en"), ("ja", "ja"), ("de, en", "de, en")] {
        for (shown, mode) in [(true, SubtitleMode::Always), (false, SubtitleMode::Off)] {
            let mut old = ProfileSettingsV12::default();

            old.appearance.style = "cinema".into();
            old.player.audio_language = stored.into();
            old.player.subtitle_language = stored.into();
            old.player.subtitles_enabled = shown;
            old.player.style = PlayerStyle::BigType;

            let payload = postcard::to_allocvec(&old).unwrap();
            let upgraded = ProfileSettings::upgrade(12, &payload).unwrap();
            let backup = akaru_export::export_profile_settings(&old).unwrap();

            assert_eq!(upgraded.player.audio_language, expected);
            assert_eq!(upgraded.player.subtitle_language, expected);
            assert_eq!(upgraded.player.subtitle_mode, mode);
            assert_eq!(upgraded.player.style, PlayerStyle::BigType);
            assert_eq!(upgraded.appearance, old.appearance);
            assert_eq!(ProfileSettings::import(&backup).unwrap(), upgraded);
        }
    }
}

#[test]
fn no_preferred_language_survives_storage_and_backup() {
    let mut settings = ProfileSettings::default();

    settings.player.audio_language.clear();
    settings.player.subtitle_mode = SubtitleMode::SignsOnly;

    let payload = postcard::to_allocvec(&settings).unwrap();
    let backup = settings.export().unwrap();

    assert_eq!(
        RecordError::decode::<ProfileSettings>(&payload).unwrap(),
        settings
    );
    assert_eq!(ProfileSettings::import(&backup).unwrap(), settings);
}

#[test]
fn the_player_look_survives_storage_and_backup() {
    for style in [
        PlayerStyle::Match,
        PlayerStyle::Islands,
        PlayerStyle::Floating,
        PlayerStyle::BigType,
    ] {
        let mut settings = ProfileSettings::default();

        settings.player.style = style;
        settings.player.pause_screen = false;

        let payload = postcard::to_allocvec(&settings).unwrap();
        let stored: ProfileSettings = postcard::from_bytes(&payload).unwrap();
        let imported = ProfileSettings::import(&settings.export().unwrap()).unwrap();

        assert_eq!(stored, settings);
        assert_eq!(imported, settings);
    }
}

#[test]
fn out_of_range_navigation_transparency_is_rejected() {
    let mut settings = ProfileSettings::default();

    settings.appearance.navigation_transparency = 101;

    assert_eq!(
        settings.validate(),
        Err(SettingsError::NavigationTransparency(101))
    );
}

#[test]
fn appearance_survives_export_and_import() {
    let mut settings = ProfileSettings::default();

    settings.appearance.navigation_position = NavigationPosition::Bottom;
    settings.appearance.accent = Some(Rgb(0x39, 0xa7, 0x74));
    settings.appearance.extension_theme = Some("community.nord".into());
    settings.appearance.continue_watching_card_size = CardSize::Compact;
    settings.appearance.media_card_size = CardSize::Large;
    settings.appearance.navigation_style = NavigationStyle::Floating;
    settings.appearance.navigation_transparency = 64;
    settings.appearance.style = "a-style-nobody-has".into();
    settings.interface.navigation.labels = NavigationLabels::Always;

    let document = settings.export().unwrap();
    let imported = ProfileSettings::import(&document).unwrap();

    assert_eq!(imported, settings);
}

#[test]
fn imports_reject_foreign_documents() {
    let foreign = br#"{"format":"something-else","formatVersion":1,"settings":{}}"#;
    let future = br#"{"format":"akaru-profile-settings","formatVersion":9,"settings":{}}"#;

    assert!(matches!(
        ProfileSettings::import(foreign),
        Err(SettingsTransferError::Format)
    ));
    assert!(matches!(
        ProfileSettings::import(future),
        Err(SettingsTransferError::Version(9))
    ));
    assert!(ProfileSettings::import(b"not json").is_err());
}

#[test]
fn out_of_range_player_values_are_rejected() {
    let mut settings = ProfileSettings::default();

    settings.player.volume = 150;

    assert_eq!(settings.validate(), Ok(()));

    settings.player.volume = 151;

    assert!(matches!(
        settings.validate(),
        Err(SettingsError::Volume(151))
    ));

    settings.player.volume = 80;
    settings.player.subtitle_language = "en; rm -rf".into();

    assert!(matches!(
        settings.validate(),
        Err(SettingsError::TrackLanguage(_))
    ));
}
