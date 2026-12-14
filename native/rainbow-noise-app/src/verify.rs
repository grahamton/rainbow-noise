//! Automated checks on the sound: hours of audio rendered without a device,
//! and a detector for gaps and pops in what Windows sends to the speaker.
//! Driven by `examples/verify.rs`.

use crate::render::{Renderer, Shared};
use noise_dsp::Controls;
use std::sync::Arc;
use std::time::Duration;

/// Nothing the engine makes can be louder than this.
const PEAK: f32 = 0.72;
const MIX_SECONDS: u64 = 30 * 60;
const VOLUME: f64 = 0.5;

fn mix(white: f64, pink: f64, brown: f64, green: f64, warmth: f64) -> Controls {
    Controls {
        white,
        pink,
        brown,
        green,
        warmth,
        volume: VOLUME,
    }
}

/// Renders `hours` of continuous audio, changing the mix every half hour, and
/// returns what was wrong with it.
pub fn soak(hours: f64, rate: u32) -> Vec<String> {
    let mixes = [
        ("brown", mix(0.0, 0.0, 1.0, 0.0, 0.0)),
        ("white", mix(1.0, 0.0, 0.0, 0.0, 0.0)),
        ("pink", mix(0.0, 1.0, 0.0, 0.0, 0.0)),
        ("green", mix(0.0, 0.0, 0.0, 1.0, 0.0)),
        ("all, warm", mix(1.0, 1.0, 1.0, 1.0, 1.0)),
    ];
    // Brown noise moves slowly, so a larger step between samples is a pop.
    let brown_step = (0.04 * VOLUME * VOLUME) as f32;

    let shared = Arc::new(Shared::new(mixes[0].1));
    shared.set_meter_enabled(false);
    let mut renderer = Renderer::new(rate, 1, shared.clone());
    let mut second = vec![0.0f32; rate as usize];
    let mut problems = Vec::new();
    // The level of each mix the first time round, as mean square.
    let mut levels: [Option<f64>; 5] = [None; 5];
    let (mut sum, mut counted, mut last) = (0.0, 0u64, 0.0f32);

    for t in 0..(hours * 3600.0) as u64 {
        let index = (t / MIX_SECONDS) as usize % mixes.len();
        let (name, controls) = mixes[index];
        let into = t % MIX_SECONDS;
        if into == 0 {
            shared.set_controls(controls);
        }
        renderer.fill(&mut second, 1);

        // Leave out the fade-in and the glide between mixes.
        let settled = into >= 10;
        let mut square = 0.0;
        let mut worst_step = 0.0f32;
        let mut bad = false;
        for &x in &second {
            bad |= !x.is_finite() || x.abs() > PEAK;
            square += f64::from(x) * f64::from(x);
            worst_step = worst_step.max((x - last).abs());
            last = x;
        }
        square /= f64::from(rate);

        if bad {
            problems.push(format!("{t} s, {name}: a sample out of range"));
        }
        if settled {
            if index == 0 && worst_step > brown_step {
                problems.push(format!("{t} s, {name}: a jump of {worst_step:.4}"));
            }
            if let Some(level) = levels[index] {
                let ratio = f64::sqrt(square / level);
                if !(0.5..=1.6).contains(&ratio) {
                    problems.push(format!("{t} s, {name}: level at {ratio:.2} of normal"));
                }
            }
            sum += square;
            counted += 1;
        }
        if into == MIX_SECONDS - 1 && counted > 0 {
            let mean = sum / counted as f64;
            match levels[index] {
                None => levels[index] = Some(mean),
                Some(level) if ((mean / level).sqrt() - 1.0).abs() > 0.02 => {
                    problems.push(format!("{t} s, {name}: level drifted"));
                }
                Some(_) => {}
            }
            (sum, counted) = (0.0, 0);
        }
        if problems.len() >= 20 {
            break;
        }
    }
    problems
}

/// Checks that the sleep timer ends on time and stays silent.
pub fn timer(rate: u32) -> Vec<String> {
    let shared = Arc::new(Shared::new(mix(1.0, 0.0, 0.0, 0.0, 0.0)));
    shared.arm_timer(Some(Duration::from_secs(15 * 60)));
    let mut renderer = Renderer::new(rate, 1, shared.clone());
    let mut second = vec![0.0f32; rate as usize];
    let mut problems = Vec::new();
    for t in 0..20 * 60 {
        renderer.fill(&mut second, 1);
        let silent = second.iter().all(|&x| x == 0.0);
        if t == 14 * 60 && silent {
            problems.push("silent a minute before the timer ended".into());
        }
        if t > 15 * 60 && !silent {
            problems.push(format!("sound at {t} s, after the timer ended"));
            break;
        }
    }
    if !shared.timer_expired() {
        problems.push("the timer never reported that it ended".into());
    }
    problems
}

