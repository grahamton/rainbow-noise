# Repository Guidelines

## Project Structure & Module Organization

Rainbow Noise is a static Web Audio app. All source files and tests live at the repository root. There is no build step or bundled audio.

- `index.html` and `style.css` define the page and control styling. `app.mjs` handles presets, sliders, and Play/Stop/Resume.
- `worklet.mjs` registers the `rainbow-noise` AudioWorklet processor and passes controls and output buffers to `dsp.mjs`.
- `dsp.mjs` generates seeded mono audio and preserves filter, random, and control state across render calls. `test.mjs` exercises that engine directly in Node. `README.md` covers playback setup and device checks.

## Build, Test, and Development Commands

- From the root, run `py -3 -m http.server 8000 --bind 127.0.0.1` on Windows or `python3 -m http.server 8000 --bind 127.0.0.1` on macOS or Linux. Open `http://localhost:8000` in a browser with AudioWorklet support. For testing on another device, serve on that device's localhost or use trusted HTTPS.
- Run `node test.mjs` for the DSP checks. The script uses Node's built-in `node:assert/strict` and requires no dependency installation.

## Coding Style & Naming Conventions

Use native `.mjs` modules, two-space JavaScript indentation, camelCase for variables and functions, and PascalCase for classes. Match surrounding formatting. No formatter or linter is configured. Keep DOM and transport code in `app.mjs` and DSP independent of browser APIs. Keep control names and defaults aligned between the UI and engine, and pass normalized values from 0 to 1.

## Testing Guidelines

Add DSP regression checks to `test.mjs` with fixed seeds. The suite checks spectral shape, finite and bounded samples, and equivalence between continuous and 128-frame renders at 44.1, 48, and 96 kHz. For UI or transport changes, manually try playback, presets, sliders, and stopping in the browser. For mobile background playback or Bluetooth routing, follow the Pixel checks in `README.md` and record the browser, OS, and output device.

## Commit & Pull Request Guidelines

Use a short, imperative commit subject such as `Preserve playback state after resume`. In a pull request, summarize the behavior change, link the issue if one exists, and list the automated and manual checks you ran. Include a screenshot for visible UI changes and device observations for playback changes.
