//! The Rainbow Noise app. Playback lives in `Session`, outside the view, so
//! that it carries on in the tray when the window is closed.

// No console window behind release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonGroup, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Selectable, Sizable, Size, WindowExt, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use media::Media;
use noise_dsp::Controls;
use rainbow_noise_app::eventlog;
use rainbow_noise_app::instance;
use rainbow_noise_app::player::{Player, State};
use rainbow_noise_app::present;
use rainbow_noise_app::settings::{self, Preset, Settings, Typeface};
use rainbow_noise_app::timer::TIMER_MINUTES;
use std::borrow::Cow;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use theme::{PALETTES, Palette, color};
use tray::{Command, Tray};

mod media;
mod theme;
mod tray;

const ABOUT: &str = "I got tired of hearing the same loop while trying to fall asleep. \
The eight-hour tracks I found often sounded thin on my phone, too. So I built Rainbow Noise \
to make its own sound as it plays. I’d love to turn it into a box you can plug in someday. \
For now, I use it to focus or sleep. Hope you enjoy it too.";

/// The bundled fonts, under the SIL Open Font License.
const FONTS: [&[u8]; 3] = [
    include_bytes!("../../../fonts/Figtree.ttf"),
    include_bytes!("../../../fonts/OpenDyslexic.otf"),
    include_bytes!("../../../fonts/AtkinsonHyperlegibleNext.ttf"),
];

/// Slider positions: the four channels in `present::CHANNELS` order, then these.
const VOLUME: usize = 4;
const WARMTH: usize = 5;

/// The window's two sizes: the bedside view and the full mode.
const BEDSIDE: (f32, f32) = (420., 760.);
const FULL: (f32, f32) = (1000., 680.);

/// A change of colour mode fades over this many steps.
const FADE_STEPS: u32 = 24;
const FADE_STEP: Duration = Duration::from_millis(16);

/// One swell and fall of the rings while playing.
const BREATH: Duration = Duration::from_secs(8);
/// The rings rest after this many breaths (two minutes), so that a night of
/// playback costs no drawing.
const BREATHS: u32 = 15;
const DRAWER_SLIDE: Duration = Duration::from_millis(260);

/// How long a control must rest before it is written, so a drag saves once.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// While playing, the log notes the stream's health this often, and once soon
/// after starting.
const BEAT: Duration = Duration::from_secs(600);
const FIRST_BEAT: Duration = Duration::from_secs(60);
/// A gap this long between ticks means the whole app was not running.
const HELD_UP: Duration = Duration::from_secs(30);

struct Session {
    player: Player,
    /// Which view to open the window in. Not saved.
    full: bool,
    timer_done: bool,
    error: Option<String>,
    presets: Vec<Preset>,
    typeface: Typeface,
    /// Where settings are saved, unless the file there must be left alone.
    path: Option<PathBuf>,
    /// When the controls last changed, if not yet saved.
    changed: Option<Instant>,
    save_failed: bool,
    next_beat: Instant,
    last_tick: Instant,
    /// The countdown second last drawn, so that it is drawn once.
    shown_second: Option<u128>,
}

impl Session {
    fn new() -> Self {
        let path = settings::default_path();
        let (saved, writable) = path
            .as_deref()
            .map_or((Settings::default(), false), settings::load);
        let mut player = Player::new(saved.controls);
        // The window has no level meter yet.
        player.set_meter_enabled(false);
        Self {
            player,
            full: false,
            timer_done: false,
            error: None,
            presets: saved.presets,
            typeface: saved.typeface,
            path: path.filter(|_| writable),
            changed: None,
            save_failed: !writable,
            next_beat: Instant::now(),
            last_tick: Instant::now(),
            shown_second: None,
        }
    }

    fn set_controls(&mut self, controls: Controls) {
        self.player.set_controls(controls);
        self.changed = Some(Instant::now());
    }

    fn save(&mut self) {
        self.changed = None;
        let Some(path) = &self.path else {
            return;
        };
        let settings = Settings {
            controls: self.player.controls(),
            presets: self.presets.clone(),
            typeface: self.typeface,
        };
        let result = settings::save(path, &settings);
        if let Err(error) = &result {
            eventlog::write(&format!("could not save settings: {error}"));
        }
        self.save_failed = result.is_err();
    }

