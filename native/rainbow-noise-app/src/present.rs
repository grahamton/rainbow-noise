//! What the window shows, worked out without any interface code so it can be
//! tested. Wording and rules follow `app.mjs`.

use crate::player::State;
use crate::render::TIMER_FADE_SECONDS;
use crate::settings::Preset;
use noise_dsp::Controls;
use std::time::Duration;

pub const CHANNELS: [&str; 4] = ["White", "Pink", "Brown", "Green"];

pub fn channel(controls: &Controls, index: usize) -> f64 {
    [
        controls.white,
        controls.pink,
        controls.brown,
        controls.green,
    ][index]
}

pub fn set_channel(controls: &mut Controls, index: usize, value: f64) {
    let slot = match index {
        0 => &mut controls.white,
        1 => &mut controls.pink,
        2 => &mut controls.brown,
        _ => &mut controls.green,
    };
    *slot = value;
}

pub fn percent(value: f64) -> u32 {
    (value * 100.0).round() as u32
}

/// One colour at full and the other three silent.
pub fn solo(mut controls: Controls, index: usize) -> Controls {
    for i in 0..CHANNELS.len() {
        set_channel(&mut controls, i, if i == index { 1.0 } else { 0.0 });
    }
    controls
}

pub fn is_solo(controls: &Controls, index: usize) -> bool {
    (0..CHANNELS.len()).all(|i| percent(channel(controls, i)) == if i == index { 100 } else { 0 })
}

pub fn is_silent_mix(controls: &Controls) -> bool {
    (0..CHANNELS.len()).all(|i| percent(channel(controls, i)) == 0)
}

pub fn power_label(state: State) -> &'static str {
    match state {
        State::Stopped => "Start",
        State::Playing => "Stop",
        State::Paused => "Resume",
    }
}

/// The line under the title.
pub fn subtitle(
    state: State,
    remaining: Option<Duration>,
    timer_minutes: u64,
    timer_done: bool,
) -> String {
    let fading = remaining.is_some_and(|d| !d.is_zero() && d.as_secs_f64() <= TIMER_FADE_SECONDS);
    match state {
        State::Playing if fading => "Fading out".into(),
        State::Playing if remaining.is_some() => {
            format!("Playing · stops in {}", countdown(remaining))
        }
        State::Playing => "Playing".into(),
        State::Paused => "Paused".into(),
        State::Stopped if timer_done => "Timer done".into(),
        State::Stopped if timer_minutes > 0 => format!("Ready · {timer_minutes} min timer"),
        State::Stopped => "Ready".into(),
    }
}

/// The colour the window takes, and the fallback media title names: the
/// loudest, the first of them in a tie.
pub fn strongest(controls: &Controls) -> usize {
    (1..CHANNELS.len()).fold(0, |best, i| {
        if channel(controls, i) > channel(controls, best) {
            i
        } else {
            best
        }
    })
}

/// The name in large type: a matching preset, a single colour, or a blend.
pub fn window_title(controls: &Controls, presets: &[Preset]) -> String {
    let preset = presets.iter().any(|p| p.matches(controls));
    let mut audible = (0..CHANNELS.len()).filter(|&i| percent(channel(controls, i)) > 0);
    // Alone at any level, a colour is that noise, not a blend.
    let alone = audible.next().filter(|_| audible.next().is_none());
    match alone {
        Some(i) if !preset => format!("{} noise", CHANNELS[i]),
        _ => media_title(controls, presets),
    }
}

/// The tray menu's Pause or Resume item, and whether it can be chosen.
pub fn tray_toggle(state: State) -> (&'static str, bool) {
    match state {
        State::Stopped => ("Pause", false),
        State::Playing => ("Pause", true),
        State::Paused => ("Resume", true),
    }
}

/// Closing the window leaves the app in the tray while there is a session.
pub fn keeps_running_when_closed(state: State) -> bool {
    state != State::Stopped
}

/// The name shown in the Windows media controls: the matching preset, else the
/// strongest colour.
pub fn media_title(controls: &Controls, presets: &[Preset]) -> String {
    if let Some(preset) = presets.iter().find(|p| p.matches(controls)) {
        return preset.name.clone();
    }
    let strongest = strongest(controls);
    if channel(controls, strongest) > 0.0 {
        format!("{} Blend", CHANNELS[strongest])
    } else {
        "Silence".into()
    }
}

