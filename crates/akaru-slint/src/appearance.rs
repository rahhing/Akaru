use std::path::Path;

use akaru_app::{
    App, ProfileSettings,
    extensions::InstalledPalette,
    settings::{
        CardSize, MotionPreference, NavigationLabels, NavigationPosition, NavigationStyle, Rgb,
        ThemePreset, ThemeScheme,
    },
};
use akaru_theme::{
    PRESETS, Rgb as ColorValue, Rgba, Scheme, Shade, Theme as Palette, ThemeInput, preset,
};
use i_slint_core::{MotionPreference as SlintMotion, window::WindowInner};
use slint::{Color, ComponentHandle, Image, ModelRc, VecModel};

use crate::{
    AccentOption, AppWindow, AppearancePreview, Form, NavigationEdge, NavigationLook,
    NavigationStyleOption, SettingsData, ShellLayout, Theme, ThemeGroup, ThemeOption,
    navigation_look, styles,
};

pub const NAVIGATION_STYLES: [(NavigationStyle, &str, &str); 2] = [
    (
        NavigationStyle::Classic,
        "Classic",
        "The original Akaru navigation.",
    ),
    (
        NavigationStyle::Floating,
        "Floating",
        "A borderless sidebar, or a slim dock along the top or bottom.",
    ),
];

pub fn navigation_look(style: NavigationStyle) -> NavigationLook {
    match style {
        NavigationStyle::Classic => NavigationLook::Classic,
        NavigationStyle::Floating => NavigationLook::Floating,
    }
}

const ACCENTS: [(&str, u32); 7] = [
    ("Iris", 0x6152df),
    ("Glacier", 0x4e8fe0),
    ("Seaglass", 0x2ba6a2),
    ("Fern", 0x39a774),
    ("Honey", 0xd89531),
    ("Coral", 0xe16e56),
    ("Orchid", 0xb269be),
];

const FEATURED: [&str; 5] = ["oled", "default", "glacier", "ember", "paper"];

pub fn extensions(app: &App) -> Vec<InstalledPalette> {
    app.extensions()
        .and_then(|extensions| extensions.palettes())
        .unwrap_or_default()
}

pub fn rgb(value: Rgb) -> ColorValue {
    ColorValue::new(value.0, value.1, value.2)
}

fn stored(value: ColorValue) -> Rgb {
    Rgb(value.r, value.g, value.b)
}

pub fn parse_color(value: &str) -> Option<Rgb> {
    let value = value.trim();

    if value.trim_start_matches('#').len() != 6 {
        return None;
    }

    ColorValue::parse_hex(value).ok().map(stored)
}

pub fn position(edge: NavigationEdge) -> NavigationPosition {
    match edge {
        NavigationEdge::Left => NavigationPosition::Left,
        NavigationEdge::Right => NavigationPosition::Right,
        NavigationEdge::Top => NavigationPosition::Top,
        NavigationEdge::Bottom => NavigationPosition::Bottom,
    }
}

fn edge(position: NavigationPosition) -> Option<NavigationEdge> {
    match position {
        NavigationPosition::Style => None,
        NavigationPosition::Left => Some(NavigationEdge::Left),
        NavigationPosition::Right => Some(NavigationEdge::Right),
        NavigationPosition::Top => Some(NavigationEdge::Top),
        NavigationPosition::Bottom => Some(NavigationEdge::Bottom),
    }
}

pub fn input(settings: &ProfileSettings, extensions: &[InstalledPalette]) -> ThemeInput {
    let theme = &settings.interface.theme;
    let appearance = &settings.appearance;
    let installed = extensions
        .iter()
        .find(|theme| Some(&theme.id) == appearance.extension_theme.as_ref());
    let mut input = if let Some(installed) = installed {
        extension_input(installed)
    } else if theme.preset == ThemePreset::Custom {
        let custom = theme.legacy_light_palette.unwrap_or(theme.palette);

        ThemeInput {
            scheme: scheme(theme.scheme),
            background: rgb(custom.background),
            accent: rgb(custom.accent),
        }
    } else if theme.scheme == ThemeScheme::Light && theme.preset == ThemePreset::Default {
        preset("paper").map_or(ThemeInput::DEFAULT, |paper| paper.input)
    } else {
        preset(preset_id(theme.preset)).map_or(ThemeInput::DEFAULT, |preset| preset.input)
    };

    if let Some(accent) = appearance.accent {
        input.accent = rgb(accent);
    }

    input
}