    fn value(&self, slider: usize) -> f64 {
        let controls = self.player.controls();
        match slider {
            VOLUME => controls.volume,
            WARMTH => controls.warmth,
            channel => present::channel(&controls, channel),
        }
    }

    fn set_value(&mut self, slider: usize, value: f64) {
        let mut controls = self.player.controls();
        match slider {
            VOLUME => controls.volume = value,
            WARMTH => controls.warmth = value,
            channel => present::set_channel(&mut controls, channel, value),
        }
        self.set_controls(controls);
    }

    fn power(&mut self) {
        if self.player.state() == State::Playing {
            self.stop("Stop button");
            return;
        }
        self.error = None;
        self.timer_done = false;
        let resuming = self.player.state() == State::Paused;
        match self.player.start() {
            Ok(()) if self.player.state() == State::Playing => {
                self.next_beat = Instant::now() + FIRST_BEAT;
                let what = if resuming { "resumed" } else { "started" };
                let volume = present::percent(self.player.controls().volume);
                let timer = self.player.timer_length().as_secs() / 60;
                eventlog::write(&format!(
                    "{what} playing, volume {volume}%, sleep timer {timer} min"
                ));
            }
            Ok(()) => eventlog::write("the sleep timer ran out while paused"),
            Err(error) => {
                eventlog::write(&format!("could not start audio: {error}"));
                self.error = Some(error.to_string());
            }
        }
    }

    /// The stream's health, to go at the end of a log line.
    fn report(&self) -> String {
        self.player
            .report()
            .map_or(String::new(), |report| format!("; {report}"))
    }

    /// The tray menu's item. It does nothing when stopped.
    fn pause_or_resume(&mut self) {
        match self.player.state() {
            State::Playing => self.pause("tray menu"),
            State::Paused => self.power(),
            State::Stopped => {}
        }
    }

    /// Releases the device until the user resumes.
    fn pause(&mut self, reason: &str) {
        if self.player.state() == State::Playing {
            let report = self.report();
            self.player.pause();
            eventlog::write(&format!("paused: {reason}{report}"));
        }
    }

    fn stop(&mut self, reason: &str) {
        if self.player.state() != State::Stopped {
            let report = self.report();
            self.player.stop();
            eventlog::write(&format!("stopped: {reason}{report}"));
        }
    }

    /// Returns true if something the window shows may have changed.
    fn tick(&mut self) -> bool {
        let due = self.changed.is_some_and(|at| at.elapsed() >= SAVE_DELAY);
        if due {
            self.save();
        }
        let held = self.last_tick.elapsed();
        self.last_tick = Instant::now();
        if held >= HELD_UP {
            eventlog::write(&format!("the app was held up for {} s", held.as_secs()));
        }
        // Never carry on to another device by itself.
        if self.player.failed() {
            let failure = self.player.failure().unwrap_or_default();
            self.pause(&format!("the audio device failed: {failure}"));
            return true;
        }
        if self.player.default_changed() {
            self.pause("the default output changed");
            return true;
        }
        if self.player.state() == State::Playing && Instant::now() >= self.next_beat {
            self.next_beat = Instant::now() + BEAT;
            let (report, usage) = (self.report(), eventlog::usage());
            eventlog::write(&format!("playing{report}; {usage}"));
        }
        if self.player.poll() {
            eventlog::write("sleep timer finished, audio released");
            self.timer_done = true;
            return true;
        }
        // Rounded up, as the countdown shows it.
        let second = self
            .player
            .timer_remaining()
            .map(|left| left.as_millis().div_ceil(1000));
        let ticked = second != std::mem::replace(&mut self.shown_second, second);
        due || ticked
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Drawer {
    Mix,
    Timer,
    Presets,
}

struct Panel {
    session: Entity<Session>,
    sliders: [Entity<SliderState>; 6],
    drawer: Option<Drawer>,
    /// The colour the window is tinted with.
    mode: usize,
    /// The font the window is drawn in.
    typeface: Typeface,
    /// The colours on screen, which fade towards those of `mode`.
    shown: Palette,
    fade: Option<Task<()>>,
    /// Whether the window has focus, so is worth animating.
    active: bool,
    _subscriptions: Vec<Subscription>,
}

impl Panel {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sliders: [Entity<SliderState>; 6] = std::array::from_fn(|i| {
            let value = present::percent(session.read(cx).value(i)) as f32;
            cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(100.)
                    .step(1.)
                    .default_value(value)
            })
        });