/// Listens to white noise as captured from the speaker feed. White noise has a
/// steady level and is never exactly zero, so gaps and pops stand out.
pub struct Detector {
    rate: u32,
    seen: u64,
    /// RMS of each window while the reference is being learnt.
    learning: Vec<f64>,
    reference: Option<f64>,
    square: f64,
    peak: f64,
    zeros: u32,
    longest_zeros: u32,
    last_fault: Option<u64>,
    faults: Vec<String>,
}

/// The fade-in lasts 5 s; the reference is taken after it.
const SETTLE: u64 = 6;
const LEARN: u64 = 2;

impl Detector {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            seen: 0,
            learning: Vec::new(),
            reference: None,
            square: 0.0,
            peak: 0.0,
            zeros: 0,
            longest_zeros: 0,
            last_fault: None,
            faults: Vec::new(),
        }
    }

    /// The level heard, once learnt. `None` means nothing was captured.
    pub fn reference(&self) -> Option<f64> {
        self.reference.filter(|r| *r > 1e-5)
    }

    pub fn faults(&self) -> &[String] {
        &self.faults
    }

    pub fn push(&mut self, sample: f32) {
        let x = f64::from(sample.abs());
        self.square += x * x;
        self.peak = self.peak.max(x);
        self.zeros = if x < 1e-9 { self.zeros + 1 } else { 0 };
        self.longest_zeros = self.longest_zeros.max(self.zeros);
        self.seen += 1;

        // 5 ms windows.
        let window = u64::from(self.rate / 200);
        if !self.seen.is_multiple_of(window) {
            return;
        }
        let rms = (self.square / window as f64).sqrt();
        let (peak, zeros) = (self.peak, self.longest_zeros);
        (self.square, self.peak, self.longest_zeros) = (0.0, 0.0, 0);

        let second = self.seen / u64::from(self.rate);
        if second < SETTLE {
            return;
        }
        let Some(reference) = self.reference else {
            self.learning.push(rms);
            if second >= SETTLE + LEARN {
                self.learning.sort_by(f64::total_cmp);
                self.reference = Some(self.learning[self.learning.len() / 2]);
            }
            return;
        };
        let fault = if zeros >= self.rate / 1000 || rms < 0.5 * reference {
            "gap"
        } else if peak > 6.0 * reference || rms > 1.6 * reference {
            "pop or other sound"
        } else {
            return;
        };
        // One event, however many windows it covers.
        let index = self.seen / window;
        let new = self.last_fault.is_none_or(|last| index > last + 20);
        self.last_fault = Some(index);
        if new {
            let at = self.seen as f64 / f64::from(self.rate);
            let (level, top) = (rms / reference, peak / reference);
            self.faults.push(format!(
                "{fault} at {at:.2} s (level {level:.2}, peak {top:.1})"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// Ten seconds of white noise from the engine, after its fade-in.
    fn detect(spoil: impl Fn(&mut [f32])) -> Vec<String> {
        let shared = Arc::new(Shared::new(mix(1.0, 0.0, 0.0, 0.0, 0.0)));
        let mut renderer = Renderer::new(RATE, 1, shared);
        let mut audio = vec![0.0f32; RATE as usize * 12];
        renderer.fill(&mut audio, 1);
        spoil(&mut audio[RATE as usize * 10..]);
        let mut detector = Detector::new(RATE);
        audio.into_iter().for_each(|x| detector.push(x));
        assert!(detector.reference().is_some());
        detector.faults().to_vec()
    }

    #[test]
    fn clean_noise_passes_and_injected_faults_are_found() {
        assert_eq!(detect(|_| {}), Vec::<String>::new());
        let gap = detect(|tail| tail[..96].fill(0.0));
        assert!(gap.len() == 1 && gap[0].starts_with("gap"), "{gap:?}");
        let pop = detect(|tail| tail[100] = 0.6);
        assert!(pop.len() == 1 && pop[0].starts_with("pop"), "{pop:?}");
    }

    #[test]
    fn a_short_soak_and_the_timer_pass() {
        assert_eq!(soak(20.0 / 3600.0, RATE), Vec::<String>::new());
        assert_eq!(timer(8000), Vec::<String>::new());
    }

    #[test]
    fn silence_is_not_a_reference() {
        let mut detector = Detector::new(RATE);
        (0..RATE * 10).for_each(|_| detector.push(0.0));
        assert!(detector.reference().is_none());
    }
}
