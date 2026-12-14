//! The Rainbow Noise app. Playback lives in `Session`, outside the view, so
//! that it carries on in the tray when the window is closed.

// No console window behind release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, Selectable, Theme, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use media::Media;
use noise_dsp::Controls;
use rainbow_noise_app::eventlog;
use rainbow_noise_app::instance;
use rainbow_noise_app::player::{Player, State};
use rainbow_noise_app::present;
use rainbow_noise_app::settings::{self, Preset, Settings};
use rainbow_noise_app::timer::TIMER_MINUTES;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tray::{Command, Tray};

mod media;
mod tray;

const ABOUT: &str = "I got tired of hearing the same loop while trying to fall asleep. \
The eight-hour tracks I found often sounded thin on my phone, too. So I built Rainbow Noise \
to make its own sound as it plays. I’d love to turn it into a box you can plug in someday. \
For now, I use it to focus or sleep. Hope you enjoy it too.";

/// Slider positions: the four channels in `present::CHANNELS` order, then these.
const VOLUME: usize = 4;
const WARMTH: usize = 5;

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
    timer_done: bool,
    error: Option<String>,
    presets: Vec<Preset>,
    /// Where settings are saved, unless the file there must be left alone.
    path: Option<PathBuf>,
    /// When the controls last changed, if not yet saved.
    changed: Option<Instant>,
    save_failed: bool,
    next_beat: Instant,
    last_tick: Instant,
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
            timer_done: false,
            error: None,
            presets: saved.presets,
            path: path.filter(|_| writable),
            changed: None,
            save_failed: !writable,
            next_beat: Instant::now(),
            last_tick: Instant::now(),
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
        due || self.player.timer_remaining().is_some()
    }
}

struct Panel {
    session: Entity<Session>,
    sliders: [Entity<SliderState>; 6],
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
        subscriptions.push(cx.observe(&session, |_, _, cx| cx.notify()));
        // Follow the Windows light or dark setting, now and when it changes.
        Theme::sync_system_appearance(Some(window), cx);
        subscriptions.push(cx.observe_window_appearance(window, |_, window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
        }));

        Self {
            session,
            sliders,
            _subscriptions: subscriptions,
        }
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
            .child(h_flex().justify_between().child("Presets").child(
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

    fn channel_strip(&self, channel: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let name = present::CHANNELS[channel];
        let controls = self.session.read(cx).player.controls();
        v_flex()
            .items_center()
            .gap_2()
            .w(px(76.))
            .child(name)
            // The slider takes its height from a row: in a column it collapses.
            .child(
                h_flex().h(px(170.)).justify_center().child(
                    Slider::new(&self.sliders[channel])
                        .vertical()
                        .accessibility_label(format!("{name} noise level"))
                        .h_full(),
                ),
            )
            .child(format!(
                "{}%",
                present::percent(present::channel(&controls, channel))
            ))
            .child(
                Button::new(("solo", channel))
                    .label("Solo")
                    .selected(present::is_solo(&controls, channel))
                    .when(present::is_solo(&controls, channel), |b| b.primary())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.solo(channel, window, cx);
                    })),
            )
    }

    fn level_row(&self, label: &'static str, slider: usize, cx: &App) -> impl IntoElement {
        let value = present::percent(self.session.read(cx).value(slider));
        h_flex()
            .w_full()
            .gap_3()
            .child(div().w(px(64.)).child(label))
            .child(
                div().flex_1().child(
                    Slider::new(&self.sliders[slider])
                        .accessibility_label(label)
                        .w_full(),
                ),
            )
            .child(div().w(px(40.)).text_right().child(format!("{value}%")))
    }

    fn timer_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let player = &self.session.read(cx).player;
        let selected = player.timer_length().as_secs() / 60;
        let countdown = present::countdown(player.timer_remaining());
        let session = self.session.clone();

        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .child("Sleep timer")
                    .child(countdown),
            )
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
                            .when(minutes == selected, |b| b.primary())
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
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let state = session.player.state();
        let controls = session.player.controls();
        let status = match &session.error {
            Some(_) => "AUDIO ERROR · RETRY",
            None if session.save_failed => "SETTINGS NOT SAVED",
            None => present::status(state, session.player.timer_remaining(), session.timer_done),
        };
        let hint = state == State::Playing && present::is_silent_mix(&controls);
        let muted = cx.theme().muted_foreground;

        let strips: Vec<_> = (0..present::CHANNELS.len())
            .map(|channel| self.channel_strip(channel, cx).into_any_element())
            .collect();

        let content = v_flex()
            .w_full()
            .items_center()
            .gap_4()
            .p_5()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(div().text_xl().child("Rainbow Noise"))
                    .child(Button::new("about").label("About").ghost().on_click(
                        |_, window, cx| {
                            window.open_dialog(cx, |dialog, _, _| {
                                dialog.title("About Rainbow Noise").child(ABOUT)
                            });
                        },
                    )),
            )
            .child(h_flex().w_full().justify_between().children(strips))
            .child(div().h(px(20.)).text_color(muted).child(if hint {
                "Raise a noise fader to hear playback"
            } else {
                ""
            }))
            .child(self.level_row("Volume", VOLUME, cx))
            .child(self.level_row("Warmth", WARMTH, cx))
            .child(self.presets_section(cx))
            .child(self.timer_row(cx))
            .child(
                Button::new("power")
                    .label(present::power_label(state))
                    .primary()
                    .w_full()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.session.update(cx, |session, cx| {
                            session.power();
                            cx.notify();
                        });
                    })),
            )
            .child(div().text_color(muted).child(status));

        div()
            .id("panel")
            .size_full()
            .overflow_y_scroll()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(content)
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

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(420.), px(760.)), cx)),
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
