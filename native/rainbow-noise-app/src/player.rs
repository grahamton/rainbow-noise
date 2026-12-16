//! Transport over the default output device. The device is held only while
//! playing, so a paused or stopped app lets the PC sleep.

use crate::health::{Health, Report};
use crate::render::{Renderer, Shared};
use crate::timer::SleepTimer;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, DeviceId, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use noise_dsp::Controls;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest wait for a fade-out before giving up on a stalled device.
const FADE_TIMEOUT: Duration = Duration::from_millis(500);
/// How far past the sleep deadline to wait for the audio countdown before
/// ending the session anyway, in case the device has stalled.
const TIMER_GRACE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Stopped,
    Playing,
    /// Only an explicit `start` resumes.
    Paused,
}

struct Output {
    _stream: Stream,
    shared: Arc<Shared>,
    failed: Arc<AtomicBool>,
    device: DeviceId,
    health: Arc<Health>,
    rate: u32,
    started: Instant,
    /// What the device said when it failed.
    failure: Arc<Mutex<Option<String>>>,
}

#[derive(Default)]
pub struct Player {
    controls: Controls,
    meter_hidden: bool,
    state: State,
    output: Option<Output>,
    timer: SleepTimer,
    /// Set when the sleep timer ends a session, until `poll` reports it.
    timer_done: bool,
}

impl Player {
    pub fn new(controls: Controls) -> Self {
        Self {
            controls,
            meter_hidden: false,
            state: State::Stopped,
            output: None,
            timer: SleepTimer::default(),
            timer_done: false,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn controls(&self) -> Controls {
        self.controls
    }

    pub fn set_controls(&mut self, controls: Controls) {
        self.controls = controls;
        if let Some(output) = &self.output {
            output.shared.set_controls(controls);
        }
    }

    pub fn set_meter_enabled(&mut self, enabled: bool) {
        self.meter_hidden = !enabled;
        if let Some(output) = &self.output {
            output.shared.set_meter_enabled(enabled);
        }
    }

    /// Latest RMS level, or zero when not playing.
    pub fn level(&self) -> f32 {
        self.output.as_ref().map_or(0.0, |o| o.shared.level())
    }

    /// True if the device stopped working. Call `pause` and let the user resume.
    pub fn failed(&self) -> bool {
        self.output.as_ref().is_some_and(|o| o.failed.load(Relaxed))
    }

    /// How the current stream has been doing, or `None` when there is none.
    pub fn report(&self) -> Option<Report> {
        self.output
            .as_ref()
            .map(|o| o.health.report(o.rate, o.started.elapsed()))
    }

    /// The device's own account of why it failed.
    pub fn failure(&self) -> Option<String> {
        self.output.as_ref()?.failure.lock().ok()?.clone()
    }

    /// True if the default output is no longer the one being played to. Call
    /// `pause`, so that the noise never moves to other speakers by itself.
    /// A failed query is not a change: the next one will tell, and a device
    /// that has gone also makes `failed` true.
    pub fn default_changed(&self) -> bool {
        self.output
            .as_ref()
            .is_some_and(|o| moved(default_output_id().as_ref(), &o.device))
    }

    /// The selected sleep timer length, zero when off.
    pub fn timer_length(&self) -> Duration {
        self.timer.length()
    }

    /// Time left, or `None` when no countdown is under way.
    pub fn timer_remaining(&self) -> Option<Duration> {
        self.timer.remaining(Instant::now())
    }

    /// Selects a sleep timer length; zero turns it off.
    pub fn set_timer(&mut self, length: Duration) {
        let now = Instant::now();
        self.timer.set(length, now, self.state != State::Stopped);
        if let Some(output) = &self.output {
            output.shared.arm_timer(self.timer.remaining(now));
        }
    }

    /// Call regularly. Releases the device when the sleep timer ends, and
    /// returns true once for each time it does.
    pub fn poll(&mut self) -> bool {
        let finished = self.state == State::Playing
            && (self
                .output
                .as_ref()
                .is_some_and(|o| o.shared.timer_expired())
                || self.timer.overdue(Instant::now(), TIMER_GRACE));
        if finished {
            self.finish_timer();
        }
        std::mem::take(&mut self.timer_done)
    }

    fn finish_timer(&mut self) {
        self.stop();
        self.timer_done = true;
    }

    /// Starts or resumes, fading in from silence. If the sleep timer ran out
    /// while paused, this stops the session instead.
    pub fn start(&mut self) -> Result<(), cpal::Error> {
        if self.state == State::Playing {
            return Ok(());
        }
        let now = Instant::now();
        if self.timer.overdue(now, Duration::ZERO) {
            self.finish_timer();
            return Ok(());
        }
        let mut timer = self.timer;
        timer.start(now);
        let shared = Arc::new(Shared::new(self.controls));
        shared.set_meter_enabled(!self.meter_hidden);
        shared.arm_timer(timer.remaining(now));
        self.output = Some(open(shared)?);
        self.timer = timer;
        self.state = State::Playing;
        Ok(())
    }

    /// Fades out and releases the device. Blocks for about 200 ms.
    pub fn pause(&mut self) {
        if self.state == State::Playing {
            self.release();
            self.state = State::Paused;
        }
    }

    /// Like `pause`, but returns to the stopped state.
    pub fn stop(&mut self) {
        self.release();
        self.state = State::Stopped;
        self.timer.clear();
    }

    fn release(&mut self) {
        let Some(output) = self.output.take() else {
            return;
        };
        output.shared.fade_out();
        let deadline = Instant::now() + FADE_TIMEOUT;
        while !output.shared.drained() && !output.failed.load(Relaxed) && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.release();
    }
}

/// True only if Windows named a default output, and it is a different one.
fn moved<T: PartialEq>(default: Option<&T>, playing: &T) -> bool {
    default.is_some_and(|default| default != playing)
}

/// The current default device, addressed by its id. cpal's "default device"
/// handle would follow a change of default on its own, which could move
/// playback from headphones to loud speakers.
///
/// This asks Windows directly. cpal's `Device::id` never frees the string
/// that Windows hands back, so asking it five times a second all night used
/// about 2.5 MB an hour.
fn default_output_id() -> Option<DeviceId> {
    use windows::Win32::Media::Audio::{
        IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    };

    thread_local! {
        // Windows wants COM started on each thread that uses it. If something
        // else started it first in another mode, this does nothing and COM works.
        static COM: () = {
            // SAFETY: a plain call, repeated on a thread, which Windows allows.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        };
    }
    COM.with(|()| ());

    // SAFETY: each call is made with valid arguments, and the string that
    // `GetId` returns is read once, then freed as Windows requires.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let id = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const _));
        Some(DeviceId::new(cpal::HostId::Wasapi, text?))
    }
}

fn current_output_device() -> Result<Device, cpal::Error> {
    let host = cpal::default_host();
    let missing = || cpal::Error::new(ErrorKind::DeviceNotAvailable);
    let id = host.default_output_device().ok_or_else(missing)?.id()?;
    host.device_by_id(&id).ok_or_else(missing)
}

fn open(shared: Arc<Shared>) -> Result<Output, cpal::Error> {
    let device = current_output_device()?;
    let id = device.id()?;
    let supported = device.default_output_config()?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let failed = Arc::new(AtomicBool::new(false));
    let rate = config.sample_rate;
    let renderer = Renderer::new(rate, random_seed(), shared.clone());
    let health = Arc::new(Health::default());
    let failure = Arc::new(Mutex::new(None));
    let monitor = Monitor {
        health: health.clone(),
        rate,
        failed: failed.clone(),
        failure: failure.clone(),
    };

    let build = match format {
        SampleFormat::F32 => build::<f32>,
        SampleFormat::F64 => build::<f64>,
        SampleFormat::I16 => build::<i16>,
        SampleFormat::I24 => build::<cpal::I24>,
        SampleFormat::I32 => build::<i32>,
        SampleFormat::U8 => build::<u8>,
        SampleFormat::U16 => build::<u16>,
        _ => return Err(cpal::Error::new(ErrorKind::UnsupportedConfig)),
    };
    let stream = build(&device, config, renderer, monitor)?;
    stream.play()?;

    Ok(Output {
        _stream: stream,
        shared,
        failed,
        device: id,
        health,
        rate,
        started: Instant::now(),
        failure,
    })
}

/// What the stream's callbacks report back.
struct Monitor {
    health: Arc<Health>,
    rate: u32,
    failed: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
}

fn build<T>(
    device: &Device,
    config: StreamConfig,
    mut renderer: Renderer,
    monitor: Monitor,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    let Monitor {
        health,
        rate,
        failed,
        failure,
    } = monitor;
    let glitches = health.clone();
    let mut last = None;
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            let now = Instant::now();
            let gap = last.replace(now).map(|then| now - then);
            renderer.fill(data, channels);
            health.buffer((data.len() / channels) as u64, gap, rate);
        },
        move |error| match error.kind() {
            // Glitches and scheduling notices leave the stream running.
            ErrorKind::Xrun => glitches.glitch(),
            ErrorKind::RealtimeDenied => eprintln!("audio: {error}"),
            _ => {
                eprintln!("audio stream failed: {error}");
                if let Ok(mut failure) = failure.lock() {
                    *failure = Some(error.to_string());
                }
                failed.store(true, Relaxed);
            }
        },
        None,
    )
}

