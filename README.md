# Rainbow Noise

Rainbow Noise is an offline-first Web Audio sound machine for sleep and focus, styled as a vintage enamel instrument panel ([rainbowfetch.com](https://rainbowfetch.com)). The web app is live at [noise.rainbowfetch.com](https://noise.rainbowfetch.com), and there is also a [Windows app](#windows-app).

## Local Run

- Windows — `py -3 -m http.server 8000 --bind 127.0.0.1`
- macOS and Linux — `python3 -m http.server 8000 --bind 127.0.0.1`

Open `http://localhost:8000` in a browser with AudioWorklet support. Press **POWER** to start, mix **White**, **Pink**, **Brown**, and **Green** via the channel faders (or press **SOLO** to isolate one color), shape low-end body with **WARMTH**, and dial **VOLUME** (default `35%`, perceptual square taper ≈ `12.25%` linear gain). Setting all four noise faders to `0%` outputs exact silence.

- **Night Dimmer (`NIGHT`)**: Shifts the enamel faceplate into a low-glare warm tungsten dark panel and persists your choice in `localStorage`.
- **Manual playback**: Press **START** or **RESUME** on the panel to fade in from silence over five seconds.
- **Sleep Timer**: Stepped rotary selector (`OFF`, `15m`, `30m`, `60m`, `90m`) with an audio-thread countdown and a 30-second linear fade-out before stopping cleanly.
- **Preset Memory**: Saves custom spectrum + warmth blends in `localStorage` without overwriting your current Volume or Sleep Timer.
- **Installable PWA**: Pre-caches all local assets via `sw.js` for offline / Airplane Mode playback.

## Sound Engine & Rust Reference

`dsp.mjs` owns the persistent mono generator state with zero browser API dependencies. Its only inputs are sample rate, a 32-bit seed, normalized `0..1` controls, and an output span:

- **PRNG**: Deterministic Mulberry32 using unsigned 32-bit wraparound arithmetic.
- **White**: Flat power density.
- **Pink**: 5-stage geometric one-pole filter bank (`24, 96, 384, 1536, 6144 Hz`) plus white feedthrough and an `18 Hz` DC blocker, normalized by its closed-form analytical RMS variance.
- **Brown**: `32 Hz` leaky integrator with an `18 Hz` DC blocker.
- **Green**: `500 Hz` constant-skirt biquad band-pass (`Q = 0.72`).
- **Warmth**: `130 Hz` biquad band-pass (`Q = 1.15`) blended into the output proportional to active noise mix.
- **Control Smoothing & Headroom**: `5 Hz` parameter smoothing (snapped cleanly to initial controls on construction), perceptual `volume * volume` curve, soft `tanh` saturation, and transport gain ramps.

For a future **Rust** implementation, preserve unsigned `u32` Mulberry32 wraparound, `f64` filter delay states and closed-form pink scaling, and cross-check against `dsp.mjs` and `test.mjs` within `~1e-5` floating-point tolerance (plus bit-level spectral parity across 44.1, 48, and 96 kHz).

## Cloudflare Deployment

Deploy directly as Cloudflare Workers Static Assets (zero build step, relative `./` paths):

```sh
npx wrangler deploy
```

`.assetsignore` excludes development, test, and documentation files (`test.mjs`, `README.md`, `AGENTS.md`, `wrangler.jsonc`) from published assets, and `_headers` configures `no-cache` for `sw.js` alongside security headers.

## Windows App

A native Rust version lives in `native/`, with its own dark design. `noise-dsp` is a port of `dsp.mjs`, and `rainbow-noise-app` is the app: it keeps playing from the tray, answers media keys, and saves settings and a playback log in `%APPDATA%\Rainbow Noise`.

It needs Rust 1.100 or later (MSVC) and the Windows SDK. From `native/`:

```powershell
cargo run -p rainbow-noise-app   # run it
cargo test                       # test it
.\verify.ps1                     # long-run audio checks; quit the app first
```

To build the installer, install [cargo-packager](https://github.com/crabnebula-dev/cargo-packager) once, then run the script. It writes a per-user setup to `native/target/installer/`. The installer is unsigned, so Windows will warn before running it.

```powershell
cargo install cargo-packager --locked
.\package.ps1
```

## Verification

Run the DSP regression suite:

```sh
node test.mjs
```

It verifies spectral shape (`125, 500, 1000, 2000, 4000 Hz`), cross-color RMS loudness balance (`±2.5 dB`), Warmth low-end boost, perceptual volume taper, exact zero silence, startup-control snap, finite/bounded samples, 128-frame vs. continuous equivalence at 44.1, 48, and 96 kHz, and deterministic 48 kHz golden sample values.

### Pixel & Bluetooth Check

On a Pixel, run the lock-screen check once on the built-in speaker and once on a paired Bluetooth speaker:
1. Start playback, lock the screen for at least 30 minutes, verify lock-screen Media Session controls appear and remain responsive.
2. Verify Bluetooth disconnect pauses playback safely instead of routing loudly to the phone speaker, and **Resume** fades back in smoothly.
3. Verify the Sleep Timer completes its 30-second fade-out while locked.
4. Record the Pixel model, Android and browser versions, output device, and any gaps or clicks.

#### Pixel 10 Pro results, December 8, 2026

- The install prompt appeared immediately, installation succeeded, and the installed app opened normally.
- Faders and rotary controls moved smoothly. Preset Memory and light and dark modes looked good.
- Playback worked once a noise fader was raised. Bluetooth playback, disconnect and resume, and the Sleep Timer passed in the user's test.
- The Android and browser versions, Bluetooth device, 30-minute lock-screen run, lock-screen media controls, and whether the timer fade finished while locked were not recorded.

**Usability follow-up.** Pressing Power with the noise faders down sounded like playback had failed. Consider an on-panel hint such as “Raise a noise fader to hear playback” when the app is running with the mix at zero. Consider short help text for individual controls that also works on touch screens.

#### Overnight Bluetooth playback, December 9, 2026

- Graham reported that Rainbow Noise played through the night on a Bluetooth speaker with the phone unplugged and the screen off, exceeding the 30-minute Bluetooth playback check.
- He heard one or two clicks and suspected the Bluetooth connection. The cause is unknown. The speaker model and Android and browser versions were not reported.
- Still to verify in a screen-off test are playback through the built-in speaker, lock-screen media controls, and the Sleep Timer fade-out.
