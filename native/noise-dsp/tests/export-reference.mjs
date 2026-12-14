// Regenerates the reference blocks from dsp.mjs, the canonical engine.
// Run from the repo root: node native/noise-dsp/tests/export-reference.mjs
// The cases must match tests/parity.rs.
import { writeFileSync } from 'node:fs';
import { Noise } from '../../../dsp.mjs';

const FRAMES = 8192;
const start = { white: 0.4, pink: 0.8, brown: 0.3, green: 0.2, warmth: 0.5, volume: 0.6 };
const change = { white: 0, pink: 0.2, brown: 1, green: 0.9, warmth: 1, volume: 1 };

for (const [rate, seed] of [[44100, 0], [48000, 123456], [96000, 0xffffffff]]) {
  const engine = new Noise(rate, seed, start);
  const out = new Float32Array(FRAMES * 2);
  engine.render(out.subarray(0, FRAMES));
  engine.set(change);
  engine.render(out.subarray(FRAMES));

  const bytes = Buffer.alloc(out.length * 4);
  out.forEach((sample, i) => bytes.writeFloatLE(sample, i * 4));
  writeFileSync(new URL(`./reference/${rate}.f32`, import.meta.url), bytes);
}