        let mut subscriptions: Vec<Subscription> = sliders
            .iter()
            .enumerate()
            .map(|(i, slider)| {
                cx.subscribe(slider, move |this, _, event: &SliderEvent, cx| {
                    let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                    let value = f64::from(value.end()) / 100.0;
                    this.session.update(cx, |session, cx| {
                        session.set_value(i, value);
                        cx.notify();
                    });
                })
            })
            .collect();
        let mode = present::strongest(&session.read(cx).player.controls());
        let typeface = session.read(cx).typeface;
        theme::apply(PALETTES[mode], typeface.family(), Some(window), cx);
        subscriptions.push(
            cx.observe_in(&session, window, |this, session, window, cx| {
                let mode = present::strongest(&session.read(cx).player.controls());
                let typeface = session.read(cx).typeface;
                if typeface != this.typeface {
                    this.typeface = typeface;
                    theme::apply(this.shown, typeface.family(), Some(window), cx);
                }
                if mode != this.mode {
                    this.mode = mode;
                    this.fade_colours(window, cx);
                }
                cx.notify();
            }),
        );

        subscriptions.push(cx.observe_window_activation(window, |_, _, cx| cx.notify()));

        Self {
            session,
            sliders,
            typeface,
            shown: PALETTES[mode],
            fade: None,
            active: false,
            drawer: None,
            mode,
            _subscriptions: subscriptions,
        }
    }

    /// Moves the window's colours to those of the current mode.
    fn fade_colours(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.shown;
        let to = PALETTES[self.mode];
        self.fade = Some(cx.spawn_in(window, async move |this, cx| {
            for step in 1..=FADE_STEPS {
                cx.background_executor().timer(FADE_STEP).await;
                let faded = this.update_in(cx, |this, window, cx| {
                    this.shown = from.mix(to, step as f32 / FADE_STEPS as f32);
                    theme::apply(this.shown, this.typeface.family(), Some(window), cx);
                    cx.notify();
                });
                if faded.is_err() {
                    break;
                }
            }
        }));
    }

    fn solo(&mut self, channel: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            let controls = present::solo(session.player.controls(), channel);
            session.set_controls(controls);
            cx.notify();
        });
        self.sync_sliders(window, cx);
    }

    fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (i, slider) in self.sliders.iter().enumerate() {
            let value = present::percent(self.session.read(cx).value(i)) as f32;
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
    }

    fn apply_preset(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            if let Some(preset) = session.presets.get(index) {
                let controls = preset.apply(session.player.controls());
                session.set_controls(controls);
                cx.notify();
            }
        });
        self.sync_sliders(window, cx);
    }

    /// Saves the current mix, or renames or deletes the preset at `editing`.
    fn preset_dialog(&self, editing: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let existing = editing.and_then(|i| session.read(cx).presets.get(i).cloned());
        let mix = existing.as_ref().map_or_else(
            || settings::mix_of(&session.read(cx).player.controls()),
            |preset| preset.mix,
        );
        let name = existing.map(|preset| preset.name).unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. Deep Rain")
                .default_value(name)
        });

        // Returns false, keeping the dialog open, while the name is empty.
        let commit: Rc<dyn Fn(&mut App) -> bool> = {
            let (session, input) = (session.clone(), input.clone());
            Rc::new(move |cx| {
                let Some(name) = settings::clean_name(&input.read(cx).value()) else {
                    return false;
                };
                session.update(cx, |session, cx| {
                    match editing.and_then(|i| session.presets.get_mut(i)) {
                        Some(preset) => preset.name = name,
                        None => session.presets.push(Preset { name, mix }),
                    }
                    session.save();
                    cx.notify();
                });
                true
            })
        };

        let field = input.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let mut footer = DialogFooter::new();
            if let Some(index) = editing {
                let session = session.clone();
                footer = footer.child(Button::new("delete").label("Delete").ghost().on_click(
                    move |_, window, cx| {
                        session.update(cx, |session, cx| {
                            if index < session.presets.len() {
                                session.presets.remove(index);
                                session.save();
                                cx.notify();
                            }
                        });
                        window.close_dialog(cx);
                    },
                ));
            }
            let save = commit.clone();
            let enter = commit.clone();
            footer = footer
                .child(
                    Button::new("cancel")
                        .label("Cancel")
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(Button::new("save").label("Save").primary().on_click(
                    move |_, window, cx| {
                        if save(cx) {
                            window.close_dialog(cx);
                        }
                    },
                ));
            dialog
                .title(if editing.is_some() {
                    "Edit preset"
                } else {
                    "Save preset"
                })
                .on_ok(move |_, _, cx| enter(cx))
                .child(
                    v_flex()
                        .gap_2()
                        .child(settings::summary(mix))
                        .child(Input::new(&field)),
                )
                .footer(footer)
        });
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn presets_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let controls = session.player.controls();
        let presets = session.presets.clone();
        let muted = cx.theme().muted_foreground;

        let chips: Vec<_> = presets
            .iter()
            .enumerate()
            .map(|(i, preset)| {
                let active = preset.matches(&controls);
                h_flex()
                    .child(
                        Button::new(("preset", i))
                            .label(preset.name.clone())
                            .selected(active)
                            .when(active, |b| b.primary())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_preset(i, window, cx);
                            })),
                    )
                    .child(Button::new(("preset-edit", i)).label("✎").ghost().on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.preset_dialog(Some(i), window, cx);
                        }),
                    ))
            })
            .collect();

        v_flex()
            .w_full()
            .gap_2()
            .child(h_flex().justify_end().child(
                Button::new("save-mix").label("Save mix").on_click(
                    cx.listener(|this, _, window, cx| this.preset_dialog(None, window, cx)),
                ),
            ))
            .child(if chips.is_empty() {
                div().text_color(muted).child("Save your current mix.")
            } else {
                h_flex().flex_wrap().gap_2().children(chips)
            })
    }

    fn level_row(&self, label: &'static str, slider: usize, cx: &App) -> impl IntoElement {
        let value = present::percent(self.session.read(cx).value(slider));
        h_flex()
            .w_full()
            .gap_3()
            .child(div().w(px(104.)).child(label))
            .child(
                div().flex_1().child(
                    Slider::new(&self.sliders[slider])
                        .accessibility_label(label)
                        .w_full(),
                ),
            )
            .child(div().w(px(52.)).text_right().child(format!("{value}%")))
    }

    /// The timer's lengths. Unless `compact`, with a large countdown above and
    /// a note below.
    fn timer_row(&self, compact: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.shown;
        let chosen = ButtonCustomVariant::new(cx)
            .color(color(palette.second))
            .foreground(color(palette.on_second))
            .hover(color(palette.second))
            .active(color(palette.second));
        let player = &self.session.read(cx).player;
        let selected = player.timer_length().as_secs() / 60;
        let countdown = present::countdown(player.timer_remaining());
        let session = self.session.clone();

        v_flex()
            .w_full()
            .gap_2()
            .when(!compact, |row| {
                row.items_center()
                    .child(div().text_size(px(48.)).child(countdown))
            })
            .child(
                ButtonGroup::new("timer")
                    .outline()
                    .children(TIMER_MINUTES.map(|minutes| {
                        let label = if minutes == 0 {
                            "Off".to_string()
                        } else {
                            format!("{minutes} min")
                        };
                        Button::new(("timer", minutes as usize))
                            .label(label)
                            .selected(minutes == selected)
                            .when(minutes == selected, |b| b.custom(chosen))
                    }))
                    .on_click(move |clicked, _, cx| {
                        let Some(&minutes) = clicked.first().and_then(|&i| TIMER_MINUTES.get(i))
                        else {
                            return;
                        };
                        session.update(cx, |session, cx| {
                            session.player.set_timer(Duration::from_secs(minutes * 60));
                            session.timer_done = false;
                            cx.notify();
                        });
                    }),
            )
            .when(!compact, |row| {
                row.child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child("Fades out over the last 30 seconds."),
                )
            })
    }

    fn open_drawer(&mut self, drawer: Option<Drawer>, cx: &mut Context<Self>) {
        self.drawer = drawer;
        cx.notify();
    }

    /// The play button in its two rings.
    fn transport(&self, state: State, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = state == State::Playing;
        let palette = self.shown;
        let button = Button::new("power")
            .primary()
            .rounded(px(76.))
            .w(px(152.))
            .h(px(152.))
            .tooltip(present::power_label(state))
            .accessibility_label(present::power_label(state))
            .child(
                Icon::new(if playing {
                    IconName::Square
                } else {
                    IconName::Play
                })
                .with_size(Size::Size(px(52.))),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.session.update(cx, |session, cx| {
                    session.power();
                    cx.notify();
                });
            }));
        let ring = |size: f32| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(size))
                .rounded_full()
        };
        let outer = ring(280.).bg(color(palette.ring_outer)).child(
            ring(220.)
                .bg(color(palette.ring_inner))
                .border(px(6.))
                .border_color(color(palette.second))
                .child(button),
        );
        // The fixed frame keeps the swelling ring from moving its neighbours.
        let frame = ring(300.);
        if !(playing && self.active) {
            return frame.child(outer);
        }
        frame.child(outer.with_animation(
            "breathe",
            Animation::new(BREATH * BREATHS).with_max_fps(30.),
            move |ring, phase| {
                let swell = (1. - (phase * BREATHS as f32 * std::f32::consts::TAU).cos()) / 2.;
                let glow = color(palette.second).opacity(0.3 * swell);
                ring.size(px(280. + 20. * swell))
                    .bg(color(palette.ring_outer).blend(glow))
            },
        ))
    }

    /// One dot per noise colour; choosing one plays that colour alone.
    fn dots(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let controls = self.session.read(cx).player.controls();
        let mode = self.mode;
        let dots: Vec<_> = (0..present::CHANNELS.len())
            .map(|i| {
                let ring = if i == mode {
                    color(PALETTES[i].accent)
                } else {
                    color(self.shown.bg)
                };
                let plain = ButtonCustomVariant::new(cx)
                    .color(color(self.shown.bg))
                    .hover(color(self.shown.surface))
                    .active(color(self.shown.surface));
                Button::new(("colour", i))
                    .custom(plain)
                    .rounded(px(22.))
                    .size(px(44.))
                    .p_0()
                    .border_2()
                    .border_color(ring)
                    .accessibility_label(format!("{} noise", present::CHANNELS[i]))
                    .selected(present::is_solo(&controls, i))
                    .child(
                        div()
                            .size(px(24.))
                            .flex_none()
                            .rounded_full()
                            .bg(color(PALETTES[i].accent)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.solo(i, window, cx);
                    }))
            })
            .collect();
        h_flex().gap_3().children(dots)
    }

    /// The three buttons along the bottom, each showing its current setting.
    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let warmth = present::percent(session.player.controls().warmth);
        let minutes = session.player.timer_length().as_secs() / 60;
        let timer = if minutes == 0 {
            "Off".to_string()
        } else {
            format!("{minutes} min")
        };
        let tabs = [
            (Drawer::Mix, "Mix", format!("Warmth {warmth}%")),
            (Drawer::Timer, "Timer", timer),
            (
                Drawer::Presets,
                "Presets",
                format!("{} saved", session.presets.len()),
            ),
        ];
        let muted = cx.theme().muted_foreground;
        let line = cx.theme().border;

        h_flex()
            .w_full()
            .gap_2()
            .p_4()
            .border_t_1()
            .border_color(line)
            .children(tabs.into_iter().map(|(drawer, name, value)| {
                Button::new(name)
                    .rounded(px(14.))
                    .h(px(56.))
                    .flex_1()
                    .accessibility_label(format!("{name}, {value}"))
                    .child(
                        v_flex()
                            .items_center()
                            .child(name)
                            .child(div().text_xs().text_color(muted).child(value)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_drawer(Some(drawer), cx);
                    }))
            }))
    }

    /// The four colours, then warmth and volume.
    fn mix_rows(&self, cx: &App) -> impl IntoElement {
        let names = present::CHANNELS.into_iter().chain(["Warmth", "Volume"]);
        let slots = (0..present::CHANNELS.len()).chain([WARMTH, VOLUME]);
        let rows: Vec<_> = names
            .zip(slots)
            .map(|(name, slot)| self.level_row(name, slot, cx).into_any_element())
            .collect();
        v_flex().w_full().gap_3().children(rows)
    }

    fn set_full(&mut self, full: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (width, height) = if full { FULL } else { BEDSIDE };
        window.resize(size(px(width), px(height)));
        self.drawer = None;
        self.session.update(cx, |session, _| session.full = full);
        cx.notify();
    }

    fn about_button() -> Button {
        Button::new("about")
            .label("About")
            .ghost()
            .on_click(|_, window, cx| {
                window.open_dialog(cx, |dialog, _, _| {
                    dialog.title("About Rainbow Noise").child(ABOUT)
                });
            })
    }

    /// Opens the font choice, each name in its own font.
    fn font_button(&self) -> Button {
        let session = self.session.clone();
        Button::new("font")
            .label("Font")
            .ghost()
            .on_click(move |_, window, cx| {
                let session = session.clone();
                window.open_dialog(cx, move |dialog, _, cx| {
                    let chosen = session.read(cx).typeface;
                    let choices: Vec<_> = Typeface::ALL
                        .into_iter()
                        .enumerate()
                        .map(|(i, face)| {
                            let session = session.clone();
                            Button::new(("face", i))
                                .label(face.label())
                                .h(px(44.))
                                .w_full()
                                .selected(face == chosen)
                                .when(face == chosen, |b| b.primary())
                                .when_some(face.family(), |b, family| b.font_family(family))
                                .on_click(move |_, _, cx| {
                                    session.update(cx, |session, cx| {
                                        session.typeface = face;
                                        session.changed = Some(Instant::now());
                                        cx.notify();
                                    });
                                })
                        })
                        .collect();
                    dialog
                        .title("Font")
                        .child(v_flex().gap_2().children(choices))
                });
            })
    }

    /// The full mode's named colour buttons.
    fn colour_pills(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let controls = self.session.read(cx).player.controls();
        let palette = self.shown;
        let mode = self.mode;
        let pills: Vec<_> = (0..present::CHANNELS.len())
            .map(|i| {
                let plain = ButtonCustomVariant::new(cx)
                    .color(color(palette.bg))
                    .foreground(color(palette.text))
                    .hover(color(palette.surface))
                    .active(color(palette.surface));
                Button::new(("pill", i))
                    .custom(plain)
                    .rounded(px(22.))
                    .h(px(44.))
                    .border_1()
                    .border_color(if i == mode {
                        color(PALETTES[i].accent)
                    } else {
                        color(palette.line)
                    })
                    .accessibility_label(format!("{} noise", present::CHANNELS[i]))
                    .selected(present::is_solo(&controls, i))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .size(px(12.))
                                    .flex_none()
                                    .rounded_full()
                                    .bg(color(PALETTES[i].accent)),
                            )
                            .child(present::CHANNELS[i]),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.solo(i, window, cx);
                    }))
            })
            .collect();
        h_flex().gap_2().children(pills)
    }

    /// The player on the left, with every tool open on the right.
    fn full_view(
        &self,
        title: String,
        subtitle: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = self.shown;
        let state = self.session.read(cx).player.state();
        let muted = cx.theme().muted_foreground;
        let countdown = present::countdown(self.session.read(cx).player.timer_remaining());
        let heading = |text: &'static str| div().text_base().child(text);

        let header = h_flex()
            .w_full()
            .h(px(64.))
            .flex_none()
            .justify_between()
            .px_6()
            .border_b_1()
            .border_color(color(palette.line))
            .child(div().text_sm().text_color(muted).child("Rainbow Noise"))
            .child(self.colour_pills(cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.font_button())
                    .child(Self::about_button())
                    .child(
                        Button::new("bedside")
                            .label("Bedside view")
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_full(false, window, cx);
                            })),
                    ),
            );

        let player = v_flex()
            .w(px(420.))
            .h_full()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_6()
            .child(self.transport(state, cx))
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(div().text_size(px(30.)).child(title))
                    .child(div().text_sm().text_color(muted).child(subtitle)),
            );

        let tools = v_flex()
            .id("tools")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .px_8()
            .py_6()
            .gap_3()
            .bg(color(palette.surface))
            .child(heading("Mix"))
            .child(self.mix_rows(cx))
            .child(
                h_flex()
                    .justify_between()
                    .child(heading("Sleep timer"))
                    .child(div().text_color(muted).child(countdown)),
            )
            .child(self.timer_row(true, cx))
            .child(heading("Presets"))
            .child(self.presets_section(cx));

        v_flex()
            .size_full()
            .child(header)
            .child(h_flex().flex_1().min_h_0().child(player).child(tools))
    }

    fn drawer_sheet(&self, drawer: Drawer, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, body) = match drawer {
            Drawer::Mix => ("Mix", self.mix_rows(cx).into_any_element()),
            Drawer::Timer => ("Sleep timer", self.timer_row(false, cx).into_any_element()),
            Drawer::Presets => ("Presets", self.presets_section(cx).into_any_element()),
        };
        let palette = self.shown;
        // Stable while the drawer is open, so the slide plays once per opening.
        let opening = drawer as usize;
        let slide = || Animation::new(DRAWER_SLIDE).with_easing(ease_out_quint());

        v_flex()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .id("drawer-backdrop")
                    .flex_1()
                    .on_click(cx.listener(|this, _, _, cx| this.open_drawer(None, cx)))
                    .with_animation(("drawer-dim", opening), slide(), |backdrop, t| {
                        backdrop.bg(hsla(0., 0., 0., 0.55 * t))
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_4()
                    .px_6()
                    .pt_4()
                    .pb_7()
                    .rounded_t(px(24.))
                    .bg(color(palette.surface))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_xl().child(title))
                            .child(
                                Button::new("close-drawer")
                                    .icon(IconName::Close)
                                    .ghost()
                                    .accessibility_label("Close")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_drawer(None, cx);
                                    })),
                            ),
                    )
                    .child(body)
                    .with_animation(("drawer-sheet", opening), slide(), |sheet, t| {
                        sheet.relative().top(px(420. * (1. - t)))
                    }),
            )
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.active = window.is_window_active();
        let session = self.session.read(cx);
        let full = session.full;
        let state = session.player.state();
        let controls = session.player.controls();
        let title = present::window_title(&controls, &session.presets);
        let subtitle = match &session.error {
            Some(_) => "Audio error · press Play to retry".to_string(),
            None if session.save_failed => "Settings not saved".to_string(),
            None if state == State::Playing && present::is_silent_mix(&controls) => {
                "Raise a noise fader to hear playback".to_string()
            }
            None => present::subtitle(
                state,
                session.player.timer_remaining(),
                session.player.timer_length().as_secs() / 60,
                session.timer_done,
            ),
        };
        let root = v_flex()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        if full {
            return root.child(self.full_view(title, subtitle, cx));
        }

        let muted = cx.theme().muted_foreground;
        let header =
            h_flex()
                .w_full()
                .h(px(56.))
                .justify_between()
                .pl_6()
                .pr_4()
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .when(self.typeface != Typeface::OpenDyslexic, |name| {
                            name.child("Rainbow Noise")
                        }),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(self.font_button())
                        .child(Self::about_button())
                        .child(Button::new("full").label("Full mode").ghost().on_click(
                            cx.listener(|this, _, window, cx| {
                                this.set_full(true, window, cx);
                            }),
                        )),
                );

        let centre = v_flex()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .gap_6()
            .child(self.transport(state, cx))
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(div().text_size(px(30.)).child(title))
                    .child(div().text_sm().text_color(muted).child(subtitle)),
            )
            .child(self.dots(cx));

        root.child(header)
            .child(centre)
            .child(self.tabs(cx))
            .when_some(self.drawer, |root, drawer| {
                root.child(self.drawer_sheet(drawer, cx))
            })
    }
}

