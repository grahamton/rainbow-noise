//! The behaviour checks from `test.mjs`.

use noise_dsp::{Controls, Noise};
use std::f64::consts::PI;

const RATES: [u32; 3] = [44100, 48000, 96000];
const BANDS: [f64; 5] = [125.0, 500.0, 1000.0, 2000.0, 4000.0];

const SILENT: Controls = Controls {
    white: 0.0,
    pink: 0.0,
    brown: 0.0,
    green: 0.0,
    warmth: 0.0,
    volume: 1.0,
};
const WHITE: Controls = Controls {
    white: 1.0,
    ..SILENT
};
const ALL_ON: Controls = Controls {
    white: 1.0,
    pink: 1.0,
    brown: 1.0,
    green: 1.0,
    warmth: 1.0,
    volume: 1.0,
};

fn engine(rate: u32, seed: u32, controls: Controls) -> Noise {
    Noise::new(f64::from(rate), seed, controls)
}

fn render(noise: &mut Noise, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    noise.render(&mut out);
    out
}

fn rms(samples: &[f32]) -> f64 {
    let sum: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
    (sum / samples.len() as f64).sqrt()
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

/// Band powers in dB relative to 500 Hz (Hann window plus Goertzel), and RMS.
fn measure_bands(noise: &mut Noise, rate: u32) -> ([f64; 5], f64) {
    const N: usize = 32768;
    const BLOCKS: usize = 16;
    let mut powers = [0.0_f64; 5];
    let mut sum_sq = 0.0;
    let mut out = vec![0.0_f32; N];

    for _ in 0..BLOCKS {
        noise.render(&mut out);
        for &s in &out {
            assert!(s.is_finite() && s.abs() <= 0.721);
            sum_sq += f64::from(s).powi(2);
        }
        let windowed: Vec<f64> = out
            .iter()
            .enumerate()
            .map(|(i, &v)| f64::from(v) * (0.5 - 0.5 * (2.0 * PI * i as f64 / N as f64).cos()))
            .collect();
        for (power, hz) in powers.iter_mut().zip(BANDS) {
            for k in -4..=4 {
                let bin =
                    (hz * 2f64.powf(f64::from(k) / 20.0) * N as f64 / f64::from(rate)).round();
                let coeff = 2.0 * (2.0 * PI * bin / N as f64).cos();
                let (mut a, mut b) = (0.0, 0.0);
                for &x in &windowed {
                    (a, b) = (x + coeff * a - b, a);
                }
                *power += a * a + b * b - coeff * a * b;
            }
        }
    }

    let relative = powers.map(|p| 10.0 * (p / powers[1]).log10());
    (relative, (sum_sq / (N * BLOCKS) as f64).sqrt())
}

fn settled_bands(rate: u32, seed: u32, controls: Controls) -> ([f64; 5], f64) {
    let mut noise = engine(rate, seed, controls);
    render(&mut noise, rate as usize);
    measure_bands(&mut noise, rate)
}

#[test]
fn defaults_match() {
    assert_eq!(
        Controls::default(),
        Controls {
            white: 1.0,
            volume: 0.35,
            ..SILENT
        }
    );
}

#[test]
fn spectral_shape_and_balance() {
    for rate in RATES {
        let (white, white_rms) = settled_bands(rate, 123, WHITE);
        let spread = white.iter().fold(f64::MIN, |m, &v| m.max(v))
            - white.iter().fold(f64::MAX, |m, &v| m.min(v));
        assert!(spread < 3.0, "{rate} white spread: {white:?}");

        let (pink, pink_rms) = settled_bands(
            rate,
            123,
            Controls {
                pink: 1.0,
                ..SILENT
            },
        );
        assert!(pink[0] > 4.0 && pink[0] < 8.0, "{rate} pink: {pink:?}");
        for pair in pink[1..].windows(2) {
            let step = pair[1] - pair[0];
            assert!(step < -1.5 && step > -4.5, "{rate} pink slope: {pink:?}");
        }

        let (brown, brown_rms) = settled_bands(
            rate,
            123,
            Controls {
                brown: 1.0,
                ..SILENT
            },
        );
        for pair in brown[1..].windows(2) {
            let step = pair[1] - pair[0];
            assert!(step < -4.0 && step > -8.0, "{rate} brown slope: {brown:?}");
        }

        let (green, green_rms) = settled_bands(
            rate,
            123,
            Controls {
                green: 1.0,
                ..SILENT
            },
        );
        assert!(
            green[0] < -5.0 && green[4] < -9.0 && green[2] < -1.0,
            "{rate} green shape: {green:?}"
        );

        for (name, value) in [
            ("pink", pink_rms),
            ("brown", brown_rms),
            ("green", green_rms),
        ] {
            let difference = db(value / white_rms);
            assert!(difference.abs() <= 2.5, "{rate} {name}: {difference:.2} dB");
        }
    }
}

#[test]
fn controls_glided_to_zero_arrive() {
    let ones = Controls {
        white: 1.0,
        pink: 1.0,
        brown: 1.0,
        green: 1.0,
        warmth: 1.0,
        volume: 1.0,
    };
    let zeros = Controls {
        white: 0.0,
        pink: 0.0,
        brown: 0.0,
        green: 0.0,
        warmth: 0.0,
        volume: 0.0,
    };
    let mut noise = engine(48000, 1, ones);
    noise.set(zeros);
    render(&mut noise, 48000 * 2);
    assert_eq!(noise.current(), zeros);
}

#[test]
fn warmth_boosts_low_end() {
    for rate in RATES {
        let (dry, _) = settled_bands(rate, 99, WHITE);
        let (warm, _) = settled_bands(
            rate,
            99,
            Controls {
                warmth: 1.0,
                ..WHITE
            },
        );
        assert!(
            warm[0] - dry[0] >= 1.5,
            "{rate}: {:.2} dB",
            warm[0] - dry[0]
        );
    }
}

#[test]
fn volume_follows_square_taper() {
    for rate in RATES {
        let at = |volume| {
            let mut noise = engine(rate, 777, Controls { volume, ..WHITE });
            render(&mut noise, rate as usize * 2)
        };
        assert!(at(0.0).iter().all(|&s| s == 0.0), "{rate} volume 0");
        let full = rms(&at(1.0));
        assert!((db(rms(&at(0.5)) / full) - -12.0412).abs() <= 0.2, "{rate}");
        assert!((db(rms(&at(0.1)) / full) - -40.0).abs() <= 0.2, "{rate}");
    }
}

#[test]
fn zero_mix_is_exact_silence() {
    for rate in RATES {
        let mut noise = engine(
            rate,
            55,
            Controls {
                warmth: 1.0,
                ..SILENT
            },
        );
        assert!(render(&mut noise, rate as usize).iter().all(|&s| s == 0.0));
    }
}

#[test]
fn initial_controls_apply_without_a_sweep() {
    let brown = Controls {
        brown: 1.0,
        volume: 0.5,
        ..SILENT
    };
    for rate in RATES {
        assert_eq!(engine(rate, 42, brown).current(), brown);
    }
}

#[test]
fn block_size_does_not_change_output() {
    for rate in RATES {
        let frames = rate as usize * 5;
        let whole = render(&mut engine(rate, 7, ALL_ON), frames);
        let mut split = vec![0.0; frames];
        let mut noise = engine(rate, 7, ALL_ON);
        for block in split.chunks_mut(128) {
            noise.render(block);
        }
        assert_eq!(whole, split, "{rate}");
        assert!(whole.iter().all(|s| s.is_finite() && s.abs() <= 0.721));
    }
}

#[test]
fn set_clamps_and_ignores_non_finite_values() {
    let mut noise = engine(48000, 1, WHITE);
    noise.set(Controls {
        white: f64::NAN,
        pink: 2.0,
        brown: -1.0,
        green: f64::INFINITY,
        ..SILENT
    });
    render(&mut noise, 48000);
    let now = noise.current();
    assert_eq!(now.white, 1.0);
    assert!((now.pink - 1.0).abs() < 1e-9);
    assert_eq!(now.brown, 0.0);
    assert_eq!(now.green, 0.0);
}
