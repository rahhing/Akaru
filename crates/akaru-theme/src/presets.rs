use crate::{
    color::Rgb,
    theme::{Scale, Scheme, ThemeInput},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetOrigin {
    Akaru,
    Satra2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub origin: PresetOrigin,
    pub input: ThemeInput,
}

const fn dark(
    id: &'static str,
    name: &'static str,
    origin: PresetOrigin,
    background: u32,
    accent: u32,
) -> Preset {
    Preset {
        id,
        name,
        origin,
        input: ThemeInput {
            scheme: Scheme::Dark,
            background: Rgb::hex(background),
            accent: Rgb::hex(accent),
        },
    }
}

pub const PRESETS: [Preset; 15] = [
    dark(
        "default",
        "Default",
        PresetOrigin::Akaru,
        0x070707,
        0x6152df,
    ),
    dark(
        "midnight",
        "Midnight",
        PresetOrigin::Akaru,
        0x000000,
        0x5649bb,
    ),
    dark(
        "deep-purple",
        "Deep purple",
        PresetOrigin::Akaru,
        0x0a050d,
        0x8659c9,
    ),
    dark(
        "desert-flower",
        "Desert flower",
        PresetOrigin::Akaru,
        0x090e11,
        0xc08b57,
    ),
    dark("pink", "Pink", PresetOrigin::Akaru, 0x0f060c, 0xbb5889),
    dark("sun", "Sun", PresetOrigin::Akaru, 0x0b0803, 0xc17e21),
    dark("jjk", "JJK", PresetOrigin::Akaru, 0x0c0d10, 0x8c1d1d),
    dark(
        "rainforest",
        "Rainforest",
        PresetOrigin::Akaru,
        0x050d0c,
        0x1d975a,
    ),
    dark("mono", "Mono", PresetOrigin::Satra2, 0x000000, 0xf3f4f7),
    dark("oled", "OLED", PresetOrigin::Satra2, 0x000000, 0xededed),
    dark("ember", "Ember", PresetOrigin::Satra2, 0x14110f, 0xff7e57),
    dark(
        "glacier",
        "Glacier",
        PresetOrigin::Satra2,
        0x0e1319,
        0x7cc4ff,
    ),
    dark("forest", "Forest", PresetOrigin::Satra2, 0x0e1411, 0x6bd6a0),
    dark("plum", "Plum", PresetOrigin::Satra2, 0x151118, 0xe29bf0),
    Preset {
        id: "paper",
        name: "Paper",
        origin: PresetOrigin::Akaru,
        input: ThemeInput {
            scheme: Scheme::Light,
            background: Rgb::hex(0xf8f5ef),
            accent: Rgb::hex(0x5740b5),
        },
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hue {
    pub name: &'static str,
    pub scale: Scale,
}

const fn scale(values: [u32; 11]) -> Scale {
    let mut shades = [Rgb::BLACK; 11];
    let mut index = 0;

    while index < 11 {
        shades[index] = Rgb::hex(values[index]);
        index += 1;
    }

    Scale(shades)
}

pub struct OverlayColor {
    pub name: &'static str,
    pub color: Rgb,
}

pub const OVERLAY_COLORS: [OverlayColor; 6] = [
    OverlayColor {
        name: "light",
        color: Rgb::WHITE,
    },
    OverlayColor {
        name: "dark",
        color: Rgb::BLACK,
    },
    OverlayColor {
        name: "fade",
        color: Rgb::hex(0x0c0c0c),
    },
    OverlayColor {
        name: "loud",
        color: Rgb::hex(0xe0444a),
    },
    OverlayColor {
        name: "loudest",
        color: Rgb::hex(0xd5383e),
    },
    OverlayColor {
        name: "muted",
        color: Rgb::hex(0x96989e),
    },
];

pub const HUES: [Hue; 12] = [
    Hue {
        name: "red",
        scale: scale([
            0xfdf1f1, 0xfadbdb, 0xf1b1b1, 0xe48181, 0xd14747, 0x8a2e2e, 0x672222, 0x491818,
            0x2e0f0f, 0x1b0909, 0x0f0505,
        ]),
    },
    Hue {
        name: "orange",
        scale: scale([
            0xfdf7f1, 0xfae9db, 0xf1ceb1, 0xe4ad81, 0xd18547, 0x8a572e, 0x674122, 0x492e18,
            0x2e1d0f, 0x1b1109, 0x0f0a05,
        ]),
    },
    Hue {
        name: "yellow",
        scale: scale([
            0xfcfaf3, 0xf7f3de, 0xeae2b8, 0xdacd8a, 0xc6b253, 0x8a7a2e, 0x675c22, 0x494118,
            0x2e290f, 0x1b1809, 0x0f0e05,
        ]),
    },
    Hue {
        name: "lime",
        scale: scale([
            0xf8fcf3, 0xebf7de, 0xd3eab8, 0xb5da8a, 0x90c653, 0x5f8a2e, 0x476722, 0x324918,
            0x202e0f, 0x121b09, 0x0b0f05,
        ]),
    },
    Hue {
        name: "green",
        scale: scale([
            0xf3fcf7, 0xdef7ea, 0xb8eacf, 0x8adab0, 0x53c688, 0x2e8a59, 0x226743, 0x18492f,
            0x0f2e1e, 0x091b11, 0x050f0a,
        ]),
    },
    Hue {
        name: "emerald",
        scale: scale([
            0xf3fcfb, 0xdef7f3, 0xb8eae3, 0x8adace, 0x53c6b4, 0x2e8a7d, 0x22675e, 0x184942,
            0x0f2e2a, 0x091b18, 0x050f0e,
        ]),
    },
    Hue {
        name: "blue",
        scale: scale([
            0xf3f7fc, 0xdee9f7, 0xb8cdea, 0x8aacda, 0x5382c6, 0x2e548a, 0x223f67, 0x182c49,
            0x0f1c2e, 0x09101b, 0x05090f,
        ]),
    },
    Hue {
        name: "purple",
        scale: scale([
            0xf9f3fc, 0xefdef7, 0xd9b8ea, 0xc08ada, 0x9f53c6, 0x6b2e8a, 0x502267, 0x391849,
            0x240f2e, 0x15091b, 0x0c050f,
        ]),
    },
    Hue {
        name: "indigo",
        scale: scale([
            0xeef2ff, 0xe0e7ff, 0xc7d2fe, 0xa5b4fc, 0x818cf8, 0x6366f1, 0x4f46e5, 0x4338ca,
            0x3730a3, 0x312e81, 0x1e1b4b,
        ]),
    },
    Hue {
        name: "amber",
        scale: scale([
            0xfffbeb, 0xfef3c7, 0xfde68a, 0xfcd34d, 0xfbbf24, 0xf59e0b, 0xd97706, 0xb45309,
            0x92400e, 0x78350f, 0x451a03,
        ]),
    },
    Hue {
        name: "zinc",
        scale: scale([
            0xfafafa, 0xf4f4f5, 0xe4e4e7, 0xd4d4d8, 0xa1a1aa, 0x71717a, 0x52525b, 0x3f3f46,
            0x27272a, 0x18181b, 0x09090b,
        ]),
    },
    Hue {
        name: "pink",
        scale: scale([
            0xfdf2f8, 0xfce7f3, 0xfbcfe8, 0xf9a8d4, 0xf472b6, 0xec4899, 0xdb2777, 0xbe185d,
            0x9d174d, 0x831843, 0x500724,
        ]),
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_unique_ids_and_default_comes_first() {
        let mut ids: Vec<_> = PRESETS.iter().map(|preset| preset.id).collect();

        ids.sort_unstable();
        ids.dedup();

        assert_eq!(ids.len(), PRESETS.len());
        assert_eq!(PRESETS[0].input, ThemeInput::DEFAULT);
        assert_eq!(preset("ember").map(|found| found.name), Some("Ember"));
    }
}