/// `MM:SS`, rounded up so a full countdown reads its whole length.
pub fn countdown(remaining: Option<Duration>) -> String {
    let Some(remaining) = remaining else {
        return "--:--".into();
    };
    let seconds = remaining.as_millis().div_ceil(1000);
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_isolates_one_colour_and_keeps_the_rest() {
        let start = Controls {
            warmth: 0.4,
            ..Controls::default()
        };
        let pink = solo(start, 1);
        assert!(is_solo(&pink, 1) && !is_solo(&pink, 0));
        assert_eq!((pink.warmth, pink.volume), (0.4, 0.35));
        assert!(is_solo(&solo(pink, 1), 1), "solo is not a toggle");
        assert!(!is_silent_mix(&pink));
    }

    #[test]
    fn a_blend_is_not_a_solo_and_zero_is_silent() {
        let mut controls = Controls::default();
        set_channel(&mut controls, 2, 0.5);
        assert!((0..4).all(|i| !is_solo(&controls, i)));
        set_channel(&mut controls, 0, 0.0);
        set_channel(&mut controls, 2, 0.004);
        assert!(is_silent_mix(&controls));
    }

    #[test]
    fn countdown_rounds_up() {
        assert_eq!(countdown(None), "--:--");
        assert_eq!(countdown(Some(Duration::from_millis(899_001))), "15:00");
        assert_eq!(countdown(Some(Duration::from_secs(90 * 60))), "90:00");
        assert_eq!(countdown(Some(Duration::ZERO)), "00:00");
    }

    #[test]
    fn the_subtitle_and_power_follow_the_transport() {
        let soon = Some(Duration::from_secs(20));
        let later = Some(Duration::from_secs(90));
        assert_eq!(subtitle(State::Playing, soon, 15, false), "Fading out");
        assert_eq!(
            subtitle(State::Playing, later, 15, false),
            "Playing · stops in 01:30"
        );
        assert_eq!(subtitle(State::Playing, None, 0, false), "Playing");
        assert_eq!(subtitle(State::Paused, soon, 15, false), "Paused");
        assert_eq!(subtitle(State::Stopped, None, 15, true), "Timer done");
        assert_eq!(
            subtitle(State::Stopped, None, 30, false),
            "Ready · 30 min timer"
        );
        assert_eq!(subtitle(State::Stopped, None, 0, false), "Ready");
        assert_eq!(power_label(State::Paused), "Resume");
    }

    #[test]
    fn the_window_title_names_a_single_colour() {
        let mut controls = solo(Controls::default(), 1);
        assert_eq!(
            (strongest(&controls), window_title(&controls, &[])),
            (1, "Pink noise".into())
        );
        set_channel(&mut controls, 1, 0.45);
        assert_eq!(window_title(&controls, &[]), "Pink noise");
        set_channel(&mut controls, 1, 1.0);
        set_channel(&mut controls, 2, 0.5);
        assert_eq!(window_title(&controls, &[]), "Pink Blend");
        let presets = [Preset {
            name: "deep".into(),
            mix: [0.0, 1.0, 0.5, 0.0, 0.0],
        }];
        assert_eq!(window_title(&controls, &presets), "deep");
    }

    #[test]
    fn the_media_title_names_the_preset_or_the_strongest_colour() {
        let mut controls = Controls::default();
        let presets = [Preset {
            name: "Office".into(),
            mix: [1.0, 0.0, 0.0, 0.0, 0.0],
        }];
        assert_eq!(media_title(&controls, &presets), "Office");
        set_channel(&mut controls, 2, 1.0);
        assert_eq!(media_title(&controls, &presets), "White Blend", "a tie");
        set_channel(&mut controls, 0, 0.3);
        assert_eq!(media_title(&controls, &presets), "Brown Blend");
        set_channel(&mut controls, 0, 0.0);
        set_channel(&mut controls, 2, 0.0);
        assert_eq!(media_title(&controls, &[]), "Silence");
    }

    #[test]
    fn the_tray_follows_the_session() {
        assert_eq!(tray_toggle(State::Playing), ("Pause", true));
        assert_eq!(tray_toggle(State::Paused), ("Resume", true));
        assert!(!tray_toggle(State::Stopped).1);
        assert!(keeps_running_when_closed(State::Playing));
        assert!(keeps_running_when_closed(State::Paused));
        assert!(!keeps_running_when_closed(State::Stopped));
    }
}
