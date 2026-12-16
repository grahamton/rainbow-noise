//! What runs inside the audio callback: the noise engine, sleep timer,
//! transport fades and meter levels. It never allocates, locks or does I/O, and needs no device,
//! so it is tested directly.

use noise_dsp::{Controls, Noise};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

pub const FADE_IN_SECONDS: f64 = 5.0;
pub const FADE_OUT_SECONDS: f64 = 0.08;
pub const TIMER_FADE_SECONDS: f64 = 30.0;
/// Silence written after a fade-out before the stream may be dropped, so the
/// tail already queued in the device is heard in full.
const DRAIN_SECONDS: f64 = 0.1;
const METER_HZ: u32 = 20;
const BLOCK: usize = 256;

/// Values shared between the control thread and the audio callback.
pub struct Shared {
    /// white, pink, brown, green, warmth, volume as `f64` bits.
    controls: [AtomicU64; 6],
    /// RMS of the latest meter window as `f32` bits.
    level: AtomicU32,
    meter_enabled: AtomicBool,
    fading_out: AtomicBool,
    drained: AtomicBool,
    /// Timer request: a generation in the high half, milliseconds in the low
    /// half, zero milliseconds meaning off.
    timer: AtomicU64,
    timer_expired: AtomicBool,
}

impl Shared {
    pub fn new(controls: Controls) -> Self {
        let shared = Self {
            controls: Default::default(),
            level: AtomicU32::new(0),
            meter_enabled: AtomicBool::new(true),
            fading_out: AtomicBool::new(false),
            drained: AtomicBool::new(false),
            timer: AtomicU64::new(0),
            timer_expired: AtomicBool::new(false),
        };
        shared.set_controls(controls);
        shared
    }

    pub fn set_controls(&self, c: Controls) {
        let values = [c.white, c.pink, c.brown, c.green, c.warmth, c.volume];
        for (slot, value) in self.controls.iter().zip(values) {
            slot.store(value.to_bits(), Relaxed);
        }
    }

    fn controls(&self) -> Controls {
        let [white, pink, brown, green, warmth, volume] =
            std::array::from_fn(|i| f64::from_bits(self.controls[i].load(Relaxed)));
        Controls {
            white,
            pink,
            brown,
            green,
            warmth,
            volume,
        }
    }

    /// Meter level, measured before the transport fades, as on the web.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }

    /// Turn off while the window is hidden.
    pub fn set_meter_enabled(&self, enabled: bool) {
        self.meter_enabled.store(enabled, Relaxed);
        if !enabled {
            self.level.store(0, Relaxed);
        }
    }

    pub fn fade_out(&self) {
        self.fading_out.store(true, Relaxed);
    }

    /// Restarts the countdown with this much time left, or turns it off.
    /// Only one thread may call this.
    pub fn arm_timer(&self, remaining: Option<Duration>) {
        let millis = remaining.map_or(0, |d| d.as_millis().clamp(1, u32::MAX.into()) as u64);
        let generation = (self.timer.load(Relaxed) >> 32) + 1;
        self.timer_expired.store(false, Relaxed);
        self.timer.store((generation << 32) | millis, Relaxed);
    }

    /// True once the countdown has ended and its silence has been heard.
    pub fn timer_expired(&self) -> bool {
        self.timer_expired.load(Relaxed)
    }

    /// True once a fade-out has finished and been followed by enough silence.
    pub fn drained(&self) -> bool {
        self.drained.load(Relaxed)
    }
}

/// Renders one stream's lifetime: it starts silent, fades in, and can fade out
/// once. A new stream gets a new renderer.
pub struct Renderer {
    noise: Noise,
    shared: Arc<Shared>,
    gain: f64,
    fade_in_step: f64,
    /// Set from the gain in effect when the fade-out begins.
    fade_out_step: Option<f64>,
    fade_out_frames: f64,
    silent_frames: u64,
    drain_frames: u64,
    rate: u32,
    /// The last timer request acted on.
    timer_request: u64,
    timer_left: Option<u64>,
    timer_gain: f64,
    timer_fade_frames: f64,
    expired_frames: u64,
    meter_sum: f64,
    meter_count: u32,
    meter_window: u32,
    scratch: [f32; BLOCK],
}

