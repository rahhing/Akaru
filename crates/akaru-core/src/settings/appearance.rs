use akaru_types::stable_enum;
use serde::{Deserialize, Serialize};

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum NavigationPosition {
        Left = "left",
        Right = "right",
        #[default]
        Top = "top",
        Bottom = "bottom",
    }
}

pub const DEFAULT_NAVIGATION_TRANSPARENCY: u8 = 40;

pub(super) fn default_navigation_transparency() -> u8 {
    DEFAULT_NAVIGATION_TRANSPARENCY
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AppearanceSettings {
    pub navigation_position: NavigationPosition,
    pub accent: Option<Rgb>,
    pub extension_theme: Option<String>,
    #[serde(default)]
    pub continue_watching_card_size: CardSize,
    #[serde(default)]
    pub media_card_size: CardSize,
    #[serde(default)]
    pub navigation_style: NavigationStyle,
    #[serde(default = "default_navigation_transparency")]
    pub navigation_transparency: u8,
    #[serde(default)]
    pub home_style: HomeStyle,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            navigation_position: NavigationPosition::default(),
            accent: None,
            extension_theme: None,
            continue_watching_card_size: CardSize::default(),
            media_card_size: CardSize::default(),
            navigation_style: NavigationStyle::default(),
            navigation_transparency: DEFAULT_NAVIGATION_TRANSPARENCY,
            home_style: HomeStyle::default(),
        }
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum HomeStyle {
        #[default]
        Floating = "floating",
        Poster = "poster",
        Cinema = "cinema",
        BigType = "big-type",
        Mosaic = "mosaic",
        Stage = "stage",
        Magazine = "magazine",
        Compact = "compact",
        Today = "today",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavigationStyle {
    #[default]
    Classic,
    Floating,
}

impl Serialize for NavigationStyle {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::Classic => "classic",
            Self::Floating => "floating",
        })
    }
}

impl<'de> Deserialize<'de> for NavigationStyle {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tag = String::deserialize(deserializer)?;
        match tag.as_str() {
            "classic" | "glass" | "accent" | "grouped" => Ok(Self::Classic),
            "floating" => Ok(Self::Floating),
            _ => Err(serde::de::Error::unknown_variant(
                &tag,
                &["classic", "floating"],
            )),
        }
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum CardSize {
        Compact = "compact",
        #[default]
        Default = "default",
        Large = "large",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ThemeScheme {
        #[default]
        Dark = "dark",
        Light = "light",
        System = "system",
    }
}

stable_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ThemePreset {
        Default = "default",
        Midnight = "midnight",
        DeepPurple = "deep-purple",
        DesertFlower = "desert-flower",
        Pink = "pink",
        Sun = "sun",
        Jjk = "jjk",
        Rainforest = "rainforest",
        Mono = "mono",
        #[default]
        Oled = "oled",
        Ember = "ember",
        Glacier = "glacier",
        Forest = "forest",
        Plum = "plum",
        Paper = "paper",
        Custom = "custom",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Palette {
    pub background: Rgb,
    pub accent: Rgb,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ThemeSettings {
    pub scheme: ThemeScheme,
    pub preset: ThemePreset,
    pub palette: Palette,
    pub legacy_light_palette: Option<Palette>,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            scheme: ThemeScheme::default(),
            preset: ThemePreset::default(),
            palette: Palette {
                background: Rgb(0, 0, 0),
                accent: Rgb(237, 237, 237),
            },
            legacy_light_palette: None,
        }
    }
}
