import assert from 'node:assert/strict';
import { Noise, DEFAULT_CONTROLS } from './dsp.mjs';
import { mixHash, parseMix } from './share.mjs';
import { createPlaybackLog, formatStamp, LOG_KEY, ACTIVE_KEY } from './log.mjs';

function measureBands(engine, rate, n = 32768, blocks = 16) {
  const bands = [125, 500, 1000, 2000, 4000];
  const powers = bands.map(() => 0);
  const out = new Float32Array(n);
  let sumSq = 0;
  let total = 0;

  for (let block = 0; block < blocks; block++) {
    engine.render(out);
    for (let i = 0; i < out.length; i++) {
      const s = out[i];
      assert(Number.isFinite(s) && Math.abs(s) <= 0.721);
      sumSq += s * s;
    }
    total += out.length;

    const windowed = out.map((v, i) => v * (0.5 - 0.5 * Math.cos(2 * Math.PI * i / n)));
    bands.forEach((hz, j) => {
      for (let k = -4; k <= 4; k++) {
        const angle = 2 * Math.PI * Math.round(hz * 2 ** (k / 20) * n / rate) / n;
        const coeff = 2 * Math.cos(angle);
        let a = 0;
        let b = 0;
        for (const x of windowed) {
          const y = x + coeff * a - b;
          b = a;
          a = y;
        }
        powers[j] += a * a + b * b - coeff * a * b;
      }
    });
  }

  return {
    db: powers.map(p => 10 * Math.log10(p / powers[1])),
    rms: Math.sqrt(sumSq / total)
  };
}

assert.deepEqual(DEFAULT_CONTROLS, {
  white: 1,
  pink: 0,
  brown: 0,
  green: 0,
  warmth: 0,
  volume: 0.35
});

for (const rate of [44100, 48000, 96000]) {
  const rmsByColor = {};

  for (const color of ['white', 'pink', 'brown', 'green']) {
    const config = { white: 0, pink: 0, brown: 0, green: 0, [color]: 1, warmth: 0, volume: 1 };
    const e = new Noise(rate, 123, config);
    e.render(new Float32Array(rate));
    const { db, rms } = measureBands(e, rate);
    rmsByColor[color] = rms;

    if (color === 'white') {
      assert(Math.max(...db) - Math.min(...db) < 3, `${rate} white spread: ${db}`);
    }
    if (color === 'pink') {
      assert(db[0] > 4 && db[0] < 8, `${rate} pink 125 Hz: ${db[0]}`);
      assert(
        db.slice(2).every((v, i) => v - db[i + 1] < -1.5 && v - db[i + 1] > -4.5),
        `${rate} pink slope: ${db}`
      );
    }
    if (color === 'brown') {
      assert(
        db.slice(2).every((v, i) => v - db[i + 1] < -4 && v - db[i + 1] > -8),
        `${rate} brown slope: ${db}`
      );
    }
    if (color === 'green') {
      assert(db[0] < -5 && db[4] < -9 && db[2] < -1, `${rate} green shape: ${db}`);
    }

    console.log(rate, color, db.map(x => x.toFixed(1)).join(' '), `rms=${rms.toFixed(4)}`);
  }

  for (const color of ['pink', 'brown', 'green']) {
    const diffDb = 20 * Math.log10(rmsByColor[color] / rmsByColor.white);
    assert(Math.abs(diffDb) <= 2.5, `${rate} ${color} RMS balance vs white: ${diffDb.toFixed(2)} dB`);
  }

  // Warmth check: enabling warmth=1 on white boosts 125 Hz relative to 500 Hz by >= 1.5 dB.
  const dryWhite = new Noise(rate, 99, { white: 1, pink: 0, brown: 0, green: 0, warmth: 0, volume: 1 });
  dryWhite.render(new Float32Array(rate));
  const dryDb = measureBands(dryWhite, rate).db;

  const warmWhite = new Noise(rate, 99, { white: 1, pink: 0, brown: 0, green: 0, warmth: 1, volume: 1 });
  warmWhite.render(new Float32Array(rate));
  const warmDb = measureBands(warmWhite, rate).db;
  assert(warmDb[0] - dryDb[0] >= 1.5, `${rate} warmth 125 Hz boost: ${(warmDb[0] - dryDb[0]).toFixed(2)} dB`);

  // Perceptual volume curve check (volume^2).
  const measureRms = volume => {
    const e = new Noise(rate, 777, { white: 1, pink: 0, brown: 0, green: 0, warmth: 0, volume });
    const buf = new Float32Array(rate * 2);
    e.render(buf);
    if (volume === 0) {
      assert(buf.every(s => s === 0), `${rate} volume=0 must produce exact zeros`);
      return 0;
    }
    let sumSq = 0;
    for (const s of buf) sumSq += s * s;
    return Math.sqrt(sumSq / buf.length);
  };

  measureRms(0);
  const rmsFull = measureRms(1);
  const rmsHalf = measureRms(0.5);
  const rmsTenth = measureRms(0.1);
  assert(Math.abs(20 * Math.log10(rmsHalf / rmsFull) - (-12.0412)) <= 0.2, `${rate} vol=0.5 dB check`);
  assert(Math.abs(20 * Math.log10(rmsTenth / rmsFull) - (-40)) <= 0.2, `${rate} vol=0.1 dB check`);

  // All-zero mix silence check even with warmth=1 and volume=1.
  const silentMix = new Noise(rate, 55, { white: 0, pink: 0, brown: 0, green: 0, warmth: 1, volume: 1 });
  const silentBuf = new Float32Array(rate);
  silentMix.render(silentBuf);
  assert(silentBuf.every(s => s === 0), `${rate} all-zero mix must produce exact silence`);

  // Startup snap check: initialControls snaps current state immediately without sweeping from white.
  const brownInit = { white: 0, pink: 0, brown: 1, green: 0, warmth: 0, volume: 0.5 };
  const snapped = new Noise(rate, 42, brownInit);
  assert.equal(snapped.current.brown, 1);
  assert.equal(snapped.current.white, 0);
  assert.equal(snapped.current.volume, 0.5);

  const settled = new Noise(rate, 42);
  settled.set(brownInit);
  settled.current = { ...settled.target };
  const snapBuf = new Float32Array(256);
  const settledBuf = new Float32Array(256);
  snapped.render(snapBuf);
  settled.render(settledBuf);
  assert.deepEqual(snapBuf, settledBuf);

  // Continuous vs 128-frame render bit-exact equivalence across all active controls.
  const allOn = { white: 1, pink: 1, brown: 1, green: 1, warmth: 1, volume: 1 };
  const a = new Noise(rate, 7, allOn);
  const b = new Noise(rate, 7, allOn);
  const whole = new Float32Array(rate * 5);
  const split = new Float32Array(whole.length);
  a.render(whole);
  for (let i = 0; i < split.length; i += 128) {
    b.render(split.subarray(i, i + 128));
  }
  assert.deepEqual(whole, split);
  assert(whole.every(x => Number.isFinite(x) && Math.abs(x) <= 0.721));
}

