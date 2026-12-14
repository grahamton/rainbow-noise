//! NOISE-4 spike (throwaway): a gpui-kit vertical slider, a knob drawn with
//! `canvas`, and a tray icon that survives closing the window.
//!
//! Run with `cargo run --example spike`. Events are logged to stdout.

use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::*;
use std::f32::consts::PI;
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// State that must outlive the window.
struct Model {
    volume: f32,
    warmth: f32,
    seconds: u64,
}

struct Panel {
    model: Entity<Model>,
    slider: Entity<SliderState>,
    /// Pointer y and knob value when the drag began.
    drag: Option<(Pixels, f32)>,
    _subscriptions: Vec<Subscription>,
}

impl Panel {
    fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let volume = model.read(cx).volume;
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(volume)
        });
        let subscriptions = vec![
            cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let value = value.end();
                this.model.update(cx, |model, cx| {
                    model.volume = value;
                    cx.notify();
                });
                if matches!(event, SliderEvent::Release(_)) {
                    println!("slider released at {value}");
                }
            }),
            cx.observe(&model, |_, _, cx| cx.notify()),
        ];
        Self {
            model,
            slider,
            drag: None,
            _subscriptions: subscriptions,
        }
    }

    fn set_warmth(&mut self, value: f32, cx: &mut Context<Self>) {
        let value = value.clamp(0., 100.).round();
        self.model.update(cx, |model, cx| {
            if model.warmth != value {
                model.warmth = value;
                println!("knob at {value}");
                cx.notify();
            }
        });
    }

    fn knob(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.model.read(cx).warmth;
        let track = cx.theme().border;
        let accent = cx.theme().primary;
        let face = cx.theme().secondary;
        let entity = cx.entity();

        div()
            .id("knob")
            .size(px(120.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag = Some((event.position.y, this.model.read(cx).warmth));
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(px(20.)).y;
                let step = if delta > px(0.) { 3. } else { -3. };
                let value = this.model.read(cx).warmth;
                this.set_warmth(value + step, cx);
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        draw_knob(bounds, value, track, accent, face, window);

                        // Window-level listeners keep the drag alive outside the knob.
                        let moved = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            moved.update(cx, |this, cx| {
                                let Some((start_y, start)) = this.drag else {
                                    return;
                                };
                                if event.pressed_button != Some(MouseButton::Left) {
                                    this.drag = None;
                                    return;
                                }
                                // 140 px of travel covers the full range, as on the web.
                                let travel = f32::from(start_y - event.position.y);
                                this.set_warmth(start + travel / 140. * 100., cx);
                            });
                        });
                        let released = entity.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                released.update(cx, |this, _| this.drag = None);
                            }
                        });
                    },
                )
                .size_full(),
            )
    }
}

fn draw_knob(
    bounds: Bounds<Pixels>,
    value: f32,
    track: Hsla,
    accent: Hsla,
    face: Hsla,
    window: &mut Window,
) {
    let center = bounds.center();
    let radius = f32::from(bounds.size.width) / 2. - 6.;
    // Degrees clockwise from twelve o'clock, sweeping -135..135.
    let at = |degrees: f32, r: f32| {
        let angle = degrees * PI / 180.;
        point(
            center.x + px(r * angle.sin()),
            center.y - px(r * angle.cos()),
        )
    };
    let mut arc = |from: f32, to: f32, color: Hsla| {
        let mut path = PathBuilder::stroke(px(5.));
        path.move_to(at(from, radius));
        path.arc_to(
            point(px(radius), px(radius)),
            px(0.),
            to - from > 180.,
            true,
            at(to, radius),
        );
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };

    let angle = -135. + value / 100. * 270.;
    arc(-135., 135., track);
    if value > 0. {
        arc(-135., angle, accent);
    }

    let dial = radius - 14.;
    window.paint_quad(
        fill(
            Bounds::centered_at(center, size(px(dial * 2.), px(dial * 2.))),
            face,
        )
        .corner_radii(px(dial)),
    );
    let mut pointer = PathBuilder::stroke(px(4.));
    pointer.move_to(at(angle, dial * 0.35));
    pointer.line_to(at(angle, dial * 0.9));
    if let Ok(path) = pointer.build() {
        window.paint_path(path, accent);
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let (volume, warmth, seconds) = (model.volume, model.warmth, model.seconds);
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Slider::new(&self.slider).vertical().h(px(200.)))
            .child(format!("Volume {volume}%"))
            .child(self.knob(cx))
            .child(format!("Warmth {warmth}%"))
            .child(format!("Running {seconds} s"))
    }
}

/// The single window, if one is open.
#[derive(Default)]
struct MainWindow(Option<AnyWindowHandle>);
impl Global for MainWindow {}

fn show_window(model: Entity<Model>, cx: &mut App) {
    if let Some(handle) = cx.global::<MainWindow>().0
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        println!("window activated");
        return;
    }

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(320.), px(520.)), cx)),
        titlebar: Some(TitlebarOptions {
            title: Some("Rainbow Noise spike".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let opened =
        gpui_kit::open_window(options, cx, move |_, cx| cx.new(|cx| Panel::new(model, cx)));
    cx.spawn(async move |cx| {
        let (handle, _) = opened.await?;
        cx.update(|cx| cx.set_global(MainWindow(Some(handle))));
        println!("window opened");
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

/// Must run on the thread that pumps the Win32 message loop (GPUI's main thread).
fn create_tray() -> anyhow::Result<TrayIcon> {
    let menu = Menu::new();
    menu.append(&MenuItem::with_id("show", "Show", true, None))?;
    menu.append(&MenuItem::with_id("quit", "Quit", true, None))?;

    // A filled disc, so the spike needs no image file.
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32i32 {
        for x in 0..32i32 {
            let inside = (x * 2 - 31).pow(2) + (y * 2 - 31).pow(2) <= 31 * 31;
            pixels.extend_from_slice(&[230, 120, 170, if inside { 255 } else { 0 }]);
        }
    }

    Ok(TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Rainbow Noise spike")
        .with_icon(Icon::from_rgba(pixels, 32, 32)?)
        .build()?)
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx| {
            gpui_kit::init(cx);
            cx.set_global(MainWindow::default());
            let model = cx.new(|_| Model {
                volume: 35.,
                warmth: 0.,
                seconds: 0,
            });

            cx.on_window_closed(|_, _| println!("window closed, app still running"))
                .detach();

            let (sender, receiver) = async_channel::unbounded::<String>();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
                let _ = sender.try_send(event.id.0.clone());
            })));
            let tray = create_tray().expect("tray icon");
            println!("tray icon created");

            let shown = model.clone();
            cx.spawn(async move |cx| {
                // Owning the icon here keeps it alive for the life of the app.
                let _tray = tray;
                while let Ok(id) = receiver.recv().await {
                    println!("tray menu: {id}");
                    cx.update(|cx| match id.as_str() {
                        "show" => show_window(shown.clone(), cx),
                        "quit" => cx.quit(),
                        _ => {}
                    });
                }
            })
            .detach();

            let ticking = model.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    cx.update(|cx| {
                        ticking.update(cx, |model, cx| {
                            model.seconds += 1;
                            cx.notify();
                        })
                    });
                }
            })
            .detach();

            show_window(model, cx);
        });
}
