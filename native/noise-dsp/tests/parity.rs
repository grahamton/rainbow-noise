//! Compares the port with blocks rendered by `dsp.mjs` (see export-reference.mjs).

use noise_dsp::{Controls, Noise};

const FRAMES: usize = 8192;
const TOLERANCE: f32 = 1e-5;

const START: Controls = Controls {
    white: 0.4,
    pink: 0.8,
    brown: 0.3,
    green: 0.2,
    warmth: 0.5,
    volume: 0.6,
};
const CHANGE: Controls = Controls {
    white: 0.0,
    pink: 0.2,
    brown: 1.0,
    green: 0.9,
    warmth: 1.0,
    volume: 1.0,
};

fn check(rate: f64, seed: u32, reference: &[u8]) {
    let expected: Vec<f32> = reference
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    assert_eq!(expected.len(), FRAMES * 2);

    let mut engine = Noise::new(rate, seed, START);
    let mut actual = vec![0.0; FRAMES * 2];
    engine.render(&mut actual[..FRAMES]);
    engine.set(CHANGE);
    engine.render(&mut actual[FRAMES..]);

    let mut worst = 0.0_f32;
    let mut differing = 0;
    for (i, (a, e)) in actual.iter().zip(&expected).enumerate() {
        let diff = (a - e).abs();
        assert!(diff <= TOLERANCE, "{rate} sample {i}: {a} vs {e}");
        worst = worst.max(diff);
        differing += usize::from(a.to_bits() != e.to_bits());
    }
    println!(
        "{rate}: max difference {worst:e}, {differing} of {} samples not bit-identical",
        FRAMES * 2
    );
}

#[test]
fn matches_dsp_mjs_at_44100() {
    check(44100.0, 0, include_bytes!("reference/44100.f32"));
}

#[test]
fn matches_dsp_mjs_at_48000() {
    check(48000.0, 123_456, include_bytes!("reference/48000.f32"));
}

#[test]
fn matches_dsp_mjs_at_96000() {
    check(96000.0, u32::MAX, include_bytes!("reference/96000.f32"));
}

#[test]
fn golden_samples_from_test_mjs() {
    let mut engine = Noise::new(48000.0, 123_456, START);
    let mut out = [0.0; 1000];
    engine.render(&mut out);
    assert!((out[0] - -0.012_928_895).abs() <= TOLERANCE);
    assert!((out[999] - 0.025_204_387).abs() <= TOLERANCE);
}
