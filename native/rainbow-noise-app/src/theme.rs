//! The bedside look: always dark, tinted by the strongest noise colour, with a
//! tonal pair of accents. Values come from the NOISE-13 design canvas.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, SharedString, Window, px, rgb};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: u32,
    pub surface: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    /// Text on the accent.
    pub on_accent: u32,
    pub ring_outer: u32,
    pub ring_inner: u32,
    /// The accent's darker tone.
    pub second: u32,
    pub on_second: u32,
    /// The fill of a resting control.
    pub raised: u32,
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
        on_accent: 0x101113,
        ring_outer: 0x17181B,
        ring_inner: 0x202226,
        second: 0x8E8A80,
        on_second: 0x101113,
        raised: 0x31343A,
    },
    Palette {
        bg: 0x171013,
        surface: 0x251A1F,
        line: 0x2F2127,
        text: 0xF8ECEF,
        muted: 0xBCA3AB,
        accent: 0xF2A7B8,
        on_accent: 0x171013,
        ring_outer: 0x1F151A,
        ring_inner: 0x2C1C23,
        second: 0xB2445D,
        on_second: 0xFFFFFF,
        raised: 0x402C34,
    },
    Palette {
        bg: 0x14100C,
        surface: 0x221B15,
        line: 0x2D241C,
        text: 0xF4EBE1,
        muted: 0xB8A595,
        accent: 0xD9A679,
        on_accent: 0x14100C,
        ring_outer: 0x1C1611,
        ring_inner: 0x291F16,
        second: 0x75563A,
        on_second: 0xFFFFFF,
        raised: 0x3C3026,
    },
    Palette {
        bg: 0x0E1411,
        surface: 0x18221D,
        line: 0x202D26,
        text: 0xE9F2EC,
        muted: 0x9DB3A6,
        accent: 0x9CCBA2,
        on_accent: 0x0E1411,
        ring_outer: 0x141C18,
        ring_inner: 0x1B2821,
        second: 0x507454,
        on_second: 0xFFFFFF,
        raised: 0x2B3D33,
    },
];

impl Palette {
    /// The palette `t` of the way from this one to `to`, with `t` from 0 to 1.
    pub fn mix(self, to: Palette, t: f32) -> Palette {
        let mix = |from: u32, to: u32| {
            [16, 8, 0].into_iter().fold(0, |out, shift| {
                let from = ((from >> shift) & 0xff) as f32;
                let to = ((to >> shift) & 0xff) as f32;
                out | ((from + (to - from) * t).round() as u32) << shift
            })
        };
        Palette {
            bg: mix(self.bg, to.bg),
            surface: mix(self.surface, to.surface),
            line: mix(self.line, to.line),
            text: mix(self.text, to.text),
            muted: mix(self.muted, to.muted),
            accent: mix(self.accent, to.accent),
            on_accent: mix(self.on_accent, to.on_accent),
            ring_outer: mix(self.ring_outer, to.ring_outer),
            ring_inner: mix(self.ring_inner, to.ring_inner),
            second: mix(self.second, to.second),
            on_second: mix(self.on_second, to.on_second),
            raised: mix(self.raised, to.raised),
        }
    }
}

/// The system's own colours, while Windows high contrast is on.
pub fn high_contrast() -> Option<Palette> {
    let mut state = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    // SAFETY: the call fills `state`, whose size it is told.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            state.cbSize,
            (&raw mut state).cast(),
            0,
        )
    };
    if read == 0 || state.dwFlags & HCF_HIGHCONTRASTON == 0 {
        return None;
    }
    // SAFETY: GetSysColor only reads, and these indices exist.
    let system = |index| from_colorref(unsafe { GetSysColor(index) });
    Some(system_palette(
        system(COLOR_WINDOW),
        system(COLOR_WINDOWTEXT),
        system(COLOR_HIGHLIGHT),
        system(COLOR_HIGHLIGHTTEXT),
    ))
}

/// Windows gives 0x00BBGGRR.
fn from_colorref(value: u32) -> u32 {
    value.swap_bytes() >> 8
}

fn system_palette(window: u32, text: u32, highlight: u32, on_highlight: u32) -> Palette {
    Palette {
        bg: window,
        surface: window,
        line: text,
        text,
        muted: text,
        accent: highlight,
        on_accent: on_highlight,
        ring_outer: window,
        ring_inner: window,
        second: highlight,
        on_second: on_highlight,
        raised: window,
    }
}

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// The toolkit's font, kept for the system choice.
struct SystemFont(SharedString);

impl Global for SystemFont {}

/// Gives the toolkit's own controls the palette's colours and the chosen font.
pub fn apply(
    palette: Palette,
    family: Option<&'static str>,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    if !cx.has_global::<SystemFont>() {
        let font = Theme::global(cx).font_family.clone();
        cx.set_global(SystemFont(font));
    }
    let family = family.map_or_else(|| cx.global::<SystemFont>().0.clone(), SharedString::from);
    // A high contrast theme can be light.
    let mode = if color(palette.bg).l > 0.5 {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    Theme::change(mode, window, cx);
    let [bg, surface, line, text, muted, accent, on_accent, raised] = [
        palette.bg,
        palette.surface,
        palette.line,
        palette.text,
        palette.muted,
        palette.accent,
        palette.on_accent,
        palette.raised,
    ]
    .map(color);
    Theme::update(cx, |theme| {
        theme.font_family = family;
        // Soft shapes, as on the web: pill buttons and very round dialogs.
        theme.radius = px(16.);
        theme.radius_lg = px(28.);
        let lifted = raised.blend(text.opacity(0.08));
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
        c.primary_foreground = on_accent;
        (c.button_primary, c.button_primary_hover) = (accent, accent);
        c.button_primary_active = accent;
        c.button_primary_foreground = on_accent;

        (c.secondary, c.secondary_hover, c.secondary_active) = (raised, lifted, lifted);
        c.secondary_foreground = text;
        (c.button, c.button_hover, c.button_active) = (raised, lifted, lifted);
        c.button_foreground = text;
        (c.accent, c.accent_foreground) = (raised, text);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_starts_and_ends_on_its_palettes() {
        let [white, pink, ..] = PALETTES;
        assert_eq!(white.mix(pink, 0.).bg, white.bg);
        assert_eq!(white.mix(pink, 1.).bg, pink.bg);
        assert_eq!(white.mix(pink, 1.).accent, pink.accent);
    }

    #[test]
    fn system_colours_are_read_red_first() {
        assert_eq!(from_colorref(0x00_33_22_11), 0x11_22_33);
    }
}
