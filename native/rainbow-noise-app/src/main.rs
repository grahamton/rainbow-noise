//! The Rainbow Noise window. Playback lives in `Session`, outside the view, so
//! that it can outlive the window once there is a tray icon (NOISE-9).

// No console window behind release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, Selectable, Theme, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rainbow_noise_app::player::{Player, State};
use rainbow_noise_app::present;
use rainbow_noise_app::timer::TIMER_MINUTES;
use std::time::Duration;

const ABOUT: &str = "I got tired of hearing the same loop while trying to fall asleep. \
The eight-hour tracks I found often sounded thin on my phone, too. So I built Rainbow Noise \
to make its own sound as it plays. I’d love to turn it into a box you can plug in someday. \
For now, I use it to focus or sleep. Hope you enjoy it too.";

/// Slider positions: the four channels in `present::CHANNELS` order, then these.
const VOLUME: usize = 4;
const WARMTH: usize = 5;

struct Session {
    player: Player,
    timer_done: bool,
    error: Option<String>,
}

impl Session {
    fn new() -> Self {
        let mut player = Player::default();
        // The window has no level meter yet.
        player.set_meter_enabled(false);
        Self {
            player,
            timer_done: false,
            error: None,
        }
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
        self.player.set_controls(controls);
    }

    fn power(&mut self) {
        if self.player.state() == State::Playing {
            self.player.stop();
            return;
        }
        self.error = None;
        self.timer_done = false;
        if let Err(error) = self.player.start() {
            eprintln!("could not start audio: {error}");
            self.error = Some(error.to_string());
        }
    }

    /// Returns true if something the window shows may have changed.
    fn tick(&mut self) -> bool {
        if self.player.failed() {
            // Never carry on to another device by itself.
            self.player.pause();
            return true;
        }
        if self.player.poll() {
            self.timer_done = true;
            return true;
        }
        self.player.timer_remaining().is_some()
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
            session.player.set_controls(controls);
            cx.notify();
        });
        for (i, slider) in self
            .sliders
            .iter()
            .enumerate()
            .take(present::CHANNELS.len())
        {
            let value = present::percent(self.session.read(cx).value(i)) as f32;
            slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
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
                h_flex().h(px(200.)).justify_center().child(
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
            None => present::status(state, session.player.timer_remaining(), session.timer_done),
        };
        let hint = state == State::Playing && present::is_silent_mix(&controls);
        let muted = cx.theme().muted_foreground;

        let strips: Vec<_> = (0..present::CHANNELS.len())
            .map(|channel| self.channel_strip(channel, cx).into_any_element())
            .collect();

        v_flex()
            .size_full()
            .items_center()
            .gap_4()
            .p_5()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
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
            .child(div().text_color(muted).child(status))
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let session = cx.new(|_| Session::new());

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

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(420.), px(700.)), cx)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Rainbow Noise".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                // Fade out before the process ends with the window.
                let closing = session.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    closing.update(cx, |session, _| session.player.stop());
                    true
                });
                cx.new(|cx| Panel::new(session, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
