import { DEFAULT_CONTROLS } from './dsp.mjs';

const $ = id => document.getElementById(id);

const COLORS = ['white', 'pink', 'brown', 'green'];
const TIMER_MINUTES = [0, 15, 30, 60, 90];
const FADE_SECONDS = 30;
const FADE_IN_SECONDS = 5;
const STATE_KEY = 'rainbow-noise-state-v1';
const PRESETS_KEY = 'rainbow-noise-presets-v1';
const SCHEME_KEY = 'rainbow-noise-scheme';
const TIMER_SWEEP = 115;
// Relative RMS level mapped to the six printed ticks on the meter.
const VU_REFERENCE_DBFS = -12;
const VU_SCALE = [[-30, -64], [-20, -42], [-10, -18], [-5, 4], [0, 32], [3, 64]];
const VU_REST = VU_SCALE[0][1];

const values = loadSavedState();
let presets = loadPresets();
let timerStep = 0;
let timerEndMs = 0;
let timerInterval = null;
let editingPresetId = null;

let context = null;
let source = null;
let gain = null;
let busy = false;
let resumeRequired = false;
let keepaliveUrl = null;
let keepaliveAudio = null;

let vuTargetDeg = VU_REST;
let vuCurrentDeg = VU_REST;
let vuRafId = 0;

function clamp01(n, fallback) {
  return Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : fallback;
}

function loadSavedState() {
  const next = { ...DEFAULT_CONTROLS };
  try {
    const raw = localStorage.getItem(STATE_KEY);
    if (!raw) return next;
    const parsed = JSON.parse(raw);
    for (const key of Object.keys(DEFAULT_CONTROLS)) {
      next[key] = clamp01(Number(parsed?.[key]), DEFAULT_CONTROLS[key]);
    }
  } catch {}
  return next;
}

function persistState() {
  try {
    localStorage.setItem(STATE_KEY, JSON.stringify(values));
  } catch {}
}

