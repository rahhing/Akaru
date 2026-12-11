use serde::{Deserialize, Serialize};

use crate::color::{Rgb, Rgba};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Scheme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct ThemeInput {
    pub scheme: Scheme,
    pub background: Rgb,
    pub accent: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    S50,
    S100,
    S200,
    S300,
    S400,
    S500,
    S600,
    S700,
    S800,
    S900,
    S950,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Scale(pub [Rgb; 11]);

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Theme {
    pub input: ThemeInput,
    pub background: Rgb,
    pub foreground: Rgb,
    pub paper: Rgb,
    pub paper_lighter: Rgb,
    pub popup: Rgb,
    pub hover_from: Rgb,
    pub ink: Rgb,
    pub border: Rgba,
    pub muted: Rgba,
    pub muted_highlight: Rgba,
    pub subtle: Rgba,
    pub subtle_highlight: Rgba,
    pub brand_text: Rgb,
    pub ring: Rgb,
    pub media_accent: Rgb,
    pub gray: Scale,
    pub brand: Scale,
}

struct SchemeConstants {
    ink: Rgb,
    tint_target: Rgb,
    light_tint: f64,
    soft_tint: f64,
    border_alpha: f32,
    muted_alpha: f32,
    muted_highlight_alpha: f32,
    subtle_alpha: f32,
    subtle_highlight_alpha: f32,
    paper_mix: f64,
    paper_lighter_mix: f64,
    popup_mix: f64,
    hover_mix: f64,
    soft_gray_mixes: [f64; 3],
    gray_mixes: [f64; 8],
    brand_light_mixes: [f64; 5],
    brand_dark_mixes: [f64; 5],
    brand_text_mix: f64,
}

const DARK: SchemeConstants = SchemeConstants {
    ink: Rgb::WHITE,
    tint_target: Rgb::hex(0xf8fafc),
    light_tint: 0.15,
    soft_tint: 0.7,
    border_alpha: 0.08,
    muted_alpha: 0.4,
    muted_highlight_alpha: 0.6,
    subtle_alpha: 0.06,
    subtle_highlight_alpha: 0.08,
    paper_mix: 0.03,
    paper_lighter_mix: 0.05,
    popup_mix: 0.04,
    hover_mix: 0.06,
    soft_gray_mixes: [0.10, 0.05, 0.02],
    gray_mixes: [0.98, 0.94, 0.88, 0.78, 0.64, 0.48, 0.32, 0.18],
    brand_light_mixes: [0.90, 0.75, 0.55, 0.35, 0.15],
    brand_dark_mixes: [0.15, 0.30, 0.45, 0.60, 0.75],
    brand_text_mix: 0.35,
};

const LIGHT: SchemeConstants = SchemeConstants {
    ink: Rgb::hex(0x171421),
    tint_target: Rgb::hex(0x171421),
    light_tint: 0.06,
    soft_tint: 0.40,
    border_alpha: 0.16,
    muted_alpha: 0.70,
    muted_highlight_alpha: 0.82,
    subtle_alpha: 0.08,
    subtle_highlight_alpha: 0.12,
    paper_mix: 0.04,
    paper_lighter_mix: 0.08,
    popup_mix: 0.06,
    hover_mix: 0.10,
    soft_gray_mixes: [0.18, 0.11, 0.06],
    gray_mixes: [0.98, 0.94, 0.88, 0.78, 0.64, 0.48, 0.32, 0.20],
    brand_light_mixes: [0.65, 0.48, 0.32, 0.24, 0.12],
    brand_dark_mixes: [0.12, 0.24, 0.42, 0.64, 0.76],
    brand_text_mix: 0.35,
};

const DEFAULT_GRAY: Scale = Scale([
    Rgb::grey(230),
    Rgb::grey(225),
    Rgb::grey(209),
    Rgb::grey(202),
    Rgb::grey(143),
    Rgb::grey(90),
    Rgb::grey(72),
    Rgb::grey(40),
    Rgb::grey(20),
    Rgb::grey(16),
    Rgb::grey(11),
]);

const DEFAULT_BRAND: Scale = Scale([
    Rgb::new(242, 240, 255),
    Rgb::new(238, 235, 255),
    Rgb::new(212, 208, 255),
    Rgb::new(199, 194, 255),
    Rgb::new(159, 146, 255),
    Rgb::new(97, 82, 223),
    Rgb::new(82, 67, 203),
    Rgb::new(63, 46, 178),
    Rgb::new(49, 40, 135),
    Rgb::new(35, 28, 107),
    Rgb::new(26, 20, 79),
]);

impl Scheme {
    const fn constants(self) -> &'static SchemeConstants {
        match self {
            Self::Dark => &DARK,
            Self::Light => &LIGHT,
        }
    }
}

impl ThemeInput {
    pub const DEFAULT: Self = Self {
        scheme: Scheme::Dark,
        background: Rgb::hex(0x070707),
        accent: Rgb::hex(0x6152df),
    };
}

impl Default for ThemeInput {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Shade {
    pub const ALL: [Self; 11] = [
        Self::S50,
        Self::S100,
        Self::S200,
        Self::S300,
        Self::S400,
        Self::S500,
        Self::S600,
        Self::S700,
        Self::S800,
        Self::S900,
        Self::S950,
    ];