// Controls glided to zero arrive there, so none lingers on denormal numbers.
const gliding = new Noise(48000, 1, { white: 1, pink: 1, brown: 1, green: 1, warmth: 1, volume: 1 });
const off = { white: 0, pink: 0, brown: 0, green: 0, warmth: 0, volume: 0 };
gliding.set(off);
gliding.render(new Float32Array(48000 * 2));
assert.deepEqual(gliding.current, off);

// Deterministic golden check at 48 kHz for future Rust parity verification.
const goldenEngineA = new Noise(48000, 123456, {
  white: 0.4,
  pink: 0.8,
  brown: 0.3,
  green: 0.2,
  warmth: 0.5,
  volume: 0.6
});
const goldenA = new Float32Array(1000);
goldenEngineA.render(goldenA);
assert(Math.abs(goldenA[0] - (-0.012928894720971584)) < 1e-12);
assert(Math.abs(goldenA[999] - 0.025204386562108994) < 1e-12);
console.log('48000 golden sample[0]=', goldenA[0].toFixed(9), 'sample[999]=', goldenA[999].toFixed(9));

// Share links.
const shared = { white: 0, pink: 0.6, brown: 0.8, green: 0, warmth: 0.3 };
assert.equal(mixHash({ ...shared, volume: 1 }), '#mix=0,60,80,0,30');
assert.deepEqual(parseMix(mixHash(shared)), shared);
for (const bad of ['', '#mix=', '#mix=1,2,3,4', '#mix=1,2,3,4,101', '#mix=1,2,3,4,5,6', '#mix=a,2,3,4,5', '#mix=-1,2,3,4,5']) {
  assert.equal(parseMix(bad), null, bad);
}

console.log('PASS: spectra, RMS balance, warmth, volume curve, silence, startup snap, and 128-frame continuity.');

import { readFileSync } from 'node:fs';

