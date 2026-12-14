//! Windows System Media Transport Controls: the media keys and the media
//! flyout. Pause and Stop work; Play is ignored, so that a stray key press
//! never starts noise.

use crate::tray::Command;
use async_channel::Sender;
use rainbow_noise_app::player::State;
use std::ptr::null_mut;
use windows::Foundation::TypedEventHandler;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton as Key,
    SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, factory};
use windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW;

pub struct Media {
    controls: SystemMediaTransportControls,
    shown: Option<(State, String)>,
}

impl Media {
    /// Must be called on the thread that pumps the Win32 message loop.
    pub fn new(commands: Sender<Command>) -> windows::core::Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: the window belongs to this thread and is never destroyed.
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(hidden_window()?)? };

        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.ButtonPressed(&TypedEventHandler::new(
            move |_, pressed: windows::core::Ref<Pressed>| {
                if let Some(pressed) = pressed.as_ref() {
                    let command = match pressed.Button()? {
                        Key::Pause => Some(Command::Pause),
                        Key::Stop => Some(Command::Stop),
                        _ => None,
                    };
                    if let Some(command) = command {
                        let _ = commands.try_send(command);
                    }
                }
                Ok(())
            },
        ))?;

        Ok(Self {
            controls,
            shown: None,
        })
    }

    pub fn show(&mut self, state: State, title: String) {
        let next = Some((state, title));
        if self.shown == next {
            return;
        }
        if let Some((state, title)) = &next
            && let Err(error) = self.publish(*state, title)
        {
            eprintln!("could not update the media controls: {error}");
        }
        self.shown = next;
    }

    fn publish(&self, state: State, title: &str) -> windows::core::Result<()> {
        let status = match state {
            State::Playing => MediaPlaybackStatus::Playing,
            State::Paused => MediaPlaybackStatus::Paused,
            State::Stopped => MediaPlaybackStatus::Closed,
        };
        // Stopped, the app gives up the media keys.
        self.controls.SetIsEnabled(state != State::Stopped)?;
        self.controls.SetPlaybackStatus(status)?;
        let display = self.controls.DisplayUpdater()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(title))?;
        music.SetArtist(&HSTRING::from("Rainbow Noise"))?;
        display.Update()
    }
}

/// The media controls belong to a window, and ours must outlast the visible
/// one, which closes to the tray.
fn hidden_window() -> windows::core::Result<HWND> {
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (class, name) = (wide("STATIC"), wide("Rainbow Noise media controls"));
    // SAFETY: a system window class and null-terminated names. It is never shown.
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        )
    };
    if window.is_null() {
        return Err(windows::core::Error::from_thread());
    }
    Ok(HWND(window))
}