impl Renderer {
    pub fn new(rate: u32, seed: u32, shared: Arc<Shared>) -> Self {
        let hz = f64::from(rate);
        Self {
            noise: Noise::new(hz, seed, shared.controls()),
            shared,
            gain: 0.0,
            fade_in_step: 1.0 / (FADE_IN_SECONDS * hz),
            fade_out_step: None,
            fade_out_frames: FADE_OUT_SECONDS * hz,
            silent_frames: 0,
            drain_frames: (DRAIN_SECONDS * hz) as u64,
            rate,
            timer_request: 0,
            timer_left: None,
            timer_gain: 1.0,
            timer_fade_frames: TIMER_FADE_SECONDS * hz,
            expired_frames: 0,
            meter_sum: 0.0,
            meter_count: 0,
            meter_window: rate / METER_HZ,
            scratch: [0.0; BLOCK],
        }
    }

    /// Fills interleaved output, copying the mono signal to every channel.
    pub fn fill<T>(&mut self, output: &mut [T], channels: usize)
    where
        T: Copy + cpal::FromSample<f32>,
    {
        if channels == 0 {
            return;
        }
        self.noise.set(self.shared.controls());
        self.read_timer();
        if self.fade_out_step.is_none() && self.shared.fading_out.load(Relaxed) {
            self.fade_out_step = Some(self.gain / self.fade_out_frames);
        }

        for block in output.chunks_mut(BLOCK * channels) {
            let frames = block.len() / channels;
            self.noise.render(&mut self.scratch[..frames]);
            self.apply_timer(frames);
            self.measure(frames);

            for (i, frame) in block.chunks_mut(channels).enumerate() {
                let sample = self.scratch[i];
                let value = T::from_sample_(sample * self.next_gain() as f32);
                frame.fill(value);
            }
        }

        if self.silent_frames >= self.drain_frames {
            self.shared.drained.store(true, Relaxed);
        }
        if self.expired_frames >= self.drain_frames {
            self.shared.timer_expired.store(true, Relaxed);
        }
    }

    fn read_timer(&mut self) {
        let request = self.shared.timer.load(Relaxed);
        if request == self.timer_request {
            return;
        }
        self.timer_request = request;
        let millis = request & u64::from(u32::MAX);
        self.timer_left = (millis > 0).then(|| millis * u64::from(self.rate) / 1000);
        self.expired_frames = 0;
    }

    /// The last 30 seconds fade linearly to silence. A change of timer part way
    /// through a fade glides to the new level instead of jumping.
    fn apply_timer(&mut self, frames: usize) {
        let max_step = 1.0 / self.fade_out_frames;
        for sample in &mut self.scratch[..frames] {
            let target = match &mut self.timer_left {
                None => 1.0,
                Some(left) => {
                    let target = (*left as f64 / self.timer_fade_frames).min(1.0);
                    *left = left.saturating_sub(1);
                    target
                }
            };
            self.timer_gain += (target - self.timer_gain).clamp(-max_step, max_step);
            *sample *= self.timer_gain as f32;
            if self.timer_left == Some(0) && self.timer_gain == 0.0 {
                self.expired_frames += 1;
            }
        }
    }

    fn next_gain(&mut self) -> f64 {
        match self.fade_out_step {
            None => self.gain = (self.gain + self.fade_in_step).min(1.0),
            Some(step) => {
                // A step of zero means the fade-out began before any sound.
                self.gain = if step > 0.0 {
                    (self.gain - step).max(0.0)
                } else {
                    0.0
                };
                // Rounding can leave a remainder far below audibility.
                if self.gain < 1e-9 {
                    self.gain = 0.0;
                    self.silent_frames += 1;
                }
            }
        }
        self.gain
    }

