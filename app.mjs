import { DEFAULT_CONTROLS } from './dsp.mjs';
import { mixHash, parseMix } from './share.mjs';
import { createPlaybackLog } from './log.mjs';

const $ = id => document.getElementById(id);

const COLORS = ['white', 'pink', 'brown', 'green'];
const TIMER_MINUTES = [0, 15, 30, 60, 90];
const FADE_SECONDS = 30;
const FADE_IN_SECONDS = 5;
const STATE_KEY = 'rainbow-noise-state-v1';
const PRESETS_KEY = 'rainbow-noise-presets-v1';
const FONT_KEY = 'rainbow-noise-font';
const FONTS = ['figtree', 'opendyslexic', 'atkinson', 'system'];

const values = loadSavedState();
const log = createPlaybackLog();
let presets = loadPresets();
let timerStep = 0;
let timerEndMs = 0;
let timerInterval = null;
let editingPresetId = null;

let context = null;
let source = null;
let gain = null;
let busy = false;
let timerDone = false;
let failure = '';
let resumeRequired = false;
let keepaliveUrl = null;
let keepaliveAudio = null;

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

// The loudest colour, the first of them in a tie. It tints the page.
function strongest() {
  return COLORS.reduce((best, k) => (values[k] > values[best] ? k : best), COLORS[0]);
}

function capitalise(word) {
  return word[0].toUpperCase() + word.slice(1);
}

function mediaTitle() {
  const preset = presets.find(presetMatchesCurrent);
  if (preset) return preset.name;
  const color = strongest();
  return values[color] > 0 ? `${capitalise(color)} Blend` : 'Silence';
}

// As the Windows app names it: a preset, a colour on its own, or the blend.
function screenTitle() {
  const audible = COLORS.filter(k => Math.round(values[k] * 100) > 0);
  if (!presets.some(presetMatchesCurrent) && audible.length === 1) return `${capitalise(audible[0])} noise`;
  return mediaTitle();
}

function updateControlsUI() {
  for (const key of [...COLORS, 'warmth', 'volume']) {
    const input = $(key);
    const pct = Math.round(values[key] * 100);
    input.value = String(pct);
    input.style.setProperty('--fill', `${pct}%`);
    input.setAttribute('aria-valuetext', `${pct}%`);
    input.nextElementSibling.textContent = `${pct}%`;
  }

  for (const button of document.querySelectorAll('[data-solo]')) {
    const solo = COLORS.every(k => Math.round(values[k] * 100) === (k === button.dataset.solo ? 100 : 0));
    button.setAttribute('aria-pressed', String(solo));
  }
  for (const button of document.querySelectorAll('[data-timer-step]')) {
    button.setAttribute('aria-pressed', String(Number(button.dataset.timerStep) === timerStep));
  }

  document.body.dataset.color = strongest();
  $('theme-color').content = getComputedStyle(document.body).getPropertyValue('--bg').trim();
  $('tab-mix').textContent = `Warmth ${Math.round(values.warmth * 100)}%`;
  $('tab-timer').textContent = timerStep === 0 ? 'Off' : `${TIMER_MINUTES[timerStep]} min`;

  renderPresets();
  updateStatus();
  persistState();
  source?.port.postMessage({ type: 'controls', values });
  updateMediaMetadata();
}

for (const key of [...COLORS, 'warmth', 'volume']) {
  $(key).addEventListener('input', event => {
    values[key] = Number(event.target.value) / 100;
    updateControlsUI();
  });
}

for (const button of document.querySelectorAll('[data-solo]')) {
  button.addEventListener('click', () => {
    for (const k of COLORS) {
      values[k] = k === button.dataset.solo ? 1 : 0;
    }
    updateControlsUI();
  });
}

for (const button of document.querySelectorAll('[data-timer-step]')) {
  button.addEventListener('click', () => {
    timerDone = false;
    setTimerStep(Number(button.dataset.timerStep));
  });
}

// The line under the title. Changes of state are also announced once, so that a
// screen reader is not read the countdown every second.
function playbackState() {
  if (!context || context.state === 'closed') return 'stopped';
  return context.state === 'running' && !resumeRequired ? 'playing' : 'paused';
}

