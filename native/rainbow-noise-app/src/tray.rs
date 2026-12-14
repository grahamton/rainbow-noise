//! The notification-area icon and its menu.

use async_channel::Sender;
use rainbow_noise_app::player::State;
use rainbow_noise_app::present;
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Show,
    PauseOrResume,
    /// From the media keys, which never start or resume.
    Pause,
    Stop,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    toggle: MenuItem,
}

impl Tray {
    /// Must be called on the thread that pumps the Win32 message loop.
    pub fn new(commands: Sender<Command>) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let toggle = MenuItem::with_id("toggle", "Pause", false, None);
        menu.append(&MenuItem::with_id("show", "Show", true, None))?;
        menu.append(&toggle)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&MenuItem::with_id("quit", "Quit", true, None))?;

        let from_menu = commands.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let command = match event.id.0.as_str() {
                "show" => Command::Show,
                "toggle" => Command::PauseOrResume,
                "quit" => Command::Quit,
                _ => return,
            };
            let _ = from_menu.try_send(command);
        })));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = commands.try_send(Command::Show);
            }
        }));

        let icon = image::load_from_memory(include_bytes!("../../../icon-192.png"))?
            .resize(32, 32, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
        let (width, height) = icon.dimensions();
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Rainbow Noise")
            .with_icon(Icon::from_rgba(icon.into_raw(), width, height)?)
            .build()?;

        Ok(Self {
            _icon: icon,
            toggle,
        })
    }

    pub fn show_state(&self, state: State) {
        let (label, enabled) = present::tray_toggle(state);
        self.toggle.set_text(label);
        self.toggle.set_enabled(enabled);
    }
}