    fn measure(&mut self, frames: usize) {
        if !self.shared.meter_enabled.load(Relaxed) {
            self.meter_sum = 0.0;
            self.meter_count = 0;
            return;
        }
        for &sample in &self.scratch[..frames] {
            self.meter_sum += f64::from(sample) * f64::from(sample);
        }
        self.meter_count += frames as u32;
        if self.meter_count >= self.meter_window {
            let rms = (self.meter_sum / f64::from(self.meter_count)).sqrt() as f32;
            self.shared.level.store(rms.to_bits(), Relaxed);
            self.meter_sum = 0.0;
            self.meter_count = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48000;
    const SEED: u32 = 7;

    fn loud() -> Controls {
        Controls {
            volume: 1.0,
            ..Controls::default()
        }
    }

    fn setup() -> (Arc<Shared>, Renderer) {
        let shared = Arc::new(Shared::new(loud()));
        let renderer = Renderer::new(RATE, SEED, shared.clone());
        (shared, renderer)
    }

    fn mono(renderer: &mut Renderer, seconds: f64) -> Vec<f32> {
        let mut out = vec![0.0; (f64::from(RATE) * seconds) as usize];
        renderer.fill(&mut out, 1);
        out
    }

    /// The gain applied to each sample, recovered from the bare engine.
    fn gains(out: &[f32], skip: usize) -> Vec<f32> {
        let mut raw = vec![0.0; skip + out.len()];
        Noise::new(f64::from(RATE), SEED, loud()).render(&mut raw);
        out.iter()
            .zip(&raw[skip..])
            .filter(|(_, raw)| raw.abs() > 1e-3)
            .map(|(out, raw)| out / raw)
            .collect()
    }

    #[test]
    fn fades_in_over_five_seconds() {
        let (_, mut renderer) = setup();
        let out = mono(&mut renderer, 6.0);
        let at = |seconds: f64| {
            let start = (f64::from(RATE) * seconds) as usize;
            let window = gains(&out[start..start + 100], start);
            window.iter().sum::<f32>() / window.len() as f32
        };
        assert!(at(0.0) < 0.001);
        assert!((at(2.5) - 0.5).abs() < 0.001);
        assert!((at(5.5) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn fade_out_is_short_smooth_and_ends_silent() {
        let (shared, mut renderer) = setup();
        mono(&mut renderer, 6.0);
        shared.fade_out();
        let out = mono(&mut renderer, 0.3);

        let limit = (FADE_OUT_SECONDS * f64::from(RATE)) as usize;
        assert!(out[limit + 1..].iter().all(|&s| s == 0.0));
        let ramp = gains(&out[..limit - 100], 6 * RATE as usize);
        let max_step = 1.05 / limit as f32 * 4.0;
        assert!(ramp.windows(2).all(|w| w[1] <= w[0] + 1e-6));
        assert!(ramp.windows(2).all(|w| w[0] - w[1] < max_step));
        assert!(shared.drained());
    }

    #[test]
    fn fade_out_during_fade_in_starts_from_the_current_level() {
        let (shared, mut renderer) = setup();
        mono(&mut renderer, 1.0);
        shared.fade_out();
        let out = mono(&mut renderer, 0.3);
        let ramp = gains(&out[..100], RATE as usize);
        assert!((ramp[0] - 0.2).abs() < 0.001, "{}", ramp[0]);
        assert!(shared.drained());
    }

    #[test]
    fn not_drained_until_silence_has_followed_the_fade() {
        let (shared, mut renderer) = setup();
        mono(&mut renderer, 6.0);
        shared.fade_out();
        mono(&mut renderer, FADE_OUT_SECONDS + 0.02);
        assert!(!shared.drained());
        mono(&mut renderer, DRAIN_SECONDS);
        assert!(shared.drained());
    }

    #[test]
    fn copies_mono_to_every_channel_in_any_block_size() {
        let (_, mut renderer) = setup();
        let expected = mono(&mut renderer, 0.5);

        let (_, mut renderer) = setup();
        let mut stereo = vec![0.0_f32; expected.len() * 2];
        for block in stereo.chunks_mut(2 * 441) {
            renderer.fill(block, 2);
        }
        for (frame, &sample) in stereo.chunks(2).zip(&expected) {
            assert_eq!(frame, [sample, sample]);
        }
    }

    #[test]
    fn converts_to_integer_devices() {
        let (_, mut renderer) = setup();
        let mut out = vec![0_i16; RATE as usize * 2];
        renderer.fill(&mut out, 2);
        assert!(out.iter().any(|&s| s.unsigned_abs() > 1000));
    }

    #[test]
    fn control_changes_reach_the_engine() {
        let (shared, mut renderer) = setup();
        mono(&mut renderer, 6.0);
        shared.set_controls(Controls {
            volume: 0.0,
            ..loud()
        });
        let out = mono(&mut renderer, 2.0);
        assert!(out[out.len() - 100..].iter().all(|&s| s.abs() < 1e-6));
    }

    #[test]
    fn meter_reports_only_while_enabled() {
        let (shared, mut renderer) = setup();
        mono(&mut renderer, 0.2);
        // Measured before the fade, so it reads full level during the fade-in.
        assert!(shared.level() > 0.05, "{}", shared.level());

        shared.set_meter_enabled(false);
        mono(&mut renderer, 0.2);
        assert_eq!(shared.level(), 0.0);
    }

    /// The gain at `seconds` into a render that began `offset` seconds into
    /// the stream, averaged over a few samples.
    fn gain_at(out: &[f32], offset: f64, seconds: f64) -> f32 {
        let start = (f64::from(RATE) * seconds) as usize;
        let skip = (f64::from(RATE) * offset) as usize + start;
        let window = gains(&out[start..start + 100], skip);
        window.iter().sum::<f32>() / window.len() as f32
    }

    fn armed(seconds: u64) -> (Arc<Shared>, Renderer) {
        let (shared, renderer) = setup();
        shared.arm_timer(Some(Duration::from_secs(seconds)));
        (shared, renderer)
    }

    #[test]
    fn timer_fades_linearly_over_its_last_thirty_seconds() {
        let (_, mut renderer) = armed(40);
        let out = mono(&mut renderer, 40.0);
        assert!((gain_at(&out, 0.0, 9.0) - 1.0).abs() < 1e-3);
        assert!((gain_at(&out, 0.0, 25.0) - 0.5).abs() < 1e-3);
        assert!((gain_at(&out, 0.0, 37.0) - 0.1).abs() < 1e-3);
    }

    #[test]
    fn timer_ends_in_exact_silence_and_reports_it() {
        let (shared, mut renderer) = armed(32);
        mono(&mut renderer, 31.9);
        assert!(!shared.timer_expired());
        let tail = mono(&mut renderer, 0.5);
        assert!(shared.timer_expired());
        let end = (0.11 * f64::from(RATE)) as usize;
        assert!(tail[end..].iter().all(|&s| s == 0.0));
        assert_eq!(shared.level(), 0.0);
    }

    #[test]
    fn rearming_or_cancelling_during_the_fade_glides_back() {
        for remaining in [Some(Duration::from_secs(100)), None] {
            let (shared, mut renderer) = armed(31);
            mono(&mut renderer, 20.0);
            shared.arm_timer(remaining);
            let out = mono(&mut renderer, 1.0);
            let early = gain_at(&out, 20.0, 0.0);
            assert!((early - 0.367).abs() < 0.02, "{early}");
            assert!((gain_at(&out, 20.0, 0.5) - 1.0).abs() < 1e-4);
            let ramp = gains(&out[..4000], 20 * RATE as usize);
            assert!(ramp.windows(2).all(|w| (w[1] - w[0]).abs() < 0.002));
        }
    }

    #[test]
    fn resuming_near_the_end_starts_part_way_down_the_fade() {
        let (_, mut renderer) = armed(15);
        let out = mono(&mut renderer, 10.0);
        assert!((gain_at(&out, 0.0, 6.0) - 0.3).abs() < 1e-3);
    }
}
