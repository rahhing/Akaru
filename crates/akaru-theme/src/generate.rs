use std::fmt::Write;

use crate::{
    color::{Rgb, Rgba},
    presets::{HUES, OVERLAY_COLORS},
    theme::{Scale, Shade, Theme, ThemeInput},
    tokens::{CubicBezier, TOKENS, TokenValue},
};

pub fn slint_tokens() -> String {
    let mut out = String::new();

    writeln!(out, "export global Tokens {{").ok();

    for token in TOKENS {
        let (kind, value) = slint_token_value(token.value);

        writeln!(out, "    out property <{kind}> {}: {value};", token.name).ok();

        if let TokenValue::Spring(spring) = token.value {
            writeln!(
                out,
                "    out property <duration> {}-duration: {}ms;",
                token.name,
                spring.fit().duration_ms
            )
            .ok();
        }
    }

    writeln!(out, "}}").ok();
    writeln!(out).ok();
    writeln!(out, "export global Hues {{").ok();

    for hue in &HUES {
        for shade in Shade::ALL {
            writeln!(
                out,
                "    out property <color> {}-{}: {};",
                hue.name,
                shade.step(),
                hue.scale.get(shade)
            )
            .ok();
        }
    }

    writeln!(out, "}}").ok();
    writeln!(out).ok();
    writeln!(out, "export global Overlay {{").ok();

    for overlay in &OVERLAY_COLORS {
        writeln!(
            out,
            "    out property <color> {}: {};",
            overlay.name, overlay.color
        )
        .ok();
    }

    writeln!(out, "}}").ok();
    out
}

pub fn slint_theme() -> String {
    // The app starts in the OLED preset before a profile's own theme is applied.
    let theme = Theme::resolve(
        crate::presets::preset("oled").map_or(ThemeInput::DEFAULT, |oled| oled.input),
    );
    let mut out = String::new();

    writeln!(out, "import {{ Hues }} from \"tokens.slint\";").ok();
    writeln!(out).ok();
    writeln!(out, "export global Theme {{").ok();
    writeln!(
        out,
        "    out property <color> status-success: Hues.green-500;"
    )
    .ok();
    writeln!(out, "    out property <color> status-error: Hues.red-400;").ok();

    for (name, color) in theme_colors(&theme) {
        writeln!(
            out,
            "    in-out property <color> {name}: {};",
            slint_color(color)
        )
        .ok();
    }

    writeln!(out, "}}").ok();
    out
}

pub fn swift_tokens() -> String {
    let theme = Theme::resolve(ThemeInput::DEFAULT);
    let mut out = String::new();

    writeln!(out, "import CoreGraphics").ok();
    writeln!(out).ok();
    writeln!(out, "public enum AkaruTokens {{").ok();

    for token in TOKENS {
        let name = camel_case(token.name);

        match token.value {
            TokenValue::Length(value) | TokenValue::Number(value) => {
                writeln!(out, "    public static let {name}: CGFloat = {value}").ok();
            }
            TokenValue::Weight(value) => {
                writeln!(out, "    public static let {name}: Int = {value}").ok();
            }
            TokenValue::DurationMs(milliseconds) => {
                writeln!(
                    out,
                    "    public static let {name}: Double = {}",
                    f64::from(milliseconds) / 1000.0
                )
                .ok();
            }
            TokenValue::Easing(curve) => {
                writeln!(
                    out,
                    "    public static let {name}: (CGFloat, CGFloat, CGFloat, CGFloat) = ({}, {}, {}, {})",
                    curve.x1, curve.y1, curve.x2, curve.y2
                )
                .ok();
            }
            TokenValue::Spring(spring) => {
                writeln!(
                    out,
                    "    public static let {name}: (mass: Double, stiffness: Double, damping: Double) = ({}, {}, {})",
                    spring.mass, spring.stiffness, spring.damping
                )
                .ok();
            }
        }
    }

    writeln!(out, "}}").ok();
    writeln!(out).ok();
    writeln!(out, "public enum AkaruDefaultTheme {{").ok();

    for (name, color) in theme_colors(&theme) {
        writeln!(
            out,
            "    public static let {}: (red: UInt8, green: UInt8, blue: UInt8, alpha: Double) = ({}, {}, {}, {})",
            camel_case(&name),
            color.rgb.r,
            color.rgb.g,
            color.rgb.b,
            color.alpha
        )
        .ok();
    }

    writeln!(out, "}}").ok();
    out
}

pub fn theme_colors(theme: &Theme) -> Vec<(String, Rgba)> {
    let mut colors = vec![
        ("background".to_owned(), theme.background.opaque()),
        ("foreground".to_owned(), theme.foreground.opaque()),
        ("paper".to_owned(), theme.paper.opaque()),
        ("paper-lighter".to_owned(), theme.paper_lighter.opaque()),
        ("popup".to_owned(), theme.popup.opaque()),
        ("hover-from".to_owned(), theme.hover_from.opaque()),
        ("ink".to_owned(), theme.ink.opaque()),
        ("border".to_owned(), theme.border),
        ("muted".to_owned(), theme.muted),
        ("muted-highlight".to_owned(), theme.muted_highlight),
        ("subtle".to_owned(), theme.subtle),
        ("subtle-highlight".to_owned(), theme.subtle_highlight),
        ("brand-text".to_owned(), theme.brand_text.opaque()),
        ("ring".to_owned(), theme.ring.opaque()),
        ("media-accent".to_owned(), theme.media_accent.opaque()),
    ];

    colors.extend(scale_colors("gray", &theme.gray));
    colors.extend(scale_colors("brand", &theme.brand));
    colors
}

fn scale_colors(prefix: &str, scale: &Scale) -> Vec<(String, Rgba)> {
    Shade::ALL
        .iter()
        .map(|&shade| {
            (
                format!("{prefix}-{}", shade.step()),
                scale.get(shade).opaque(),
            )
        })
        .collect()
}

fn slint_color(color: Rgba) -> String {
    let Rgb { r, g, b } = color.rgb;

    if color.alpha >= 1.0 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        let alpha = (color.alpha * 255.0).round() as u8;

        format!("#{r:02x}{g:02x}{b:02x}{alpha:02x}")
    }
}

fn slint_token_value(value: TokenValue) -> (&'static str, String) {
    match value {
        TokenValue::Length(value) => ("length", format!("{value}px")),
        TokenValue::Number(value) => ("float", format!("{value}")),
        TokenValue::Weight(value) => ("int", format!("{value}")),
        TokenValue::DurationMs(milliseconds) => ("duration", format!("{milliseconds}ms")),
        TokenValue::Easing(curve) => ("easing", slint_curve(curve)),
        TokenValue::Spring(spring) => ("easing", slint_curve(spring.fit().curve)),
    }
}

fn slint_curve(curve: CubicBezier) -> String {
    format!(
        "cubic-bezier({}, {}, {}, {})",
        curve.x1, curve.y1, curve.x2, curve.y2
    )
}

pub fn spring_durations() -> Vec<(&'static str, u32)> {
    TOKENS
        .iter()
        .filter_map(|token| match token.value {
            TokenValue::Spring(spring) => Some((token.name, spring.fit().duration_ms)),
            _ => None,
        })
        .collect()
}

fn camel_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut upper_next = false;

    for character in name.chars() {
        if character == '-' {
            upper_next = true;
        } else if upper_next {
            out.extend(character.to_uppercase());
            upper_next = false;
        } else {
            out.push(character);
        }
    }

    if out.starts_with(|character: char| character.is_ascii_digit()) {
        out.insert(0, '_');
    }

    out
}
