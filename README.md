<div align="center">

<img src="icon-192.png" width="96" alt="">

# Rainbow Noise

**A sound machine for the (un)sleepy and (un)focused.**<br>
It makes its own sound as it plays, so there is no loop to notice.

[**▶ Play it in your browser**](https://noise.rainbowfetch.com) &nbsp;·&nbsp; [Windows app](#windows-app) &nbsp;·&nbsp; [How it sounds](#how-it-sounds)

![Web: installable PWA](https://img.shields.io/badge/web-installable_PWA-d9903a)
![Windows: native Rust](https://img.shields.io/badge/windows-native_Rust-b7410e)
![Audio: generated live](https://img.shields.io/badge/audio-generated_live-4f7a5b)

</div>

> I got tired of hearing the same loop while trying to fall asleep. The eight-hour tracks I found often sounded thin on my phone, too. So I built Rainbow Noise to make its own sound as it plays. I’d love to turn it into a box you can plug in someday. For now, I use it to focus or sleep. Hope you enjoy it too.

## Four colours, one mix

| | Colour | Sounds like |
|---|---|---|
| ⚪ | **White** | Bright, even hiss |
| 🩷 | **Pink** | Softer and balanced, like steady rain |
| 🟤 | **Brown** | Deep, low rumble |
| 🟢 | **Green** | A gentle band around the middle |

Blend them, add **Warmth** for low-end body, set a **sleep timer** (15 to 90 minutes, with a 30-second fade-out) and save the mixes you like.

## Web app

![The web app](docs/images/web.png)

One dark look, tinted by the loudest noise colour, with a choice of Figtree, OpenDyslexic, Atkinson Hyperlegible or your system font. Install it from the browser and it works offline, including in Airplane Mode.

**Share a mix** as a link: the colours and warmth travel in the address itself, so no server or account is involved.

It is built to work with screen readers, keyboards, large text, reduced motion and Windows high contrast. If something is hard to use, please say so.

## Windows app

<p align="center">
  <img src="docs/images/windows-brown.png" width="260" alt="Windows app tinted brown, showing a large Play button">
  <img src="docs/images/windows-green.png" width="260" alt="Windows app tinted green">
  <img src="docs/images/windows-pink.png" width="260" alt="Windows app tinted pink">
</p>

A quiet bedside window that takes the colour of whatever is loudest. **Full mode** opens everything at once:

![Windows full mode: the player on the left, mix sliders, sleep timer and presets on the right](docs/images/windows-full.png)

It keeps playing from the tray, answers media keys, pauses if your output device changes, and keeps a playback log so you can check how a night went.

## Run it yourself

### Web

No build step and no dependencies.

```sh
python3 -m http.server 8000 --bind 127.0.0.1   # Windows: py -3 -m http.server ...
```

Open <http://localhost:8000> in a browser with AudioWorklet support and press **Play**.

### Windows

You need Rust 1.100 or later (MSVC) and the Windows SDK. From `native/`:

```powershell
cargo run -p rainbow-noise-app
```

To build an installer, install [cargo-packager](https://github.com/crabnebula-dev/cargo-packager) once, then run the script. The setup file lands in `native/target/installer/`. It is unsigned, so Windows SmartScreen will warn before running it: choose **More info**, then **Run anyway**.

```powershell
cargo install cargo-packager --locked
.\package.ps1
```

## How it sounds

Every sample is generated on the spot from a seeded random number generator. `dsp.mjs` is the reference engine, with no browser dependencies, and `native/noise-dsp` is its Rust port, checked against it.

<details>
<summary><b>Engine details</b></summary>

- **Random source:** Mulberry32 with unsigned 32-bit wraparound.
- **White:** flat power density.
- **Pink:** five one-pole filters (`24, 96, 384, 1536, 6144 Hz`) plus white feedthrough and an `18 Hz` DC blocker, normalised by its analytical RMS.
- **Brown:** `32 Hz` leaky integrator with an `18 Hz` DC blocker.
- **Green:** `500 Hz` band-pass (`Q = 0.72`).
- **Warmth:** `130 Hz` band-pass (`Q = 1.15`), blended in proportion to the noise mix.
- **Smoothing and headroom:** `5 Hz` control smoothing, a `volume²` loudness curve, soft `tanh` saturation and fades on start and stop.

</details>

## Tests

```sh
node test.mjs          # web engine
cd native && cargo test   # Windows app and Rust port
```

The engine tests cover spectral shape, loudness balance between colours, exact silence at zero, identical output whatever the block size at 44.1, 48 and 96 kHz, and fixed reference samples. `native/verify.ps1` runs longer audio checks, and [docs/testing.md](docs/testing.md) has the phone and Bluetooth checks.

## Deploy the web app

```sh
npx wrangler deploy
```

It deploys as Cloudflare Workers Static Assets. `.assetsignore` keeps development files off the site, and `_headers` sets caching and security headers.

The public site counts page views and outgoing links with OpenPanel (`analytics.mjs`), without the shared mix or timer in the address, and not at all when the browser sends Global Privacy Control or Do Not Track.

## License

[MIT](LICENSE). Use it, change it, share it.
