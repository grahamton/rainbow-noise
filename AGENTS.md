# Repository Guidelines

## Project Structure & Module Organization

Rainbow Noise is a zero-build static Web Audio PWA designed for deployment on Cloudflare Workers Static Assets. The web app's source, PWA, and configuration files live at the repository root; the native Windows app lives in `native/` (see below).

- `index.html` and `style.css` define the one dark look shared with the Windows app, tinted by the loudest noise colour: the player, the Mix, Timer and Presets sheets (always open on wide screens), and the font, About and preset dialogs. `fonts/` holds the three bundled fonts and their licences.
- `app.mjs` handles UI controls, `localStorage` persistence, custom presets, Sleep Timer readout, font choice, silent WAV keepalive, `MediaSession` integration, Service Worker registration, and Play/Stop/Resume transport.
- `worklet.mjs` registers the `rainbow-noise` AudioWorklet processor, runs audio-thread Sleep Timer fade-outs, and passes controls and output buffers to `dsp.mjs`.
- `share.mjs` turns a mix into a link and back. `log.mjs` keeps a small local playback event log for troubleshooting overnight runs. `boot.js` applies the saved font before first paint.
- `analytics.mjs` loads OpenPanel on the public site only. It never sends the address's query or hash.
- `dsp.mjs` generates deterministic seeded mono audio (White, Pink, Brown, Green, Warmth, perceptual Volume) with zero browser API dependencies, serving as the reference for the Rust port in `native/noise-dsp`.
- `test.mjs` exercises `dsp.mjs` and `share.mjs` directly in Node.
- `manifest.webmanifest`, `sw.js`, `icon.svg`, `icon-192.png`, and `icon-512.png` provide offline-first PWA support.
- `wrangler.jsonc`, `.assetsignore`, `_headers`, and `.gitignore` configure Cloudflare Workers Static Assets deployment and exclude dev/test files from publishing.
- `README.md` covers local setup, DSP/Rust reference details, Cloudflare deployment, and `docs/testing.md` has the Pixel device checks.

## Native Windows App (`native/`)

A Cargo workspace (Rust 1.100+, MSVC) that is not part of the web deployment.

- `noise-dsp` is a dependency-free port of `dsp.mjs`. It must stay in parity: `tests/parity.rs` compares it with blocks from `tests/export-reference.mjs`.
- `rainbow-noise-app` is the Windows app: gpui-kit UI (`src/main.rs`) and cpal WASAPI audio (`src/player.rs`). The audio callback in `src/render.rs` never allocates, locks or does I/O.
- Settings and `events.log` live in `%APPDATA%\Rainbow Noise\`.

## Build, Test, and Development Commands

- From the root, run `py -3 -m http.server 8000 --bind 127.0.0.1` on Windows or `python3 -m http.server 8000 --bind 127.0.0.1` on macOS or Linux. Open `http://localhost:8000` in a browser with AudioWorklet support. For testing on another device, serve on that device's localhost or use trusted HTTPS.
- Run `node test.mjs` for the DSP checks. The script uses Node's built-in `node:assert/strict` and requires no dependency installation.
- Deploy to Cloudflare Workers Static Assets with `npx wrangler deploy`.
- From `native/`: `cargo test`, `cargo clippy --all-targets`, and `cargo fmt --check`. `.\verify.ps1 [minutes] [hours] [-NoLoad]` runs unattended audio checks (quit the running app first), and `.\package.ps1` builds the installer into `target\installer` (needs cargo-packager). Release builds need the Windows SDK `rc.exe` in `RC`; both scripts set it.

## Coding Style & Naming Conventions

Use native `.mjs` modules, two-space JavaScript indentation, camelCase for variables and functions, and PascalCase for classes. Match surrounding formatting. No formatter or linter is configured. Keep DOM, storage, and transport code in `app.mjs`, and keep `dsp.mjs` completely independent of browser APIs. Keep control names and defaults aligned between the UI and engine, and pass normalized values from `0` to `1`.

## Testing Guidelines

Add DSP regression checks to `test.mjs` with fixed seeds. The suite checks spectral shape, cross-color RMS balance, Warmth boost, perceptual volume taper, exact zero silence, startup-control snap, finite and bounded samples, deterministic 48 kHz golden output, and equivalence between continuous and 128-frame renders at 44.1, 48, and 96 kHz. The `_headers` content security policy refuses inline scripts and `style` attributes. Change `CACHE` in `sw.js` with every release. Keep the web app usable with forced colours, large text and a screen reader, and never let a choice rest on colour alone. For UI or transport changes, manually verify playback, solo buttons, sliders, the sheets on a narrow window, the font choice, sleep timer, custom presets, and stopping in the browser. For mobile background playback or Bluetooth routing, follow the Pixel checks in `docs/testing.md` and record the browser, OS, and output device.

## Commit & Pull Request Guidelines

Use a short, imperative commit subject such as `Preserve playback state after resume`. In a pull request, summarize the behavior change, link the issue if one exists, and list the automated and manual checks you ran. Include a screenshot for visible UI changes and device observations for playback changes.