function countdown() {
  if (!timerEndMs || !context) return '';
  const total = Math.ceil(Math.max(0, timerEndMs - Date.now()) / 1000);
  const mm = String(Math.floor(total / 60)).padStart(2, '0');
  const ss = String(total % 60).padStart(2, '0');
  return `${mm}:${ss}`;
}

function updateStatus() {
  const state = playbackState();
  const minutes = TIMER_MINUTES[timerStep];
  const left = countdown();
  let word = 'Ready';
  if (failure) {
    word = failure;
  } else if (state === 'paused') {
    word = 'Paused';
  } else if (state === 'playing') {
    if (COLORS.every(k => Math.round(values[k] * 100) === 0)) word = 'Raise a noise fader to hear playback';
    else word = left && timerEndMs - Date.now() <= FADE_SECONDS * 1000 ? 'Fading out' : 'Playing';
  } else if (timerDone) {
    word = 'Timer done';
  }

  let line = word;
  if (word === 'Playing' && left) line = `Playing · stops in ${left}`;
  if (word === 'Ready' && minutes > 0) line = `Ready · ${minutes} min timer`;

  $('title').textContent = screenTitle();
  $('status').textContent = line;
  if ($('announce').textContent !== word) $('announce').textContent = word;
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
  $('timer-readout').textContent = countdown() || '--:--';
  updateStatus();
  if (timerEndMs && context?.state === 'running' && Date.now() >= timerEndMs) {
    handleTimerExpired();
  }
}

async function handleTimerExpired() {
  timerEndMs = 0;
  stopTimerTicker();
  timerDone = true;
  log.record('timer ended');
  await closeAudio();
  updateTransportUI();
}

function renderLog() {
  const output = $('log-output');
  output.textContent = log.format() || 'No events recorded yet.';
  output.scrollTop = output.scrollHeight;
}

let logStatusTimer = null;
let lastLogMessage = '';

function reportLogStatus(text) {
  const status = $('log-status');
  clearTimeout(logStatusTimer);
  let message = text;
  if (message === lastLogMessage) message += '\u00A0';
  lastLogMessage = message;
  status.textContent = '';
  requestAnimationFrame(() => {
    status.textContent = message;
  });
  logStatusTimer = setTimeout(() => {
    status.textContent = '';
  }, 2000);
}

for (const [buttonId, dialogId] of [['open-about', 'about-dialog'], ['open-font', 'font-dialog']]) {
  $(buttonId).addEventListener('click', () => {
    if (dialogId === 'about-dialog') renderLog();
    $(dialogId).showModal();
  });
  $(dialogId).addEventListener('close', () => {
    if (dialogId === 'about-dialog') {
      $('log-panel').open = false;
      clearTimeout(logStatusTimer);
      $('log-status').textContent = '';
    }
    $(buttonId).focus();
  });
}

$('log-panel').addEventListener('toggle', () => {
  if ($('log-panel').open) renderLog();
});

$('copy-log').addEventListener('click', async () => {
  const text = log.format();
  if (!text) {
    reportLogStatus('Nothing to copy');
    return;
  }
  try {
    await navigator.clipboard.writeText(text);
    reportLogStatus('Copied');
  } catch {
    reportLogStatus('Copy failed');
  }
});

$('clear-log').addEventListener('click', () => {
  log.clear();
  renderLog();
  reportLogStatus('Cleared');
});

// Font choice. The page's head applies the saved one before anything is drawn.
const savedFont = document.documentElement.dataset.font;
for (const radio of document.querySelectorAll('input[name="font"]')) {
  radio.checked = radio.value === (FONTS.includes(savedFont) ? savedFont : FONTS[0]);
  radio.addEventListener('change', () => {
    document.documentElement.dataset.font = radio.value;
    try {
      localStorage.setItem(FONT_KEY, radio.value);
    } catch {}
  });
}

// Past this width the tools are always open, so a sheet left open is closed.
const wide = window.matchMedia('(min-width: 900px)');
wide.addEventListener('change', event => {
  if (!event.matches || !CSS.supports('selector(:popover-open)')) return;
  for (const sheet of document.querySelectorAll('.sheet:popover-open')) sheet.hidePopover();
});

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
  return [...COLORS, 'warmth']
    .map(k => `${capitalise(k)} ${Math.round(src[k] * 100)}%`)
    .join(' · ');
}