/// The window, if one is open. The app can run without it.
#[derive(Default)]
struct MainWindow {
    handle: Option<AnyWindowHandle>,
    opening: bool,
}

impl Global for MainWindow {}

fn show_window(session: Entity<Session>, cx: &mut App) {
    let main = cx.global::<MainWindow>();
    if main.opening {
        return;
    }
    if let Some(handle) = main.handle
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }

    let (width, height) = if session.read(cx).full { FULL } else { BEDSIDE };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        )),
        titlebar: Some(TitlebarOptions {
            title: Some("Rainbow Noise".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.global_mut::<MainWindow>().opening = true;
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        let closing = session.clone();
        window.on_window_should_close(cx, move |_, cx| {
            closing.update(cx, |session, _| session.save());
            true
        });
        cx.new(|cx| Panel::new(session, window, cx))
    });
    cx.spawn(async move |cx| {
        let result = opened.await;
        cx.update(|cx| {
            let main = cx.global_mut::<MainWindow>();
            main.opening = false;
            match result {
                Ok((handle, _)) => main.handle = Some(handle),
                Err(error) => eprintln!("could not open the window: {error}"),
            }
        });
    })
    .detach();
}

fn quit(session: &Entity<Session>, cx: &mut App) {
    session.update(cx, |session, _| {
        session.save();
        session.stop("quit");
    });
    eventlog::write(&format!("quit; {}", eventlog::usage()));
    cx.quit();
}

