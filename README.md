# Rainbow Noise
Unzip the bundle and open a terminal in the rainbow-noise directory.

- Windows — `py -3 -m http.server 8000 --bind 127.0.0.1`
- macOS and Linux — `python3 -m http.server 8000 --bind 127.0.0.1`

Open http://localhost:8000 on that device. Press Play, choose a color or adjust its mix, and press Stop to fade out. Volume starts at 12%. Actual loudness depends on the speaker and device volume. All three mix sliders at zero gives silence. Warmth and Drift start off.

The browser needs AudioWorklet and a secure context. Serve on localhost on the phone itself, or use trusted HTTPS to an accessible server. A desktop's localhost is local to that desktop. Select a paired Bluetooth speaker in the operating system's media output selector.

## Sound engine
dsp.mjs owns the persistent mono generator state. Its only inputs are sample rate, a 32-bit seed, normalized controls, and an output span. The worklet generates new Mulberry32 samples for every render quantum. White has flat power density. Brown uses a 32 Hz leaky integrator and an 18 Hz DC blocker. Green is this project's broad 500 Hz band-pass (Q 0.72). Warmth adds broadband noise through a 130 Hz band-pass. Drift moves level up to 4.5% using smoothed random targets spaced approximately 2–6 seconds apart. Control interpolation, soft saturation and transport fades limit abrupt changes and retain peak headroom.

For a future C++ implementation, preserve unsigned 32-bit PRNG wraparound, filter delay states and control values across callbacks. Use the deterministic JS renderer as a reference. No build step or audio assets.

## Verification
Run `node test.mjs` for seeded spectral, peak and block continuity tests at 44.1, 48 and 96 kHz. Spectral output is dB relative to the 500 Hz band at 125, 500, 1000, 2000 and 4000 Hz.

On a Pixel, run the lock-screen check once on the built-in speaker and once on a paired Bluetooth speaker. Start playback, lock the screen for at least 30 minutes, unlock it, then press Stop. Check that playback continues through lock and unlock, stays on the selected output, and stops cleanly. Record the Pixel model, Android and browser versions, output device, and any gaps or clicks.