function renderPresets() {
  const list = $('preset-list');
  const focused = list.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  list.replaceChildren();
  for (const preset of presets) {
    const chip = document.createElement('div');
    chip.className = 'preset';
    const active = presetMatchesCurrent(preset);
    chip.classList.toggle('active', active);

    const applyBtn = document.createElement('button');
    applyBtn.type = 'button';
    applyBtn.textContent = preset.name;
    applyBtn.dataset.key = `apply-${preset.id}`;
    applyBtn.setAttribute('aria-pressed', String(active));
    applyBtn.addEventListener('click', () => {
      for (const k of [...COLORS, 'warmth']) values[k] = preset[k];
      updateControlsUI();
    });

    const editBtn = document.createElement('button');
    editBtn.type = 'button';
    editBtn.dataset.key = `edit-${preset.id}`;
    editBtn.setAttribute('aria-label', `Edit preset ${preset.name}`);
    editBtn.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 20h4L19 9l-4-4L4 16z"/></svg>';
    editBtn.addEventListener('click', () => openPresetDialog(preset));

    chip.append(applyBtn, editBtn);
    list.append(chip);
  }
  // The list is rebuilt, so put the keyboard back where it was.
  if (focused) list.querySelector(`[data-key="${CSS.escape(focused)}"]`)?.focus();
  $('tab-presets').textContent = `${presets.length} saved`;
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

// Opening a dialog closes the sheet on a narrow screen. It comes back afterwards.
let sheetToRestore = null;

function openPresetDialog(existing = null) {
  sheetToRestore = CSS.supports('selector(:popover-open)') && $('sheet-presets').matches(':popover-open')
    ? $('sheet-presets')
    : null;
  editingPresetId = existing ? existing.id : null;
  presetDialogTitle.textContent = existing ? 'Edit preset' : 'Save preset';
  presetSummary.textContent = summarizeMix(existing ?? values);
  presetNameInput.value = existing ? existing.name : '';
  presetDeleteBtn.hidden = !existing;
  $('preset-update').hidden = !existing || presetMatchesCurrent(existing);
  $('preset-current').textContent = `Now: ${summarizeMix()}`;
  presetDialog.returnValue = '';
  presetDialog.showModal();
  presetNameInput.focus();
  presetNameInput.select();
}

$('save-preset').addEventListener('click', () => openPresetDialog(null));

presetDialog.addEventListener('close', () => {
  if (sheetToRestore && !wide.matches) {
    document.querySelector('button[popovertarget="sheet-presets"]:not(.close)').focus();
    sheetToRestore.showPopover();
    $('save-preset').focus();
  }
  sheetToRestore = null;
  const action = presetDialog.returnValue;
  presetDialog.returnValue = '';
  if (action === 'delete' && editingPresetId) {
    presets = presets.filter(p => p.id !== editingPresetId);
    persistPresets();
    renderPresets();
    updateStatus();
    updateMediaMetadata();
  } else if (action === 'save' || action === 'update') {
    const name = presetNameInput.value.trim().slice(0, 24);
    if (!name) return;
    const { volume, ...mix } = values;
    if (editingPresetId) {
      const changes = action === 'update' ? { name, ...mix } : { name };
      presets = presets.map(p => (p.id === editingPresetId ? { ...p, ...changes } : p));
    } else {
      const id = crypto.randomUUID ? crypto.randomUUID() : String(Date.now());
      presets.push({ id, name, ...mix });
    }
    persistPresets();
    renderPresets();
    updateStatus();
    updateMediaMetadata();
  }
  editingPresetId = null;
});

// Sharing. The mix travels in the link itself; no server sees it.
async function shareMix() {
  const url = new URL(mixHash(values), location.origin + location.pathname).href;
  const note = $('share-note');
  const link = $('share-link');
  note.textContent = '';
  link.hidden = true;
  if (navigator.share) {
    try {
      await navigator.share({ title: `Rainbow Noise: ${screenTitle()}`, url });
      return;
    } catch (error) {
      if (error.name === 'AbortError') return;
    }
  }
  try {
    await navigator.clipboard.writeText(url);
    note.textContent = 'Link copied.';
  } catch {
    note.textContent = 'Copy this link:';
    link.value = url;
    link.hidden = false;
    link.select();
  }
}

$('share-mix').addEventListener('click', shareMix);

// Opening a shared link sets the sliders. It never starts playback.
function loadSharedMix() {
  const mix = parseMix(location.hash);
  if (!mix) return;
  Object.assign(values, mix);
  history.replaceState(null, '', location.pathname + location.search);
  updateControlsUI();
  $('announce').textContent = 'Shared mix loaded';
}

window.addEventListener('hashchange', loadSharedMix);

// Install button, offered only where the browser says the app can be installed.
let installPrompt = null;

window.addEventListener('beforeinstallprompt', event => {
  event.preventDefault();
  installPrompt = event;
  $('install').hidden = false;
});

$('install').addEventListener('click', async () => {
  const prompt = installPrompt;
  installPrompt = null;
  $('install').hidden = true;
  await prompt?.prompt();
});

window.addEventListener('appinstalled', () => {
  $('install').hidden = true;
});

// An app shortcut such as ?timer=30 sets the timer. It never starts playback.
function loadShortcutTimer() {
  const step = TIMER_MINUTES.indexOf(Number(new URLSearchParams(location.search).get('timer')));
  if (step > 0) setTimerStep(step);
}

// Silent WAV keepalive + Media Session for Pixel lock-screen & Bluetooth stability.
function ensureKeepaliveAudio() {
  if (keepaliveAudio) return keepaliveAudio;
  const sampleRate = 8000;
  const dataSize = sampleRate * 10; // Chrome on Android ignores very short media.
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
    if (keepaliveAudio.paused) pausePlayback(`keepalive paused (ctx=${context?.state ?? 'none'})`);
  });
  keepaliveAudio.addEventListener('error', () => {
    log.record(`keepalive error ${keepaliveAudio.error?.code ?? 'unknown'}`);
  });
  keepaliveAudio.addEventListener('ended', () => {
    log.record('keepalive ended');
  });
  return keepaliveAudio;
}