function luminance(hex) {
  const [r, g, b] = hex.match(/../g).map(pair => {
    const v = parseInt(pair, 16) / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

for (const path of ['style.css', 'native/rainbow-noise-app/src/theme.rs']) {
  const source = readFileSync(new URL(path, import.meta.url), 'utf8');
  const blocks = source.match(/\{[^{}]*(?:--bg: #|bg: 0x)[^{}]*\}/g);
  assert.equal(blocks.length, 4, path);
  for (const block of blocks) {
    const colors = {};
    for (const [, key, hex] of block.matchAll(/([a-z][a-z_-]*): (?:#|0x)([\da-fA-F]{6})/g)) {
      colors[key.replace('-', '_')] = luminance(hex);
    }
    for (const [ink, fill] of [['text', 'bg'], ['text', 'raised'], ['muted', 'surface'],
      ['on_second', 'second'], ['bg', 'accent']]) {
      const pair = [colors[ink], colors[fill]];
      const ratio = (Math.max(...pair) + 0.05) / (Math.min(...pair) + 0.05);
      assert.ok(ratio >= 4.5, [path, ink, fill, ratio].join(' '));
    }
  }
}
console.log('PASS: key text pairs across four web and four Windows palettes.');
// Analytics: public site only, off for privacy signals, never the shared mix.
{
  const { startAnalytics } = await import('./analytics.mjs');
  const run = (hostname, nav = {}) => {
    const added = [];
    const win = { location: { hostname, origin: 'https://' + hostname, pathname: '/', hash: '#mix=1,2,3,4,5' } };
    const doc = { createElement: () => ({}), head: { append: el => added.push(el) } };
    startAnalytics({ win, nav, doc });
    return { added, calls: win.op?.q ?? [] };
  };
  assert.equal(run('localhost').added.length, 0);
  assert.equal(run('noise.rainbowfetch.com', { doNotTrack: '1' }).added.length, 0);
  assert.equal(run('noise.rainbowfetch.com', { globalPrivacyControl: true }).added.length, 0);
  const live = run('noise.rainbowfetch.com');
  assert.equal(live.added.length, 1);
  assert.ok(!JSON.stringify(live.calls).includes('mix'));
  console.log('analytics checks passed');
}

// Playback log.
{
  const makeStorage = () => {
    const data = new Map();
    return {
      getItem: key => (data.has(key) ? data.get(key) : null),
      setItem: (key, value) => data.set(key, String(value)),
      removeItem: key => data.delete(key)
    };
  };

  assert.equal(formatStamp(new Date(2026, 11, 23, 8, 5, 9)), '2026-12-23 08:05:09');

  const storage = makeStorage();
  let tick = 0;
  const log = createPlaybackLog({
    storage,
    now: () => new Date(2026, 11, 23, 0, 0, tick++),
    limit: 3
  });
  assert.deepEqual(log.entries(), []);
  assert.equal(log.checkUncleanExit(), null);

  log.record('one');
  log.record('two');
  log.record('three');
  log.record('four');
  assert.deepEqual(log.entries(), [
    '2026-12-23 00:00:01 two',
    '2026-12-23 00:00:02 three',
    '2026-12-23 00:00:03 four'
  ]);
  assert.equal(log.format(), log.entries().join('\n'));

  log.setActive(true);
  assert.equal(storage.getItem(ACTIVE_KEY), '2026-12-23 00:00:04');
  assert.equal(log.checkUncleanExit(), '2026-12-23 00:00:04');
  assert.equal(storage.getItem(ACTIVE_KEY), null);
  assert.equal(log.entries().at(-1), '2026-12-23 00:00:05 previous session ended while playing (since 2026-12-23 00:00:04)');
  assert.equal(log.checkUncleanExit(), null);

  log.setActive(true);
  log.setActive(false);
  assert.equal(log.checkUncleanExit(), null);

  log.clear();
  assert.deepEqual(log.entries(), []);
  assert.equal(storage.getItem(LOG_KEY), null);
  assert.equal(storage.getItem(ACTIVE_KEY), null);

  storage.setItem(LOG_KEY, '{not json');
  assert.deepEqual(log.entries(), []);
  assert.doesNotThrow(() => log.record('recovered'));
  assert.equal(log.entries().length, 1);

  const throwing = {
    getItem: () => { throw new Error('blocked'); },
    setItem: () => { throw new Error('blocked'); },
    removeItem: () => { throw new Error('blocked'); }
  };
  const safeLog = createPlaybackLog({ storage: throwing, now: () => new Date(2026, 11, 23, 1, 2, 3) });
  assert.deepEqual(safeLog.entries(), []);
  assert.equal(safeLog.record('event'), '2026-12-23 01:02:03 event');
  assert.doesNotThrow(() => safeLog.setActive(true));
  assert.equal(safeLog.checkUncleanExit(), null);
  assert.doesNotThrow(() => safeLog.clear());
  console.log('playback log checks passed');
}