fn preset_id(preset: ThemePreset) -> &'static str {
    match preset {
        ThemePreset::Default => "default",
        ThemePreset::Midnight => "midnight",
        ThemePreset::DeepPurple => "deep-purple",
        ThemePreset::DesertFlower => "desert-flower",
        ThemePreset::Pink => "pink",
        ThemePreset::Sun => "sun",
        ThemePreset::Jjk => "jjk",
        ThemePreset::Rainforest => "rainforest",
        ThemePreset::Mono => "mono",
        ThemePreset::Oled => "oled",
        ThemePreset::Ember => "ember",
        ThemePreset::Glacier => "glacier",
        ThemePreset::Forest => "forest",
        ThemePreset::Plum => "plum",
        ThemePreset::Paper => "paper",
        ThemePreset::Custom => "custom",
    }
}

fn scheme(scheme: ThemeScheme) -> Scheme {
    match scheme {
        ThemeScheme::Light => Scheme::Light,
        ThemeScheme::Dark | ThemeScheme::System => Scheme::Dark,
    }
}

fn extension_input(extension: &InstalledPalette) -> ThemeInput {
    ThemeInput {
        scheme: scheme(extension.scheme),
        background: rgb(extension.background),
        accent: rgb(extension.accent),
    }
}

pub fn choose_theme(
    settings: &mut ProfileSettings,
    id: &str,
    extensions: &[InstalledPalette],
) -> bool {
    if let Some(preset) = preset(id) {
        set_input(
            settings,
            preset.input,
            serde_json::from_value(serde_json::Value::String(preset.id.into())).unwrap_or_default(),
        );
        settings.appearance.extension_theme = None;
    } else if let Some(extension) = extensions.iter().find(|extension| extension.id == id) {
        set_input(settings, extension_input(extension), ThemePreset::Custom);
        settings.appearance.extension_theme = Some(extension.id.clone());
    } else {
        return false;
    }

    true
}

pub fn choose_background(
    settings: &mut ProfileSettings,
    background: Rgb,
    extensions: &[InstalledPalette],
) {
    let mut current = input(settings, extensions);
    let Rgb(red, green, blue) = background;

    let brightness = u32::from(red) * 2126 + u32::from(green) * 7152 + u32::from(blue) * 722;

    current.background = rgb(background);
    current.scheme = if brightness > 1_500_000 {
        Scheme::Light
    } else {
        Scheme::Dark
    };
    set_input(settings, current, ThemePreset::Custom);
    settings.appearance.extension_theme = None;
}

fn set_input(settings: &mut ProfileSettings, input: ThemeInput, preset: ThemePreset) {
    let theme = &mut settings.interface.theme;

    theme.preset = preset;
    theme.scheme = match input.scheme {
        Scheme::Dark => ThemeScheme::Dark,
        Scheme::Light => ThemeScheme::Light,
    };
    theme.palette.background = stored(input.background);
    theme.palette.accent = stored(input.accent);
    theme.legacy_light_palette = None;
}

fn color(rgb: ColorValue) -> Color {
    Color::from_rgb_u8(rgb.r, rgb.g, rgb.b)
}

fn rgba(value: Rgba) -> Color {
    Color::from_argb_u8(
        (value.alpha * 255.0).round() as u8,
        value.rgb.r,
        value.rgb.g,
        value.rgb.b,
    )
}

pub fn apply_palette(ui: &AppWindow, palette: &Palette) {
    let theme = ui.global::<Theme>();

    theme.set_background(color(palette.background));
    theme.set_foreground(color(palette.foreground));
    theme.set_paper(color(palette.paper));
    theme.set_paper_lighter(color(palette.paper_lighter));
    theme.set_popup(color(palette.popup));
    theme.set_hover_from(color(palette.hover_from));
    theme.set_ink(color(palette.ink));
    theme.set_brand_text(color(palette.brand_text));
    theme.set_ring(color(palette.ring));
    theme.set_media_accent(color(palette.media_accent));
    theme.set_border(rgba(palette.border));
    theme.set_muted(rgba(palette.muted));
    theme.set_muted_highlight(rgba(palette.muted_highlight));
    theme.set_subtle(rgba(palette.subtle));
    theme.set_subtle_highlight(rgba(palette.subtle_highlight));

    let shades = Shade::ALL
        .into_iter()
        .zip([
            Theme::set_gray_50,
            Theme::set_gray_100,
            Theme::set_gray_200,
            Theme::set_gray_300,
            Theme::set_gray_400,
            Theme::set_gray_500,
            Theme::set_gray_600,
            Theme::set_gray_700,
            Theme::set_gray_800,
            Theme::set_gray_900,
            Theme::set_gray_950,
        ])
        .zip([
            Theme::set_brand_50,
            Theme::set_brand_100,
            Theme::set_brand_200,
            Theme::set_brand_300,
            Theme::set_brand_400,
            Theme::set_brand_500,
            Theme::set_brand_600,
            Theme::set_brand_700,
            Theme::set_brand_800,
            Theme::set_brand_900,
            Theme::set_brand_950,
        ]);

    for ((shade, gray), brand) in shades {
        gray(&theme, color(palette.gray.get(shade)));
        brand(&theme, color(palette.brand.get(shade)));
    }

    #[cfg(target_os = "ios")]
    crate::mobile::dress(ui);
}