function startKeepalive() {
  ensureKeepaliveAudio().play().catch(err => {
    log.record(`keepalive play failed: ${err?.name || err}`);
  });
}

function updateMediaMetadata() {
  if (!('mediaSession' in navigator)) return;
  navigator.mediaSession.metadata = new MediaMetadata({
    title: mediaTitle(),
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
  navigator.mediaSession.setActionHandler('play', () => {
    log.record(`media-session play ignored (ctx=${context?.state ?? 'none'})`);
  });
  navigator.mediaSession.setActionHandler('pause', () => pausePlayback('media-session pause'));
  navigator.mediaSession.setActionHandler('stop', () => {
    if (context) {
      stopPlayback('media-session stop');
    }
  });
}

document.addEventListener('visibilitychange', () => {
  if (context) {
    log.record(document.hidden ? 'hidden' : `visible (ctx=${context.state}, keepalive=${keepaliveAudio?.paused ? 'paused' : 'playing'})`);
  }
  if (document.hidden) {
    stopTimerTicker();
  } else if (context?.state === 'running' && timerEndMs > 0) {
    startTimerTicker();
    updateTimerDisplay();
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

function pausePlayback(reason = 'paused') {
  if (!context || context.state === 'closed') return;
  const alreadyPaused = resumeRequired;
  resumeRequired = true;
  if (!alreadyPaused) {
    log.record(`paused: ${reason} (hidden=${document.hidden})`);
    log.setActive(false);
  }
  muteOutput();
  keepaliveAudio?.pause();
  if (context.state !== 'suspended') context.suspend().catch(() => {});
  updateTransportUI();
}

function updateTransportUI() {
  const state = playbackState();
  document.body.dataset.state = state;
  $('play').setAttribute('aria-label', { stopped: 'Start', playing: 'Stop', paused: 'Resume' }[state]);
  setMediaPlaybackState(state === 'stopped' ? 'none' : state);
  updateStatus();
}

async function closeAudio() {
  const old = context;
  context = null;
  source = null;
  gain = null;
  resumeRequired = false;
  stopTimerTicker();
  timerEndMs = 0;
  log.setActive(false);
  keepaliveAudio?.pause();
  if (old && old.state !== 'closed') {
    await old.close();
  }
  updateTimerDisplay();
}

async function stopPlayback(reason = 'stop') {
  if (busy || !context) return;
  busy = true;
  $('play').disabled = true;
  log.record(reason);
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
  timerDone = false;
  failure = '';
  try {
    if (context) {
      if (timerEndMs && timerEndMs <= Date.now()) {
        await handleTimerExpired();
        return;
      }
      log.record(`resume from ${context.state}`);
      muteOutput();
      startKeepalive();
      await context.resume();
      syncRemainingTimerToWorklet();
      if (context?.state === 'running') {
        fadeIn();
        log.setActive(true);
      }
      if (timerEndMs > 0) startTimerTicker();
      updateTransportUI();
    } else {
      if (!window.isSecureContext || !window.AudioContext) {
        throw Error('Open on HTTPS or localhost.');
      }
      log.record('start');
      startKeepalive();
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
          controls: values
        }
      });
      gain = context.createGain();
      gain.gain.value = 0;
      source.connect(gain).connect(context.destination);
      if (context.state === 'running') {
        fadeIn();
        log.record(`running ${context.sampleRate}Hz`);
        log.setActive(true);
      }

      const active = context;
      source.port.onmessage = e => {
        if (context !== active) return;
        const msg = e.data;
        if (!msg) return;
        if (msg.type === 'timer-ended') {
          handleTimerExpired();
        }
      };

      source.onprocessorerror = async () => {
        if (context === active) {
          log.record('worklet processor error');
          await closeAudio();
          failure = 'Audio error · press Play to retry';
          updateTransportUI();
        }
      };

      context.onstatechange = () => {
        if (context !== active) return;
        if (active.state === 'interrupted' || active.state === 'suspended') {
          pausePlayback(`context ${active.state} (keepalive=${keepaliveAudio?.paused ? 'paused' : 'playing'})`);
        } else {
          if (resumeRequired) {
            log.record(`context ${active.state} while paused (hidden=${document.hidden})`);
          }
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
    log.record(`start failed: ${error.message}`);
    await closeAudio();
    failure = error.message;
    updateTransportUI();
  } finally {
    busy = false;
    $('play').disabled = false;
  }
}

$('play').addEventListener('click', event => {
  if (event.isTrusted) togglePlayback();
});

$('stop').addEventListener('click', async () => {
  await stopPlayback();
  $('play').focus();
});

// Space plays and stops when nothing else has the keyboard. A focused button or
// slider keeps its own use of the key.
document.addEventListener('keydown', event => {
  if (event.code !== 'Space' || !event.isTrusted || event.repeat) return;
  if (event.ctrlKey || event.altKey || event.metaKey) return;
  if (event.target !== document.body && event.target !== document.documentElement) return;
  if (document.querySelector('dialog[open]')) return;
  if (CSS.supports('selector(:popover-open)') && document.querySelector('.sheet:popover-open')) return;
  event.preventDefault();
  togglePlayback();
});

window.addEventListener('pagehide', event => {
  if (!context) return;
  log.record(`pagehide (persisted=${event.persisted})`);
  muteOutput();
  closeAudio().catch(() => {});
  updateTransportUI();
});

// Initial UI sync & offline Service Worker registration.
log.checkUncleanExit();
const displayMode = window.matchMedia?.('(display-mode: standalone)').matches ? 'standalone' : 'browser';
log.record(`open ${displayMode} (${document.hidden ? 'hidden' : 'visible'})`);
updateControlsUI();
updateTransportUI();
loadSharedMix();
loadShortcutTimer();

// A new service worker waits until asked, and the page offers to reload for it.
function offerUpdate(worker) {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = 'Update ready · Reload';
  button.addEventListener('click', () => {
    navigator.serviceWorker.addEventListener('controllerchange', () => location.reload(), { once: true });
    worker.postMessage({ type: 'skip-waiting' });
  });
  $('update-bar').replaceChildren(button);
}

async function registerServiceWorker() {
  const registration = await navigator.serviceWorker.register('./sw.js');
  // With no controller this is the first install, not an update.
  const check = worker => {
    if (worker?.state === 'installed' && navigator.serviceWorker.controller) offerUpdate(worker);
  };
  check(registration.waiting);
  registration.addEventListener('updatefound', () => {
    const worker = registration.installing;
    worker.addEventListener('statechange', () => check(worker));
  });
  // An installed app can stay open for days.
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) registration.update().catch(() => {});
  });
}

if ('serviceWorker' in navigator && window.isSecureContext) {
  window.addEventListener('load', () => {
    registerServiceWorker().catch(() => {});
  });
}