    pub const fn step(self) -> u16 {
        match self {
            Self::S50 => 50,
            Self::S100 => 100,
            Self::S200 => 200,
            Self::S300 => 300,
            Self::S400 => 400,
            Self::S500 => 500,
            Self::S600 => 600,
            Self::S700 => 700,
            Self::S800 => 800,
            Self::S900 => 900,
            Self::S950 => 950,
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

impl Scale {
    pub const fn get(&self, shade: Shade) -> Rgb {
        self.0[shade.index()]
    }
}

impl Theme {
    pub fn resolve(input: ThemeInput) -> Self {
        if input == ThemeInput::DEFAULT {
            Self::default_dark()
        } else {
            Self::derive(input)
        }
    }

    fn default_dark() -> Self {
        let constants = Scheme::Dark.constants();

        Self {
            input: ThemeInput::DEFAULT,
            background: ThemeInput::DEFAULT.background,
            foreground: DEFAULT_GRAY.get(Shade::S200),
            paper: Rgb::grey(11),
            paper_lighter: Rgb::grey(13),
            popup: DEFAULT_GRAY.get(Shade::S950),
            hover_from: DEFAULT_GRAY.get(Shade::S900),
            ink: constants.ink,
            border: constants.ink.with_alpha(0.10),
            muted: constants.ink.with_alpha(constants.muted_alpha),
            muted_highlight: constants.ink.with_alpha(constants.muted_highlight_alpha),
            subtle: constants.ink.with_alpha(constants.subtle_alpha),
            subtle_highlight: constants.ink.with_alpha(constants.subtle_highlight_alpha),
            brand_text: DEFAULT_BRAND.get(Shade::S300),
            ring: DEFAULT_BRAND.get(Shade::S200),
            media_accent: Rgb::WHITE,
            gray: DEFAULT_GRAY,
            brand: DEFAULT_BRAND,
        }
    }

    fn derive(input: ThemeInput) -> Self {
        let constants = input.scheme.constants();
        let background = input.background;

        let light = constants.tint_target.mix(background, constants.light_tint);
        let soft = constants.tint_target.mix(background, constants.soft_tint);

        let gray = derive_gray(background, light, soft, constants);
        let brand = derive_brand(input.accent, constants);

        Self {
            input,
            background,
            foreground: gray.get(Shade::S200),
            paper: background.mix(soft, constants.paper_mix),
            paper_lighter: background.mix(soft, constants.paper_lighter_mix),
            popup: background.mix(soft, constants.popup_mix),
            hover_from: background.mix(soft, constants.hover_mix),
            ink: constants.ink,
            border: constants.ink.with_alpha(constants.border_alpha),
            muted: constants.ink.with_alpha(constants.muted_alpha),
            muted_highlight: constants.ink.with_alpha(constants.muted_highlight_alpha),
            subtle: constants.ink.with_alpha(constants.subtle_alpha),
            subtle_highlight: constants.ink.with_alpha(constants.subtle_highlight_alpha),
            brand_text: input.accent.mix(constants.ink, constants.brand_text_mix),
            ring: brand.get(Shade::S200),
            media_accent: input.accent,
            gray,
            brand,
        }
    }
}

fn derive_gray(background: Rgb, light: Rgb, soft: Rgb, constants: &SchemeConstants) -> Scale {
    let [s50, s100, s200, s300, s400, s500, s600, s700] = constants
        .gray_mixes
        .map(|ratio| background.mix(light, ratio));
    let [s800, s900, s950] = constants
        .soft_gray_mixes
        .map(|ratio| background.mix(soft, ratio));

    Scale([
        s50, s100, s200, s300, s400, s500, s600, s700, s800, s900, s950,
    ])
}

fn derive_brand(accent: Rgb, constants: &SchemeConstants) -> Scale {
    let [s50, s100, s200, s300, s400] = constants
        .brand_light_mixes
        .map(|ratio| accent.mix(constants.ink, ratio));
    let opposite = if constants.ink == Rgb::WHITE {
        Rgb::BLACK
    } else {
        Rgb::WHITE
    };
    let [s600, s700, s800, s900, s950] = constants
        .brand_dark_mixes
        .map(|ratio| accent.mix(opposite, ratio));

    Scale([
        s50, s100, s200, s300, s400, accent, s600, s700, s800, s900, s950,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_input_uses_the_static_dark_theme() {
        let theme = Theme::resolve(ThemeInput::DEFAULT);

        assert_eq!(theme.paper, Rgb::grey(11));
        assert_eq!(theme.brand_text, Rgb::hex(0xc7c2ff));
        assert_eq!(theme.border, Rgb::WHITE.with_alpha(0.10));
        assert_eq!(theme.media_accent, Rgb::WHITE);
    }

    #[test]
    fn custom_input_is_derived_like_seanime() {
        let input = ThemeInput {
            scheme: Scheme::Dark,
            background: Rgb::hex(0x0a050d),
            accent: Rgb::hex(0x8659c9),
        };

        let theme = Theme::resolve(input);

        assert_eq!(theme.paper, Rgb::hex(0x0d0810));
        assert_eq!(theme.gray.get(Shade::S950), Rgb::new(12, 7, 15));
        assert_eq!(theme.gray.get(Shade::S400), Rgb::new(130, 129, 133));
        assert_eq!(theme.brand.get(Shade::S500), Rgb::hex(0x8659c9));
        assert_eq!(theme.border, Rgb::WHITE.with_alpha(0.08));
        assert_eq!(theme.media_accent, Rgb::hex(0x8659c9));
    }
}