fn card_scale(size: CardSize) -> f32 {
    match size {
        CardSize::Compact => 0.8,
        CardSize::Default => 1.0,
        CardSize::Large => 1.25,
    }
}

pub fn reduces_motion(chosen: MotionPreference) -> bool {
    match chosen {
        MotionPreference::Reduce => true,
        MotionPreference::Full => false,
        #[cfg(target_os = "ios")]
        MotionPreference::System => crate::mobile::reduces_motion(),
        #[cfg(not(target_os = "ios"))]
        MotionPreference::System => false,
    }
}

pub fn apply(ui: &AppWindow, settings: &ProfileSettings, extensions: &[InstalledPalette]) {
    let layout = ui.global::<ShellLayout>();
    let interface = &settings.interface;
    let data = ui.global::<SettingsData>();
    let palette = Palette::resolve(input(settings, extensions));

    apply_palette(ui, &palette);
    ui.global::<crate::ArtworkAccent>()
        .set_fixed(settings.appearance.accent.is_some());

    let phone = ui.global::<Form>().get_phone();
    let style = styles::fitting(ui, &settings.appearance.style);
    let position = if phone {
        NavigationPosition::Style
    } else {
        settings.appearance.navigation_position
    };

    let navigation = style
        .navigation
        .as_ref()
        .filter(|_| position == NavigationPosition::Style);

    layout.set_match_style(position == NavigationPosition::Style);
    layout.set_look(navigation.map_or("", |_| style.key).into());
    layout.set_edge(edge(position).unwrap_or(navigation.unwrap_or(&navigation_look::BAR).edge));
    layout.set_navigation_look(navigation_look(settings.appearance.navigation_style));
    layout.set_navigation_transparency(f32::from(settings.appearance.navigation_transparency));
    layout.set_navigation_labels(match interface.navigation.labels {
        NavigationLabels::IconsOnly => crate::NavigationLabels::IconsOnly,
        NavigationLabels::OnHover => crate::NavigationLabels::OnHover,
        NavigationLabels::Always => crate::NavigationLabels::Always,
    });
    data.set_navigation_styles(ModelRc::new(VecModel::from(
        NAVIGATION_STYLES
            .into_iter()
            .map(|(style, label, detail)| NavigationStyleOption {
                look: navigation_look(style),
                label: label.into(),
                detail: detail.into(),
            })
            .collect::<Vec<_>>(),
    )));

    layout.set_continue_card_scale(card_scale(settings.appearance.continue_watching_card_size));
    layout.set_media_card_scale(card_scale(settings.appearance.media_card_size));
    styles::apply(ui, style);

    let reduced = reduces_motion(interface.accessibility.motion);

    layout.set_reduced_motion(reduced);
    WindowInner::from_pub(ui.window())
        .context()
        .set_motion_preference(if reduced {
            SlintMotion::Reduced
        } else {
            SlintMotion::NoPreference
        });
    data.set_preview(preview(&palette));
    data.set_hide_genre(interface.tweaks.remove_genre_selector);
    data.set_hero_rotation(
        interface.accessibility.hero_rotation && !interface.tweaks.disable_carousel_auto_scroll,
    );
    data.set_hide_score(interface.content.hide_audience_score);
    data.set_disable_card_trailers(interface.content.disable_card_trailers);
    data.set_hide_episode_summary(interface.tweaks.hide_episode_summary);
    data.set_hide_episode_file(interface.tweaks.hide_episode_file_name);
    data.set_hide_spoiler_titles(
        interface.content.hide_spoilers && interface.content.hide_spoiler_titles,
    );
    data.set_hide_spoiler_thumbnails(
        interface.content.hide_spoilers && interface.content.hide_spoiler_thumbnails,
    );
    data.set_hide_spoiler_descriptions(
        interface.content.hide_spoilers && interface.content.hide_spoiler_descriptions,
    );
    data.set_glassy_cards(interface.tweaks.glassy_cards);

    let banners = &interface.banners;
    let image = |path: Option<&Path>| {
        path.and_then(|path| Image::load_from_path(path).ok())
            .unwrap_or_default()
    };

    let background = image(banners.background_image.as_deref());
    let banner = image(banners.banner_image.as_deref());

    data.set_background_image(background);
    data.set_custom_banner(banner);
    data.set_background_opacity(f32::from(banners.background_opacity) / 100.0);
    data.set_banner_opacity(f32::from(banners.banner_opacity) / 100.0);
    data.set_banner_visible(banners.home != akaru_app::settings::HomeBanner::None);
    data.set_custom_banner_active(banners.home == akaru_app::settings::HomeBanner::Custom);
    data.set_banner_alignment(match banners.banner_position {
        akaru_app::settings::BannerPosition::Top => -1,
        akaru_app::settings::BannerPosition::Center => 0,
        akaru_app::settings::BannerPosition::Bottom => 1,
    });
    data.set_title_banner(match banners.title {
        akaru_app::settings::TitleBanner::Default => 0,
        akaru_app::settings::TitleBanner::BlurWhenUnavailable => 1,
        akaru_app::settings::TitleBanner::DimWhenUnavailable => 2,
        akaru_app::settings::TitleBanner::HideWhenUnavailable => 3,
        akaru_app::settings::TitleBanner::Dim => 4,
        akaru_app::settings::TitleBanner::Blur => 5,
        akaru_app::settings::TitleBanner::Hide => 6,
    });
    data.set_smaller_title_banner(
        banners.title_size == akaru_app::settings::TitleBannerSize::Smaller,
    );
}