fn random_seed() -> u32 {
    // `RandomState` is seeded from the operating system.
    RandomState::new().hash_one(Instant::now()) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    /// Memory this process has committed, in bytes.
    fn committed() -> usize {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        // SAFETY: the pseudo-handle is always valid, and the pointer is to a
        // structure of the size given.
        unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut counters,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            );
        }
        counters.PagefileUsage
    }

    #[test]
    fn a_failed_query_is_not_a_change() {
        assert!(!moved(None, &1));
        assert!(!moved(Some(&1), &1));
        assert!(moved(Some(&2), &1));
    }

    /// The id must match the one cpal gives, or the app would think the default
    /// device had changed and pause.
    #[test]
    fn the_default_output_id_matches_cpals() {
        let cpals = cpal::default_host()
            .default_output_device()
            .and_then(|device| device.id().ok());
        if cpals.is_none() {
            return; // no audio output on this machine
        }
        assert_eq!(default_output_id(), cpals);
    }

    /// The app asks five times a second while playing, all night. The old way
    /// lost about 140 bytes a call.
    #[test]
    fn asking_for_the_default_output_does_not_leak() {
        let Some(first) = default_output_id() else {
            return; // no audio output on this machine
        };
        for _ in 0..1_000 {
            default_output_id();
        }
        let before = committed();
        for _ in 0..20_000 {
            assert_eq!(default_output_id().as_ref(), Some(&first));
        }
        let grew = committed().saturating_sub(before);
        assert!(grew < 1_500_000, "grew by {grew} bytes in 20,000 calls");
    }
}
