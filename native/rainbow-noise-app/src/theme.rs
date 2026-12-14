//! The bedside look: always dark, tinted by the strongest noise colour, with a
//! tonal pair of accents. Values come from the NOISE-13 design canvas.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, Window, rgb};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: u32,
    pub surface: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub ring_outer: u32,
    pub ring_inner: u32,
    /// The accent's darker tone.
    pub second: u32,
    pub on_second: u32,
}

/// In the order of `present::CHANNELS`.
pub const PALETTES: [Palette; 4] = [
    Palette {
        bg: 0x101113,
        surface: 0x1B1D20,
        line: 0x24272B,
        text: 0xF1F0EC,
        muted: 0xA4A6A8,
        accent: 0xE9E6DC,
        ring_outer: 0x17181B,
        ring_inner: 0x202226,
        second: 0x8E8A80,
        on_second: 0x101113,
    },
    Palette {
        bg: 0x171013,
        surface: 0x251A1F,
        line: 0x2F2127,
        text: 0xF8ECEF,
        muted: 0xBCA3AB,
        accent: 0xF2A7B8,
        ring_outer: 0x1F151A,
        ring_inner: 0x2C1C23,
        second: 0xB2445D,
        on_second: 0xFFFFFF,
    },
    Palette {
        bg: 0x14100C,
        surface: 0x221B15,
        line: 0x2D241C,
        text: 0xF4EBE1,
        muted: 0xB8A595,
        accent: 0xD9A679,
        ring_outer: 0x1C1611,
        ring_inner: 0x291F16,
        second: 0x75563A,
        on_second: 0xFFFFFF,
    },
    Palette {
        bg: 0x0E1411,
        surface: 0x18221D,
        line: 0x202D26,
        text: 0xE9F2EC,
        muted: 0x9DB3A6,
        accent: 0x9CCBA2,
        ring_outer: 0x141C18,
        ring_inner: 0x1B2821,
        second: 0x507454,
        on_second: 0xFFFFFF,
    },
];

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Gives the toolkit's own controls the palette's colours.
pub fn apply(palette: Palette, window: Option<&mut Window>, cx: &mut App) {
    Theme::change(ThemeMode::Dark, window, cx);
    let [bg, surface, line, text, muted, accent, raised] = [
        palette.bg,
        palette.surface,
        palette.line,
        palette.text,
        palette.muted,
        palette.accent,
        palette.ring_inner,
    ]
    .map(color);
    Theme::update(cx, |theme| {
        let c = &mut theme.colors;
        c.background = bg;
        c.foreground = text;
        c.muted_foreground = muted;
        c.border = line;
        c.input = line;
        c.popover = surface;
        c.popover_foreground = text;
        c.ring = accent;
        c.caret = accent;
        c.slider_bar = accent;
        c.slider_thumb = text;

        (c.primary, c.primary_hover, c.primary_active) = (accent, accent, accent);
        c.primary_foreground = bg;
        (c.button_primary, c.button_primary_hover) = (accent, accent);
        c.button_primary_active = accent;
        c.button_primary_foreground = bg;

        (c.secondary, c.secondary_hover, c.secondary_active) = (surface, raised, raised);
        c.secondary_foreground = text;
        (c.button, c.button_hover, c.button_active) = (surface, raised, raised);
        c.button_foreground = text;
        (c.accent, c.accent_foreground) = (raised, text);
    });
}