fn preview(palette: &Palette) -> AppearancePreview {
    AppearancePreview {
        background: color(palette.background),
        surface: color(palette.gray.get(Shade::S800)),
        elevated: color(palette.gray.get(Shade::S700)),
        accent: color(palette.input.accent),
        ink: color(palette.foreground),
    }
}

pub fn choices(ui: &AppWindow, settings: &ProfileSettings, extensions: &[InstalledPalette]) {
    let current = input(settings, extensions);
    let appearance = &settings.appearance;
    let theme = &settings.interface.theme;

    let selected = appearance.extension_theme.as_deref().unwrap_or_else(|| {
        if theme.scheme == ThemeScheme::Light && theme.preset == ThemePreset::Default {
            "paper"
        } else {
            preset_id(theme.preset)
        }
    });
    let display = |id: &str, name: &str, mut input: ThemeInput| {
        if let Some(accent) = appearance.accent {
            input.accent = rgb(accent);
        }

        ThemeOption {
            id: id.into(),
            name: name.into(),
            preview: preview(&Palette::resolve(input)),
            selected: selected == id,
        }
    };

    let themes: Vec<_> = FEATURED
        .into_iter()
        .filter_map(preset)
        .chain(
            PRESETS
                .iter()
                .filter(|preset| !FEATURED.contains(&preset.id)),
        )
        .map(|preset| {
            display(
                preset.id,
                if preset.id == "default" {
                    "Akaru Dark"
                } else {
                    preset.name
                },
                preset.input,
            )
        })
        .chain(
            extensions
                .iter()
                .map(|palette| display(&palette.id, &palette.name, extension_input(palette))),
        )
        .chain(
            (theme.preset == ThemePreset::Custom
                && !extensions.iter().any(|extension| extension.id == selected))
            .then(|| display(selected, "Custom", current)),
        )
        .collect();
    let groups: Vec<_> = themes
        .chunks(5)
        .map(|options| ThemeGroup {
            options: ModelRc::new(VecModel::from(options.to_vec())),
        })
        .collect();
    let accents: Vec<_> = ACCENTS
        .into_iter()
        .map(|(name, hex)| {
            let value = ColorValue::hex(hex);

            AccentOption {
                name: name.into(),
                hex: value.to_string().into(),
                color: color(value),
                selected: value == current.accent,
            }
        })
        .collect();
    let data = ui.global::<SettingsData>();

    data.set_themes(ModelRc::new(VecModel::from(groups)));
    data.set_accents(ModelRc::new(VecModel::from(accents)));
    data.set_accent_input(current.accent.to_string().into());
    data.set_background_input(current.background.to_string().into());
}
