// Mono sample engine. All filter and random state persists across render calls.
export const DEFAULT_CONTROLS = Object.freeze({
  white: 1,
  pink: 0,
  brown: 0,
  green: 0,
  warmth: 0,
  volume: 0.35
});

const controls = Object.keys(DEFAULT_CONTROLS);
const pinkHz = [24, 96, 384, 1536, 6144];
const pinkWeights = [16, 8, 4, 2, 1];
const pinkWhite = 0.5;
// A gliding control this close to its target jumps to it. Without this, one
// gliding to zero lingers on denormal numbers, which are slow to compute.
const snap = 1e-9;

export class Noise {
  constructor(rate, seed, initialControls) {
    this.seed = seed >>> 0;
    this.rate = rate;
    const pole = hz => 1 - Math.exp(-2 * Math.PI * hz / rate);
    this.leak = pole(32);
    this.dc = pole(18);
    this.scale = Math.sqrt((2 - this.leak) / this.leak);
    this.smooth = pole(5);
    this.brown = 0;
    this.sub = 0;
    this.pinkPoles = pinkHz.map(hz => pole(Math.min(hz, rate * 0.45)));
    this.pinkState = new Float64Array(pinkHz.length);
    this.pinkSub = 0;
    const allP = [...this.pinkPoles, 1];
    const allW = [...pinkWeights, pinkWhite];
    let variance = 0;
    for (let i = 0; i < allP.length; i++) {
      for (let j = 0; j < allP.length; j++) {
        variance += (allW[i] * allW[j] * (allP[i] * allP[j])) / (allP[i] + allP[j] - allP[i] * allP[j]);
      }
    }
    this.pinkScale = 1 / Math.sqrt(variance);
    this.green = this.band(500, 0.72);
    this.bass = this.band(130, 1.15);
    this.target = { ...DEFAULT_CONTROLS };
    if (initialControls) {
      this.set(initialControls);
    }
    this.current = { ...this.target };
  }

  band(hz, q) {
    const w = 2 * Math.PI * hz / this.rate;
    const a = Math.sin(w) / (2 * q);
    return {
      b: a / (1 + a),
      a1: -2 * Math.cos(w) / (1 + a),
      a2: (1 - a) / (1 + a),
      s1: 0,
      s2: 0,
      scale: Math.sqrt((1 + a) / a)
    };
  }

  filter(f, x) {
    const y = f.b * x + f.s1;
    f.s1 = f.s2 - f.a1 * y;
    f.s2 = -f.b * x - f.a2 * y;
    return y * f.scale;
  }

  random() {
    // Mulberry32: fixed-width unsigned arithmetic, every seed is valid.
    this.seed = (this.seed + 0x6D2B79F5) >>> 0;
    let x = Math.imul(this.seed ^ (this.seed >>> 15), this.seed | 1);
    x ^= x + Math.imul(x ^ (x >>> 7), x | 61);
    return ((x ^ (x >>> 14)) >>> 0) / 2147483648 - 1;
  }

  set(values) {
    if (!values) return;
    for (const k of controls) {
      if (Number.isFinite(values[k])) {
        this.target[k] = Math.max(0, Math.min(1, values[k]));
      }
    }
  }

  render(out) {
    const c = this.current;
    const t = this.target;
    for (let i = 0; i < out.length; i++) {
      for (const k of controls) {
        c[k] += (t[k] - c[k]) * this.smooth;
        if (Math.abs(t[k] - c[k]) < snap) c[k] = t[k];
      }
      const x = this.random();
      this.brown += this.leak * (x - this.brown);
      this.sub += this.dc * (this.brown - this.sub);
      let pinkRaw = x * pinkWhite;
      for (let k = 0; k < this.pinkPoles.length; k++) {
        this.pinkState[k] += this.pinkPoles[k] * (x - this.pinkState[k]);
        pinkRaw += pinkWeights[k] * this.pinkState[k];
      }
      this.pinkSub += this.dc * (pinkRaw - this.pinkSub);
      const pink = (pinkRaw - this.pinkSub) * this.pinkScale;
      const green = this.filter(this.green, x);
      const bass = this.filter(this.bass, x);
      const sum = c.white + c.pink + c.brown + c.green;
      const mix = (
        x * c.white +
        pink * c.pink +
        (this.brown - this.sub) * this.scale * c.brown +
        green * c.green
      ) / Math.max(1, sum);
      const wave = mix + 0.35 * c.warmth * bass * Math.min(1, sum);
      const vol = c.volume * c.volume;
      out[i] = 0.72 * vol * Math.tanh(0.36 * wave);
    }
  }
}