fn main() {
    // Carry on without the single-copy check if Windows refuses it.
    let instance = match instance::claim("RainbowNoise") {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => return,
        Err(error) => {
            eprintln!("could not check for another copy: {error}");
            None
        }
    };

    if let Some(path) = eventlog::default_path() {
        eventlog::open(path);
    }
    eventlog::write(concat!(
        "Rainbow Noise ",
        env!("CARGO_PKG_VERSION"),
        " opened"
    ));
    let report_panic = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        eventlog::write(&format!("crashed: {panic}"));
        report_panic(panic);
    }));

    let (commands, received) = async_channel::unbounded();
    if let Some(instance) = instance {
        let commands = commands.clone();
        std::thread::spawn(move || {
            while instance.wait_for_show(None) {
                let _ = commands.try_send(Command::Show);
            }
        });
    }

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            let fonts = FONTS.map(Cow::Borrowed).to_vec();
            if let Err(error) = cx.text_system().add_fonts(fonts) {
                eventlog::write(&format!("could not load the fonts: {error}"));
            }
            cx.set_global(MainWindow::default());
            let session = cx.new(|_| Session::new());

            match Media::new(commands.clone()) {
                Ok(mut media) => cx
                    .observe(&session, move |session, cx| {
                        let session = session.read(cx);
                        let controls = session.player.controls();
                        let title = present::media_title(&controls, &session.presets);
                        media.show(session.player.state(), title);
                    })
                    .detach(),
                Err(error) => eprintln!("could not set up the media keys: {error}"),
            }

            let sleeping = session.clone();
            cx.on_system_sleep(move |cx| {
                sleeping.update(cx, |session, cx| {
                    session.pause("the PC is going to sleep");
                    cx.notify();
                });
            })
            .detach();
            // Listening for wake is what registers with Windows for both.
            cx.on_system_wake(|_| eventlog::write("the PC woke"))
                .detach();

            let tray = Tray::new(commands)
                .inspect_err(|error| eprintln!("could not create the tray icon: {error}"))
                .ok();
            let has_tray = tray.is_some();
            if let Some(tray) = tray {
                cx.observe(&session, move |session, cx| {
                    tray.show_state(session.read(cx).player.state());
                })
                .detach();
            }

            // Without a tray icon there would be no way back, so closing quits.
            let closed = session.clone();
            cx.on_window_closed(move |cx, _| {
                let state = closed.read(cx).player.state();
                if !has_tray || !present::keeps_running_when_closed(state) {
                    quit(&closed, cx);
                }
            })
            .detach();

            let commanded = session.clone();
            cx.spawn(async move |cx| {
                while let Ok(command) = received.recv().await {
                    cx.update(|cx| match command {
                        Command::Show => show_window(commanded.clone(), cx),
                        Command::PauseOrResume => commanded.update(cx, |session, cx| {
                            session.pause_or_resume();
                            cx.notify();
                        }),
                        Command::Pause => commanded.update(cx, |session, cx| {
                            session.pause("media key");
                            cx.notify();
                        }),
                        Command::Stop => commanded.update(cx, |session, cx| {
                            session.stop("media key");
                            cx.notify();
                        }),
                        Command::Quit => quit(&commanded, cx),
                    });
                }
            })
            .detach();

            let ticking = session.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    cx.update(|cx| {
                        ticking.update(cx, |session, cx| {
                            if session.tick() {
                                cx.notify();
                            }
                        });
                    });
                }
            })
            .detach();

            show_window(session, cx);
        });
}