function loadPresets() {
  try {
    const raw = localStorage.getItem(PRESETS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(p => p && typeof p.id === 'string' && typeof p.name === 'string')
      .map(p => ({
        id: p.id,
        name: p.name.slice(0, 24),
        white: clamp01(Number(p.white), 0),
        pink: clamp01(Number(p.pink), 0),
        brown: clamp01(Number(p.brown), 0),
        green: clamp01(Number(p.green), 0),
        warmth: clamp01(Number(p.warmth), 0)
      }));
  } catch {
    return [];
  }
}

function persistPresets() {
  try {
    localStorage.setItem(PRESETS_KEY, JSON.stringify(presets));
  } catch {}
}

// Night dimmer toggle following Modern Web Guidance two-state override pattern.
const schemeMeta = document.querySelector('meta[name="color-scheme"]');
const themeColorMeta = $('theme-color');
const darkMedia = window.matchMedia('(prefers-color-scheme: dark)');

function getStoredScheme() {
  try {
    const v = localStorage.getItem(SCHEME_KEY);
    return v === 'light' || v === 'dark' ? v : null;
  } catch {
    return null;
  }
}

function getEffectiveScheme() {
  return getStoredScheme() ?? (darkMedia.matches ? 'dark' : 'light');
}

function syncSchemeUI() {
  const stored = getStoredScheme();
  schemeMeta.content = stored ?? 'light dark';
  const isDark = getEffectiveScheme() === 'dark';
  if (themeColorMeta) {
    themeColorMeta.content = isDark ? '#1a1815' : '#dfd8c6';
  }
  const btn = $('night-toggle');
  btn.setAttribute('aria-pressed', String(isDark));
}

$('night-toggle').addEventListener('click', () => {
  const current = getEffectiveScheme();
  const target = current === 'dark' ? 'light' : 'dark';
  const system = darkMedia.matches ? 'dark' : 'light';
  try {
    if (target === system) {
      localStorage.removeItem(SCHEME_KEY);
    } else {
      localStorage.setItem(SCHEME_KEY, target);
    }
  } catch {}
  syncSchemeUI();
});

darkMedia.addEventListener('change', syncSchemeUI);
window.addEventListener('storage', e => {
  if (e.key === SCHEME_KEY) syncSchemeUI();
});
syncSchemeUI();

// Controls synchronization (faders, solo buttons, rotary knobs).
function formatTimerLabel(step) {
  const mins = TIMER_MINUTES[step] ?? 0;
  return mins === 0 ? 'OFF' : `${mins}m`;
}

function syncSliderCSS(input) {
  input.style.setProperty('--attr-min', input.min || '0');
  input.style.setProperty('--attr-max', input.max || '100');
  input.style.setProperty('--control-value', input.value);
}

function updateControlsUI() {
  for (const color of COLORS) {
    const input = $(`fader-${color}`);
    const pct = Math.round(values[color] * 100);
    input.value = String(pct);
    input.setAttribute('aria-valuetext', `${pct}%`);
    syncSliderCSS(input);
    $(`${color}Value`).textContent = `${pct}%`;
  }

  for (const button of document.querySelectorAll('[data-color]')) {
    const solo = COLORS.every(k => Math.round(values[k] * 100) === (k === button.dataset.color ? 100 : 0));
    button.setAttribute('aria-pressed', String(solo));
  }

  for (const key of ['volume', 'warmth']) {
    const input = $(key);
    const pct = Math.round(values[key] * 100);
    input.value = String(pct);
    input.setAttribute('aria-valuetext', `${pct}%`);
    $(`${key}Value`).textContent = `${pct}%`;
    const wrap = input.closest('.rotary');
    if (wrap) {
      const deg = -135 + (pct / 100) * 270;
      wrap.style.setProperty('--angle', `${deg.toFixed(1)}deg`);
    }
  }

  const timerInput = $('timer');
  timerInput.value = String(timerStep);
  const mins = TIMER_MINUTES[timerStep] ?? 0;
  timerInput.setAttribute('aria-valuetext', mins === 0 ? 'Off' : `${mins} minutes`);
  $('timerValue').textContent = formatTimerLabel(timerStep);
  const timerWrap = timerInput.closest('.rotary');
  if (timerWrap) {
    const deg = -TIMER_SWEEP + (timerStep / (TIMER_MINUTES.length - 1)) * TIMER_SWEEP * 2;
    timerWrap.style.setProperty('--angle', `${deg.toFixed(1)}deg`);
  }
  for (const btn of document.querySelectorAll('[data-timer-step]')) {
    btn.setAttribute('aria-pressed', String(Number(btn.dataset.timerStep) === timerStep));
  }

  renderPresets();
  persistState();
  source?.port.postMessage({ type: 'controls', values });
  updateMediaMetadata();
}

for (const color of COLORS) {
  const input = $(`fader-${color}`);
  input.addEventListener('input', () => {
    values[color] = Number(input.value) / 100;
    updateControlsUI();
  });
}

for (const button of document.querySelectorAll('[data-color]')) {
  button.addEventListener('click', () => {
    for (const k of COLORS) {
      values[k] = k === button.dataset.color ? 1 : 0;
    }
    updateControlsUI();
  });
}

// Rotary drag + wheel + keyboard bindings.
function bindRotary(id, onStepChange) {
  const input = $(id);
  const wrap = input.closest('.rotary');
  const min = Number(input.min || 0);
  const max = Number(input.max || 100);
  const isStepped = id === 'timer';

  input.addEventListener('input', () => {
    onStepChange(Number(input.value));
  });

  let startY = 0;
  let startVal = 0;
  let dragging = false;

  wrap.addEventListener('pointerdown', e => {
    if (e.target.closest('button')) return;
    if (e.button !== 0 && e.pointerType === 'mouse') return;
    dragging = true;
    startY = e.clientY;
    startVal = Number(input.value);
    wrap.setPointerCapture(e.pointerId);
    input.focus({ preventScroll: true });
    e.preventDefault();
  });

  wrap.addEventListener('pointermove', e => {
    if (!dragging) return;
    const dy = startY - e.clientY;
    const span = max - min;
    const pixelsForFullSweep = isStepped ? 110 : 140;
    const raw = startVal + (dy / pixelsForFullSweep) * span;
    const next = Math.max(min, Math.min(max, Math.round(raw)));
    if (next !== Number(input.value)) {
      input.value = String(next);
      onStepChange(next);
    }
  });

  const endDrag = () => {
    dragging = false;
  };
  wrap.addEventListener('pointerup', endDrag);
  wrap.addEventListener('pointercancel', endDrag);

  wrap.addEventListener('wheel', e => {
    e.preventDefault();
    const delta = e.deltaY < 0 ? 1 : -1;
    const step = isStepped ? 1 : 3;
    const next = Math.max(min, Math.min(max, Number(input.value) + delta * step));
    if (next !== Number(input.value)) {
      input.value = String(next);
      onStepChange(next);
    }
  }, { passive: false });
}

bindRotary('volume', val => {
  values.volume = val / 100;
  updateControlsUI();
});

bindRotary('warmth', val => {
  values.warmth = val / 100;
  updateControlsUI();
});

bindRotary('timer', step => {
  setTimerStep(step);
});

for (const btn of document.querySelectorAll('[data-timer-step]')) {
  btn.addEventListener('click', () => {
    setTimerStep(Number(btn.dataset.timerStep));
  });
}

// Sleep timer management (mirrored to audio worklet for lock-screen accuracy).
function setTimerStep(step) {
  timerStep = Math.max(0, Math.min(TIMER_MINUTES.length - 1, step));
  if (context && context.state !== 'closed') {
    armWorkletTimer();
  } else {
    timerEndMs = 0;
    updateTimerDisplay();
  }
  updateControlsUI();
}

function armWorkletTimer() {
  const mins = TIMER_MINUTES[timerStep] ?? 0;
  if (mins <= 0) {
    timerEndMs = 0;
    source?.port.postMessage({ type: 'timer', remainingSec: 0, fadeSec: FADE_SECONDS });
    stopTimerTicker();
    updateTimerDisplay();
    updateTransportUI();
    return;
  }
  const sec = mins * 60;
  timerEndMs = Date.now() + sec * 1000;
  source?.port.postMessage({ type: 'timer', remainingSec: sec, fadeSec: FADE_SECONDS });
  startTimerTicker();
  updateTimerDisplay();
}

function syncRemainingTimerToWorklet() {
  if (!timerEndMs || !source) return;
  const remainingSec = Math.max(0, (timerEndMs - Date.now()) / 1000);
  if (remainingSec <= 0) {
    handleTimerExpired();
    return;
  }
  source.port.postMessage({ type: 'timer', remainingSec, fadeSec: FADE_SECONDS });
}

function startTimerTicker() {
  stopTimerTicker();
  if (!document.hidden && timerEndMs > 0) {
    timerInterval = setInterval(updateTimerDisplay, 500);
  }
}

function stopTimerTicker() {
  if (timerInterval !== null) {
    clearInterval(timerInterval);
    timerInterval = null;
  }
}

function updateTimerDisplay() {
  const readout = $('timer-readout');
  if (!timerEndMs || !context) {
    readout.textContent = '--:--';
    readout.classList.remove('active');
    return;
  }
  const remainingMs = Math.max(0, timerEndMs - Date.now());
  const totalSec = Math.ceil(remainingMs / 1000);
  const mm = String(Math.floor(totalSec / 60)).padStart(2, '0');
  const ss = String(totalSec % 60).padStart(2, '0');
  readout.textContent = `${mm}:${ss}`;
  readout.classList.add('active');

  if (context.state === 'running' && totalSec <= FADE_SECONDS && totalSec > 0) {
    $('status').textContent = 'FADING OUT';
    $('pilot-lamp').dataset.state = 'fading';
  }
  if (remainingMs <= 0 && context.state === 'running') {
    handleTimerExpired();
  }
}

async function handleTimerExpired() {
  timerEndMs = 0;
  stopTimerTicker();
  await closeAudio();
  $('status').textContent = 'TIMER DONE';
  $('play-label').textContent = 'START';
  $('play').setAttribute('aria-pressed', 'false');
  $('pilot-lamp').dataset.state = 'stopped';
  updateTimerDisplay();
}

const aboutButton = $('open-about');
const aboutDialog = $('about-dialog');
if (aboutButton && aboutDialog) {
  aboutButton.addEventListener('click', () => aboutDialog.showModal());
  aboutDialog.addEventListener('close', () => aboutButton.focus());
}

// Custom presets + native <dialog>.
function presetMatchesCurrent(preset) {
  return (
    Math.round(preset.white * 100) === Math.round(values.white * 100) &&
    Math.round(preset.pink * 100) === Math.round(values.pink * 100) &&
    Math.round(preset.brown * 100) === Math.round(values.brown * 100) &&
    Math.round(preset.green * 100) === Math.round(values.green * 100) &&
    Math.round(preset.warmth * 100) === Math.round(values.warmth * 100)
  );
}

function summarizeMix(src = values) {
  return [
    `WHT ${Math.round(src.white * 100)}`,
    `PNK ${Math.round(src.pink * 100)}`,
    `BRN ${Math.round(src.brown * 100)}`,
    `GRN ${Math.round(src.green * 100)}`,
    `WRM ${Math.round(src.warmth * 100)}`
  ].join(' · ');
}

function renderPresets() {
  const list = $('preset-list');
  list.replaceChildren();
  if (presets.length === 0) {
    const empty = document.createElement('p');
    empty.className = 'preset-empty';
    empty.textContent = 'Save your current mix.';
    list.append(empty);
    return;
  }

  for (const preset of presets) {
    const chip = document.createElement('div');
    chip.className = 'preset-chip';
    if (presetMatchesCurrent(preset)) {
      chip.classList.add('active');
    }

    const applyBtn = document.createElement('button');
    applyBtn.type = 'button';
    applyBtn.className = 'preset-apply';
    applyBtn.textContent = preset.name;
    applyBtn.addEventListener('click', () => {
      values.white = preset.white;
      values.pink = preset.pink;
      values.brown = preset.brown;
      values.green = preset.green;
      values.warmth = preset.warmth;
      updateControlsUI();
    });

    const editBtn = document.createElement('button');
    editBtn.type = 'button';
    editBtn.className = 'preset-edit';
    editBtn.setAttribute('aria-label', `Edit preset ${preset.name}`);
    editBtn.textContent = '✎';
    editBtn.addEventListener('click', () => openPresetDialog(preset));

    chip.append(applyBtn, editBtn);
    list.append(chip);
  }
}

const presetDialog = $('preset-dialog');
const presetNameInput = $('preset-name');
const presetDeleteBtn = $('preset-delete');
const presetDialogTitle = $('preset-dialog-title');
const presetSummary = $('preset-summary');

// Safari fallback for closedby="any".
if (!('closedBy' in HTMLDialogElement.prototype)) {
  const outside = (e, dialog) => {
    const r = dialog.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  };
  let pressedOutside = false;
  presetDialog.addEventListener('pointerdown', e => {
    pressedOutside = outside(e, presetDialog);
  });
  presetDialog.addEventListener('pointerup', e => {
    if (pressedOutside && outside(e, presetDialog)) presetDialog.close();
  });
}

function openPresetDialog(existing = null) {
  editingPresetId = existing ? existing.id : null;
  presetDialogTitle.textContent = existing ? 'Edit Preset' : 'Save Preset';
  presetSummary.textContent = summarizeMix(existing ?? values);
  presetNameInput.value = existing ? existing.name : '';
  presetDeleteBtn.hidden = !existing;
  presetDialog.returnValue = '';
  presetDialog.showModal();
  presetNameInput.focus();
  presetNameInput.select();
}

$('save-preset').addEventListener('click', () => openPresetDialog(null));

presetDialog.addEventListener('close', () => {
  const action = presetDialog.returnValue;
  presetDialog.returnValue = '';
  if (action === 'delete' && editingPresetId) {
    presets = presets.filter(p => p.id !== editingPresetId);
    persistPresets();
    renderPresets();
    updateMediaMetadata();
  } else if (action === 'save') {
    const name = presetNameInput.value.trim().slice(0, 24);
    if (!name) return;
    if (editingPresetId) {
      presets = presets.map(p => (p.id === editingPresetId ? { ...p, name } : p));
    } else {
      const id = crypto.randomUUID ? crypto.randomUUID() : String(Date.now());
      presets.push({
        id,
        name,
        white: values.white,
        pink: values.pink,
        brown: values.brown,
        green: values.green,
        warmth: values.warmth
      });
    }
    persistPresets();
    renderPresets();
    updateMediaMetadata();
  }
  editingPresetId = null;
});

// Silent WAV keepalive + Media Session for Pixel lock-screen & Bluetooth stability.
function ensureKeepaliveAudio() {
  if (keepaliveAudio) return keepaliveAudio;
  const sampleRate = 8000;
  const dataSize = sampleRate;
  const buffer = new ArrayBuffer(44 + dataSize);
  const view = new DataView(buffer);
  const writeStr = (offset, str) => {
    for (let i = 0; i < str.length; i++) view.setUint8(offset + i, str.charCodeAt(i));
  };
  writeStr(0, 'RIFF');
  view.setUint32(4, 36 + dataSize, true);
  writeStr(8, 'WAVE');
  writeStr(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  writeStr(36, 'data');
  view.setUint32(40, dataSize, true);
  new Uint8Array(buffer, 44).fill(128);

  const blob = new Blob([buffer], { type: 'audio/wav' });
  keepaliveUrl = URL.createObjectURL(blob);
  keepaliveAudio = document.createElement('audio');
  keepaliveAudio.src = keepaliveUrl;
  keepaliveAudio.loop = true;
  keepaliveAudio.playsInline = true;
  keepaliveAudio.volume = 0.001;

  keepaliveAudio.addEventListener('pause', () => {
    if (keepaliveAudio.paused) pausePlayback();
  });
  return keepaliveAudio;
}

function updateMediaMetadata() {
  if (!('mediaSession' in navigator)) return;
  const activePreset = presets.find(presetMatchesCurrent);
  const dominant = COLORS
    .map(c => ({ c, v: values[c] }))
    .sort((a, b) => b.v - a.v)[0];
  const fallbackTitle = dominant && dominant.v > 0
    ? `${dominant.c[0].toUpperCase()}${dominant.c.slice(1)} Blend`
    : 'Silence';

  navigator.mediaSession.metadata = new MediaMetadata({
    title: activePreset ? activePreset.name : fallbackTitle,
    artist: 'Rainbow Noise',
    album: 'rainbowfetch',
    artwork: [
      { src: './icon-192.png', sizes: '192x192', type: 'image/png' },
      { src: './icon-512.png', sizes: '512x512', type: 'image/png' }
    ]
  });
}

function setMediaPlaybackState(state) {
  if ('mediaSession' in navigator) {
    navigator.mediaSession.playbackState = state;
  }
}

if ('mediaSession' in navigator) {
  // Media play events can also come from devices. Start and resume from the panel.
  navigator.mediaSession.setActionHandler('play', () => {});
  navigator.mediaSession.setActionHandler('pause', pausePlayback);
  navigator.mediaSession.setActionHandler('stop', () => {
    if (context) {
      stopPlayback();
    }
  });
}

// Live VU needle animation (paused when tab hidden to save battery).
function startVuLoop() {
  if (vuRafId) return;
  const needle = $('vu-needle');
  const tick = () => {
    if (document.hidden || !context || context.state !== 'running') {
      vuTargetDeg = VU_REST;
    }
    const coeff = vuTargetDeg > vuCurrentDeg ? 0.28 : 0.1;
    vuCurrentDeg += (vuTargetDeg - vuCurrentDeg) * coeff;
    needle.style.transform = `rotate(${vuCurrentDeg.toFixed(2)}deg)`;

    if (!document.hidden && (context?.state === 'running' || Math.abs(vuCurrentDeg - VU_REST) > 0.15)) {
      vuRafId = requestAnimationFrame(tick);
    } else {
      vuRafId = 0;
    }
  };
  vuRafId = requestAnimationFrame(tick);
}

function setVuFromRms(rms) {
  const db = 20 * Math.log10(Math.max(rms, 1e-4)) - VU_REFERENCE_DBFS;
  const [minimum, rest] = VU_SCALE[0];
  const [maximum, full] = VU_SCALE.at(-1);
  if (db <= minimum) {
    vuTargetDeg = rest;
  } else if (db >= maximum) {
    vuTargetDeg = full;
  } else {
    const upper = VU_SCALE.findIndex(([level]) => db <= level);
    const [low, lowAngle] = VU_SCALE[upper - 1];
    const [high, highAngle] = VU_SCALE[upper];
    vuTargetDeg = lowAngle + (db - low) / (high - low) * (highAngle - lowAngle);
  }
  startVuLoop();
}

document.addEventListener('visibilitychange', () => {
  source?.port.postMessage({ type: 'meter', enabled: !document.hidden });
  if (document.hidden) {
    stopTimerTicker();
  } else {
    if (context?.state === 'running') {
      startVuLoop();
      if (timerEndMs > 0) {
        startTimerTicker();
        updateTimerDisplay();
      }
    }
  }
});

// Transport lifecycle.
function fadeIn() {
  const now = context.currentTime;
  muteOutput(now);
  gain.gain.linearRampToValueAtTime(1, now + FADE_IN_SECONDS);
  resumeRequired = false;
}

function muteOutput(now = context.currentTime) {
  if (!gain) return;
  gain.gain.cancelScheduledValues(now);
  gain.gain.setValueAtTime(0, now);
}

function pausePlayback() {
  if (!context || context.state === 'closed') return;
  resumeRequired = true;
  muteOutput();
  keepaliveAudio?.pause();
  if (context.state !== 'suspended') context.suspend().catch(() => {});
  updateTransportUI();
}

function updateTransportUI() {
  const playBtn = $('play');
  const playLabel = $('play-label');
  const statusEl = $('status');
  const lamp = $('pilot-lamp');

  if (!context || context.state === 'closed') {
    statusEl.textContent = 'STANDBY';
    playLabel.textContent = 'START';
    playBtn.setAttribute('aria-pressed', 'false');
    lamp.dataset.state = 'stopped';
    setMediaPlaybackState('none');
    vuTargetDeg = VU_REST;
    startVuLoop();
    return;
  }

  if (context.state === 'running' && !resumeRequired) {
    statusEl.textContent = 'ACTIVE';
    playLabel.textContent = 'STOP';
    playBtn.setAttribute('aria-pressed', 'true');
    lamp.dataset.state = 'playing';
    setMediaPlaybackState('playing');
    startVuLoop();
  } else {
    statusEl.textContent = 'PAUSED BY DEVICE';
    playLabel.textContent = 'RESUME';
    playBtn.setAttribute('aria-pressed', 'false');
    lamp.dataset.state = 'paused';
    setMediaPlaybackState('paused');
    vuTargetDeg = VU_REST;
    startVuLoop();
  }
}

async function closeAudio() {
  const old = context;
  context = null;
  source = null;
  gain = null;
  resumeRequired = false;
  stopTimerTicker();
  timerEndMs = 0;
  keepaliveAudio?.pause();
  if (old && old.state !== 'closed') {
    await old.close();
  }
  updateTimerDisplay();
}

async function stopPlayback() {
  if (busy || !context) return;
  busy = true;
  $('play').disabled = true;
  try {
    if (context.state === 'running' && gain) {
      const now = context.currentTime;
      gain.gain.cancelAndHoldAtTime(now);
      gain.gain.linearRampToValueAtTime(0, now + 0.08);
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    await closeAudio();
    updateTransportUI();
  } finally {
    busy = false;
    $('play').disabled = false;
  }
}

async function togglePlayback() {
  if (busy) return;
  if (context?.state === 'running' && !resumeRequired) return stopPlayback();
  busy = true;
  $('play').disabled = true;
  try {
    if (context) {
      if (timerEndMs && timerEndMs <= Date.now()) {
        await handleTimerExpired();
        return;
      }
      muteOutput();
      ensureKeepaliveAudio().play().catch(() => {});
      await context.resume();
      syncRemainingTimerToWorklet();
      if (context?.state === 'running') fadeIn();
      if (timerEndMs > 0) startTimerTicker();
      updateTransportUI();
    } else {
      if (!window.isSecureContext || !window.AudioContext) {
        throw Error('Open on HTTPS or localhost.');
      }
      ensureKeepaliveAudio().play().catch(() => {});
      context = new AudioContext();
      await context.resume();
      if (!context.audioWorklet) {
        throw Error('AudioWorklet not supported.');
      }
      await context.audioWorklet.addModule('./worklet.mjs');
      const seed = crypto.getRandomValues(new Uint32Array(1))[0];
      source = new AudioWorkletNode(context, 'rainbow-noise', {
        numberOfInputs: 0,
        numberOfOutputs: 1,
        outputChannelCount: [1],
        processorOptions: {
          seed,
          controls: values,
          meterEnabled: !document.hidden
        }
      });
      gain = context.createGain();
      gain.gain.value = 0;
      source.connect(gain).connect(context.destination);
      if (context.state === 'running') fadeIn();

      const active = context;
      source.port.onmessage = e => {
        if (context !== active) return;
        const msg = e.data;
        if (!msg) return;
        if (msg.type === 'meter') {
          setVuFromRms(msg.rms);
        } else if (msg.type === 'timer-ended') {
          handleTimerExpired();
        }
      };

      source.onprocessorerror = async () => {
        if (context === active) {
          await closeAudio();
          updateTransportUI();
          $('status').textContent = 'AUDIO ERROR · RETRY';
        }
      };

      context.onstatechange = () => {
        if (context !== active) return;
        if (active.state === 'interrupted' || active.state === 'suspended') {
          pausePlayback();
        } else {
          updateTransportUI();
        }
      };

      if (TIMER_MINUTES[timerStep] > 0) {
        armWorkletTimer();
      }
      updateMediaMetadata();
      updateTransportUI();
    }
  } catch (error) {
    await closeAudio();
    updateTransportUI();
    $('status').textContent = error.message;
  } finally {
    busy = false;
    $('play').disabled = false;
  }
}

$('play').addEventListener('click', event => {
  if (event.isTrusted) togglePlayback();
});

window.addEventListener('pagehide', () => {
  if (!context) return;
  muteOutput();
  closeAudio().catch(() => {});
  updateTransportUI();
});

// Initial UI sync & offline Service Worker registration.
updateControlsUI();
updateTransportUI();

if ('serviceWorker' in navigator && window.isSecureContext) {
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('./sw.js').catch(() => {});
  });
}
