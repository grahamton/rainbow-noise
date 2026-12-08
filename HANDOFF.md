# Rainbow Noise — Handoff for Cloudflare & Next Steps

## Current State

Rainbow Noise v1 is implemented and committed on `main` (`af081df` baseline spike, `3969890` v1 PWA and vintage panel):

- **DSP Engine (`dsp.mjs`)**: Strictly mono, deterministic `Mulberry32` PRNG (`u32` wraparound), `f64` filter states, zero browser dependencies. Supports four loudness-matched colors (**White**, **Pink**, **Brown**, **Green**), **Warmth** (`130 Hz` band-pass), perceptual `volume * volume` curve (default `0.35`), and constructor initial-control snap. Drift was removed.
- **AudioWorklet (`worklet.mjs`)**: Passes initial controls to `Noise`, executes sample-accurate Sleep Timer countdowns with a 30-second linear fade-out on the audio thread, and sends ~20 Hz RMS meter readings only while the page is visible.
- **Vintage Control Panel UI & Mobile Hardening (`index.html`, `style.css`, `app.mjs`)**:
  - 100% self-contained vintage enamel instrument faceplate (no external fonts, CDNs, or analytics) with corner screws, 4-band rainbow inlay, engraved `rainbowfetch.com` links, live SVG analog VU meter, jewel pilot lamp, **POWER** switch, and **NIGHT** dimmer toggle (`<meta name="color-scheme">` + `light-dark()` + FOUC script).
  - 4 vertical channel faders (`White`, `Pink`, `Brown`, `Green`) with **SOLO** buttons; 3 fluted rotary controls (`VOLUME`, `WARMTH`, stepped `SLEEP TIMER` `OFF/15/30/60/90` + `MM:SS` countdown); `localStorage` auto-save; custom presets modal (`<dialog>`, saving spectrum + warmth independently of Volume and Timer).
  - `navigator.mediaSession` metadata/actions + in-memory silent PCM WAV `<audio loop>` keepalive (with `pause` listener suspending `AudioContext` on Bluetooth disconnect) + smooth 120 ms Play/Resume gain ramps.
- **PWA & Cloudflare Static Assets**:
  - `manifest.webmanifest`, `icon.svg`, `icon-192.png`, `icon-512.png`, and `sw.js` (network-first with offline cache fallback, `CACHE = 'rainbow-noise-v2'`).
  - `wrangler.jsonc` (`assets.directory: "./"`, `not_found_handling: "none"`), `.assetsignore`, `_headers`, `.gitignore`.
- **Verification**:
  - `node test.mjs` passed across `44100`, `48000`, and `96000 Hz` (spectra, cross-color RMS within `±2.5 dB`, Warmth boost, `volume^2` curve, zero silence, startup snap, 128-frame equivalence, and 48 kHz golden samples `-0.012928895` / `0.025204387`).
  - Browser QA on `http://localhost:8000` passed with zero console/network errors across desktop (`1280×800`) and mobile (`412×915`), covering playback, VU needle, faders/Solo, rotary controls/Timer, Night toggle + reload persistence, and custom preset Save/Apply/Rename/Delete.

---

## Cloudflare Deployment Tasks

1. **Check Wrangler & Auth**:
   - Run `npx wrangler whoami` (or `npx wrangler login` if unauthenticated).
2. **Confirm Target Route / Domain with User**:
   - All asset, manifest, and Service Worker paths use relative `./`, so deployment works unchanged on:
     - Default `*.workers.dev` URL,
     - A custom subdomain (e.g. `noise.rainbowfetch.com`), or
     - A subpath (e.g. `rainbowfetch.com/noise`).
   - Note: If deploying to a **subpath** like `rainbowfetch.com/noise` behind a parent router, verify `_headers` rules (currently `/sw.js` targets root `/sw.js`) and `manifest.webmanifest` scope match how requests hit this Worker.
   - Add `routes` / `custom_domain` to `wrangler.jsonc` if binding directly to `rainbowfetch.com` or a subdomain.
3. **Preview & Deploy**:
   - Preview locally via Wrangler: `npx wrangler dev`
   - Deploy: `npx wrangler deploy`
4. **Verify Live HTTPS Deployment**:
   - Confirm excluded dev/test/doc files return `404`: `/test.mjs`, `/README.md`, `/AGENTS.md`, `/HANDOFF.md`, `/wrangler.jsonc`, `/.assetsignore`.
   - Confirm `/sw.js` returns `Cache-Control: no-cache` and `/*` returns `X-Content-Type-Options: nosniff` and `Referrer-Policy: same-origin`.
   - Confirm PWA installability and offline / Airplane Mode reload on HTTPS.

---

## Post-Deploy & Future Next Steps

1. **Pixel & Bluetooth Hardware Verification** (see `README.md`):
   - Test on Pixel over HTTPS (both built-in speaker and paired Bluetooth speaker):
     - 30+ minute lock-screen playback stability.
     - Lock-screen `MediaSession` Play/Pause/Stop controls and OS media output switcher.
     - Bluetooth disconnect safely pausing audio rather than routing loudly to the phone speaker, followed by smooth **RESUME**.
     - Sleep Timer completing its 30-second fade-out while the screen is locked.
2. **Rainbowfetch Integration**:
   - Add the link to the deployed Rainbow Noise URL from `rainbowfetch.com`'s "tools & web gizmos" section once live.
3. **Future Rust Port**:
   - Keep `dsp.mjs` as the canonical reference: preserve `u32` Mulberry32 wraparound arithmetic, `f64` filter delay states and closed-form pink scaling, and validate against `test.mjs` spectral assertions and 48 kHz golden samples within `~1e-5` floating-point tolerance.
