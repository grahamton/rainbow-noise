# Repository Guidelines

## Project Structure & Module Organization

Rainbow Noise is a zero-build static Web Audio PWA designed for deployment on Cloudflare Workers Static Assets. All source, PWA, and configuration files live at the repository root.

- `index.html` and `style.css` define the vintage enamel instrument panel layout, day/night color-scheme tokens, vertical faders, rotary controls, VU meter SVG, and native preset `<dialog>`.
- `app.mjs` handles UI controls, `localStorage` persistence, custom presets, Sleep Timer readout, VU animation, silent WAV keepalive, `MediaSession` integration, Service Worker registration, and Play/Stop/Resume transport.
- `worklet.mjs` registers the `rainbow-noise` AudioWorklet processor, runs audio-thread Sleep Timer fade-outs, reports visibility-gated RMS meter levels, and passes controls and output buffers to `dsp.mjs`.
- `dsp.mjs` generates deterministic seeded mono audio (White, Pink, Brown, Green, Warmth, perceptual Volume) with zero browser API dependencies, serving as the reference for a future Rust port.
- `test.mjs` exercises `dsp.mjs` directly in Node.
- `manifest.webmanifest`, `sw.js`, `icon.svg`, `icon-192.png`, and `icon-512.png` provide offline-first PWA support.
- `wrangler.jsonc`, `.assetsignore`, `_headers`, and `.gitignore` configure Cloudflare Workers Static Assets deployment and exclude dev/test files from publishing.
- `README.md` covers local setup, DSP/Rust reference details, Cloudflare deployment, and `docs/testing.md` has the Pixel device checks.

## Build, Test, and Development Commands

- From the root, run `py -3 -m http.server 8000 --bind 127.0.0.1` on Windows or `python3 -m http.server 8000 --bind 127.0.0.1` on macOS or Linux. Open `http://localhost:8000` in a browser with AudioWorklet support. For testing on another device, serve on that device's localhost or use trusted HTTPS.
- Run `node test.mjs` for the DSP checks. The script uses Node's built-in `node:assert/strict` and requires no dependency installation.
- Deploy to Cloudflare Workers Static Assets with `npx wrangler deploy`.

## Coding Style & Naming Conventions

Use native `.mjs` modules, two-space JavaScript indentation, camelCase for variables and functions, and PascalCase for classes. Match surrounding formatting. No formatter or linter is configured. Keep DOM, storage, and transport code in `app.mjs`, and keep `dsp.mjs` completely independent of browser APIs. Keep control names and defaults aligned between the UI and engine, and pass normalized values from `0` to `1`.

## Testing Guidelines

Add DSP regression checks to `test.mjs` with fixed seeds. The suite checks spectral shape, cross-color RMS balance, Warmth boost, perceptual volume taper, exact zero silence, startup-control snap, finite and bounded samples, deterministic 48 kHz golden output, and equivalence between continuous and 128-frame renders at 44.1, 48, and 96 kHz. For UI or transport changes, manually verify playback, solo buttons, faders, rotary knobs, Night dimmer, sleep timer, custom presets, and stopping in the browser. For mobile background playback or Bluetooth routing, follow the Pixel checks in `docs/testing.md` and record the browser, OS, and output device.

## Commit & Pull Request Guidelines

Use a short, imperative commit subject such as `Preserve playback state after resume`. In a pull request, summarize the behavior change, link the issue if one exists, and list the automated and manual checks you ran. Include a screenshot for visible UI changes and device observations for playback changes.
