//! Transport over the default output device. The device is held only while
//! playing, so a paused or stopped app lets the PC sleep.

use crate::render::{Renderer, Shared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use noise_dsp::Controls;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Longest wait for a fade-out before giving up on a stalled device.
const FADE_TIMEOUT: Duration = Duration::from_millis(500);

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
}

#[derive(Default)]
pub struct Player {
    controls: Controls,
    meter_hidden: bool,
    state: State,
    output: Option<Output>,
}

impl Player {
    pub fn new(controls: Controls) -> Self {
        Self {
            controls,
            meter_hidden: false,
            state: State::Stopped,
            output: None,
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

    /// Starts or resumes, fading in from silence.
    pub fn start(&mut self) -> Result<(), cpal::Error> {
        if self.state == State::Playing {
            return Ok(());
        }
        let shared = Arc::new(Shared::new(self.controls));
        shared.set_meter_enabled(!self.meter_hidden);
        self.output = Some(open(shared)?);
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

/// The current default device, addressed by its id. cpal's "default device"
/// handle would follow a change of default on its own, which could move
/// playback from headphones to loud speakers.
fn current_output_device() -> Result<Device, cpal::Error> {
    let host = cpal::default_host();
    let missing = || cpal::Error::new(ErrorKind::DeviceNotAvailable);
    let id = host.default_output_device().ok_or_else(missing)?.id()?;
    host.device_by_id(&id).ok_or_else(missing)
}

fn open(shared: Arc<Shared>) -> Result<Output, cpal::Error> {
    let device = current_output_device()?;
    let supported = device.default_output_config()?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let failed = Arc::new(AtomicBool::new(false));
    let renderer = Renderer::new(config.sample_rate, random_seed(), shared.clone());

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
    let stream = build(&device, config, renderer, failed.clone())?;
    stream.play()?;

    Ok(Output {
        _stream: stream,
        shared,
        failed,
    })
}

fn build<T>(
    device: &Device,
    config: StreamConfig,
    mut renderer: Renderer,
    failed: Arc<AtomicBool>,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    device.build_output_stream(
        config,
        move |data: &mut [T], _| renderer.fill(data, channels),
        move |error| match error.kind() {
            // Glitches and scheduling notices leave the stream running.
            ErrorKind::Xrun | ErrorKind::RealtimeDenied => eprintln!("audio: {error}"),
            _ => {
                eprintln!("audio stream failed: {error}");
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
