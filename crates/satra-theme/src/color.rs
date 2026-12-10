use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct Rgba {
    pub rgb: Rgb,
    pub alpha: f32,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a #rrggbb colour")]
pub struct InvalidHexColor(pub String);

impl Rgb {
    pub const WHITE: Self = Self::new(255, 255, 255);
    pub const BLACK: Self = Self::new(0, 0, 0);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn grey(level: u8) -> Self {
        Self::new(level, level, level)
    }

    pub const fn hex(value: u32) -> Self {
        Self::new((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }

    pub fn parse_hex(input: &str) -> Result<Self, InvalidHexColor> {
        let digits = input.trim().trim_start_matches('#');
        let invalid = || InvalidHexColor(input.to_owned());

        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid());
        }

        u32::from_str_radix(digits, 16)
            .map(Self::hex)
            .map_err(|_| invalid())
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub const fn with_alpha(self, alpha: f32) -> Rgba {
        Rgba { rgb: self, alpha }
    }

    pub const fn opaque(self) -> Rgba {
        self.with_alpha(1.0)
    }

    pub fn mix(self, other: Self, ratio: f64) -> Self {
        let from = Lab::from_rgb(self);
        let to = Lab::from_rgb(other);

        Lab {
            l: (from.l * (1.0 - ratio) + to.l * ratio).clamp(0.0, 400.0),
            a: from.a * (1.0 - ratio) + to.a * ratio,
            b: from.b * (1.0 - ratio) + to.b * ratio,
        }
        .to_rgb()
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_hex())
    }
}

#[derive(Clone, Copy, Debug)]
struct Lab {
    l: f64,
    a: f64,
    b: f64,
}

#[derive(Clone, Copy, Debug)]
struct Xyz {
    x: f64,
    y: f64,
    z: f64,
}

const D50: Xyz = Xyz {
    x: 96.422,
    y: 100.0,
    z: 82.521,
};
const LAB_EPSILON: f64 = 216.0 / 24389.0;
const LAB_KAPPA: f64 = 24389.0 / 27.0;

impl Lab {
    fn from_rgb(color: Rgb) -> Self {
        let xyz = Xyz::from_rgb(color).adapt_d65_to_d50().clamp_to_d50();
        let fx = lab_forward(xyz.x / D50.x);
        let fy = lab_forward(xyz.y / D50.y);
        let fz = lab_forward(xyz.z / D50.z);

        Self {
            l: 116.0 * fy - 16.0,
            a: 500.0 * (fx - fy),
            b: 200.0 * (fy - fz),
        }
    }

    fn to_rgb(self) -> Rgb {
        let fy = (self.l + 16.0) / 116.0;
        let fx = self.a / 500.0 + fy;
        let fz = fy - self.b / 200.0;
        let y = if self.l > 8.0 {
            fy.powi(3)
        } else {
            self.l / LAB_KAPPA
        };

        Xyz {
            x: lab_inverse(fx) * D50.x,
            y: y * D50.y,
            z: lab_inverse(fz) * D50.z,
        }
        .adapt_d50_to_d65()
        .to_rgb()
    }
}

fn lab_forward(ratio: f64) -> f64 {
    if ratio > LAB_EPSILON {
        ratio.cbrt()
    } else {
        (LAB_KAPPA * ratio + 16.0) / 116.0
    }
}

fn lab_inverse(value: f64) -> f64 {
    let cubed = value.powi(3);

    if cubed > LAB_EPSILON {
        cubed
    } else {
        (116.0 * value - 16.0) / LAB_KAPPA
    }
}

impl Xyz {
    fn from_rgb(color: Rgb) -> Self {
        let r = srgb_to_linear(color.r);
        let g = srgb_to_linear(color.g);
        let b = srgb_to_linear(color.b);

        Self {
            x: 100.0 * (0.4124564 * r + 0.3575761 * g + 0.1804375 * b),
            y: 100.0 * (0.2126729 * r + 0.7151522 * g + 0.072175 * b),
            z: 100.0 * (0.0193339 * r + 0.119192 * g + 0.9503041 * b),
        }
    }

    fn adapt_d65_to_d50(self) -> Self {
        Self {
            x: 1.0478112 * self.x + 0.0228866 * self.y - 0.050127 * self.z,
            y: 0.0295424 * self.x + 0.9904844 * self.y - 0.0170491 * self.z,
            z: -0.0092345 * self.x + 0.0150436 * self.y + 0.7521316 * self.z,
        }
    }

    fn adapt_d50_to_d65(self) -> Self {
        Self {
            x: 0.9555766 * self.x - 0.0230393 * self.y + 0.0631636 * self.z,
            y: -0.0282895 * self.x + 1.0099416 * self.y + 0.0210077 * self.z,
            z: 0.0122982 * self.x - 0.020483 * self.y + 1.3299098 * self.z,
        }
    }

    fn clamp_to_d50(self) -> Self {
        Self {
            x: self.x.clamp(0.0, D50.x),
            y: self.y.clamp(0.0, D50.y),
            z: self.z.clamp(0.0, D50.z),
        }
    }

    fn to_rgb(self) -> Rgb {
        let r = 0.032404542 * self.x - 0.015371385 * self.y - 0.004985314 * self.z;
        let g = -0.00969266 * self.x + 0.018760108 * self.y + 0.00041556 * self.z;
        let b = 0.000556434 * self.x - 0.002040259 * self.y + 0.010572252 * self.z;

        Rgb::new(linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b))
    }
}

fn srgb_to_linear(channel: u8) -> f64 {
    let value = f64::from(channel) / 255.0;

    if value < 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(value: f64) -> u8 {
    let encoded = if value > 0.0031308 {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    } else {
        12.92 * value
    };

    (255.0 * encoded).clamp(0.0, 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_matches_colord() {
        let background = Rgb::hex(0x0a050d);
        let soft = Rgb::hex(0xf8fafc).mix(background, 0.7);
        let light = Rgb::hex(0xf8fafc).mix(background, 0.15);
        let accent = Rgb::hex(0x6152df);

        assert_eq!(background.mix(soft, 0.03), Rgb::hex(0x0d0810));
        assert_eq!(background.mix(soft, 0.02), Rgb::new(12, 7, 15));
        assert_eq!(background.mix(light, 0.64), Rgb::new(130, 129, 133));
        assert_eq!(accent.mix(Rgb::WHITE, 0.35), Rgb::hex(0xa08cec));
        assert_eq!(accent.mix(Rgb::BLACK, 0.15), Rgb::new(83, 70, 186));
    }

    #[test]
    fn hex_round_trips() {
        let parsed = Rgb::parse_hex("#6152DF");

        assert_eq!(parsed, Ok(Rgb::hex(0x6152df)));
        assert_eq!(Rgb::hex(0x6152df).to_hex(), "#6152df");
        assert!(Rgb::parse_hex("#61z2df").is_err());
        assert!(Rgb::parse_hex("#fff").is_err());
    }
}
