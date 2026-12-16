//! Pure Rust port of `dsp.mjs`, which remains the reference. Mono, deterministic
//! for a given seed, and allocation-free after construction. No platform
//! dependencies.

use std::f64::consts::PI;

const PINK_HZ: [f64; 5] = [24.0, 96.0, 384.0, 1536.0, 6144.0];
const PINK_WEIGHTS: [f64; 5] = [16.0, 8.0, 4.0, 2.0, 1.0];
const PINK_WHITE: f64 = 0.5;
/// A gliding control this close to its target jumps to it. Without this, one
/// gliding to zero lingers on denormal numbers, which are slow to compute.
const SNAP: f64 = 1e-9;

/// Normalized `0..=1` control values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controls {
    pub white: f64,
    pub pink: f64,
    pub brown: f64,
    pub green: f64,
    pub warmth: f64,
    pub volume: f64,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            white: 1.0,
            pink: 0.0,
            brown: 0.0,
            green: 0.0,
            warmth: 0.0,
            volume: 0.35,
        }
    }
}

impl Controls {
    /// Clamps each value to `0..=1`. A non-finite value keeps the one in `previous`.
    fn sanitized(self, previous: Self) -> Self {
        let fix = |new: f64, old: f64| {
            if new.is_finite() {
                new.clamp(0.0, 1.0)
            } else {
                old
            }
        };
        Self {
            white: fix(self.white, previous.white),
            pink: fix(self.pink, previous.pink),
            brown: fix(self.brown, previous.brown),
            green: fix(self.green, previous.green),
            warmth: fix(self.warmth, previous.warmth),
            volume: fix(self.volume, previous.volume),
        }
    }

    fn approach(&mut self, target: &Self, amount: f64) {
        glide(&mut self.white, target.white, amount);
        glide(&mut self.pink, target.pink, amount);
        glide(&mut self.brown, target.brown, amount);
        glide(&mut self.green, target.green, amount);
        glide(&mut self.warmth, target.warmth, amount);
        glide(&mut self.volume, target.volume, amount);
    }
}

fn glide(value: &mut f64, target: f64, amount: f64) {
    *value += (target - *value) * amount;
    if (target - *value).abs() < SNAP {
        *value = target;
    }
}

/// Constant-skirt band-pass biquad.
struct BandPass {
    b: f64,
    a1: f64,
    a2: f64,
    s1: f64,
    s2: f64,
    scale: f64,
}

impl BandPass {
    fn new(rate: f64, hz: f64, q: f64) -> Self {
        let w = 2.0 * PI * hz / rate;
        let a = w.sin() / (2.0 * q);
        Self {
            b: a / (1.0 + a),
            a1: -2.0 * w.cos() / (1.0 + a),
            a2: (1.0 - a) / (1.0 + a),
            s1: 0.0,
            s2: 0.0,
            scale: ((1.0 + a) / a).sqrt(),
        }
    }

    fn process(&mut self, x: f64) -> f64 {
        let y = self.b * x + self.s1;
        self.s1 = self.s2 - self.a1 * y;
        self.s2 = -self.b * x - self.a2 * y;
        y * self.scale
    }
}

/// The noise engine. All filter and random state persists across render calls.
pub struct Noise {
    seed: u32,
    leak: f64,
    dc: f64,
    brown_scale: f64,
    smooth: f64,
    brown: f64,
    sub: f64,
    pink_poles: [f64; 5],
    pink_state: [f64; 5],
    pink_sub: f64,
    pink_scale: f64,
    green: BandPass,
    bass: BandPass,
    target: Controls,
    current: Controls,
}

impl Noise {
    /// `controls` apply immediately, without sweeping from the defaults.
    pub fn new(rate: f64, seed: u32, controls: Controls) -> Self {
        let pole = |hz: f64| 1.0 - (-2.0 * PI * hz / rate).exp();
        let leak = pole(32.0);
        let pink_poles = PINK_HZ.map(|hz| pole(hz.min(rate * 0.45)));

        // Closed-form variance of the pink filter bank plus white feedthrough.
        let mut terms = [(1.0, PINK_WHITE); 6];
        for (term, (&p, &w)) in terms
            .iter_mut()
            .zip(pink_poles.iter().zip(PINK_WEIGHTS.iter()))
        {
            *term = (p, w);
        }
        let mut variance = 0.0;
        for (pi, wi) in terms {
            for (pj, wj) in terms {
                variance += (wi * wj * (pi * pj)) / (pi + pj - pi * pj);
            }
        }

        let target = controls.sanitized(Controls::default());
        Self {
            seed,
            leak,
            dc: pole(18.0),
            brown_scale: ((2.0 - leak) / leak).sqrt(),
            smooth: pole(5.0),
            brown: 0.0,
            sub: 0.0,
            pink_poles,
            pink_state: [0.0; 5],
            pink_sub: 0.0,
            pink_scale: 1.0 / variance.sqrt(),
            green: BandPass::new(rate, 500.0, 0.72),
            bass: BandPass::new(rate, 130.0, 1.15),
            target,
            current: target,
        }
    }

    /// Sets new control targets; the output glides to them.
    pub fn set(&mut self, controls: Controls) {
        self.target = controls.sanitized(self.target);
    }

    /// The smoothed control values in effect now.
    pub fn current(&self) -> Controls {
        self.current
    }

    /// Mulberry32: fixed-width unsigned arithmetic, every seed is valid.
    fn random(&mut self) -> f64 {
        self.seed = self.seed.wrapping_add(0x6D2B_79F5);
        let mut x = (self.seed ^ (self.seed >> 15)).wrapping_mul(self.seed | 1);
        x ^= x.wrapping_add((x ^ (x >> 7)).wrapping_mul(x | 61));
        f64::from(x ^ (x >> 14)) / 2_147_483_648.0 - 1.0
    }

    pub fn render(&mut self, out: &mut [f32]) {
        for sample in out {
            self.current.approach(&self.target, self.smooth);
            let c = self.current;

            let x = self.random();
            self.brown += self.leak * (x - self.brown);
            self.sub += self.dc * (self.brown - self.sub);

            let mut pink_raw = x * PINK_WHITE;
            for ((state, pole), weight) in self
                .pink_state
                .iter_mut()
                .zip(self.pink_poles)
                .zip(PINK_WEIGHTS)
            {
                *state += pole * (x - *state);
                pink_raw += weight * *state;
            }
            self.pink_sub += self.dc * (pink_raw - self.pink_sub);
            let pink = (pink_raw - self.pink_sub) * self.pink_scale;

            let green = self.green.process(x);
            let bass = self.bass.process(x);

            let sum = c.white + c.pink + c.brown + c.green;
            let mix = (x * c.white
                + pink * c.pink
                + (self.brown - self.sub) * self.brown_scale * c.brown
                + green * c.green)
                / sum.max(1.0);
            let wave = mix + 0.35 * c.warmth * bass * sum.min(1.0);
            let volume = c.volume * c.volume;
            *sample = (0.72 * volume * (0.36 * wave).tanh()) as f32;
        }
    }
}
