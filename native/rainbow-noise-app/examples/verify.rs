//! Unattended audio checks, run by `native/verify.ps1`.
//!
//! `cargo run --release --example verify -- [minutes] [hours]`
//!
//! First renders `hours` of audio without a device (default 30), then plays
//! quiet white noise for `minutes` (default 10) with every processor core kept
//! busy, and checks what Windows sends to the speaker. Only times and levels
//! are printed; no audio is kept. Exits with 1 if anything failed.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, SampleFormat, StreamConfig};
use rainbow_noise_app::player::{Player, State};
use rainbow_noise_app::verify::{self, Detector};
use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn report(name: &str, problems: &[String]) -> bool {
    println!(
        "{} {name}",
        if problems.is_empty() { "PASS" } else { "FAIL" }
    );
    for problem in problems.iter().take(20) {
        println!("     {problem}");
    }
    if problems.len() > 20 {
        println!("     and {} more", problems.len() - 20);
    }
    problems.is_empty()
}

fn loopback(length: Duration, stress: bool) -> Result<Vec<String>, Box<dyn Error>> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("there is no output device")?;
    let supported = device.default_output_config()?;
    if supported.sample_format() != SampleFormat::F32 {
        return Err("the device does not mix in f32".into());
    }
    let config: StreamConfig = supported.into();
    let (channels, rate) = (usize::from(config.channels), config.sample_rate);

    let controls = noise_dsp::Controls {
        volume: 0.2,
        ..Default::default()
    };
    let mut player = Player::new(controls);
    player.start()?;

    // Capturing from an output device gives what is being sent to it.
    let (samples, captured) = mpsc::channel::<Vec<f32>>();
    let lost = Arc::new(AtomicU32::new(0));
    let losses = lost.clone();
    let capture = device.build_input_stream(
        config,
        move |data: &[f32], _: &cpal::InputCallbackInfo| {
            let _ = samples.send(data.iter().step_by(channels).copied().collect());
        },
        move |error| {
            if error.kind() == ErrorKind::Xrun {
                losses.fetch_add(1, Relaxed);
            } else {
                eprintln!("capture: {error}");
            }
        },
        None,
    )?;
    capture.play()?;

    let busy = Arc::new(AtomicBool::new(true));
    let cores = if stress {
        std::thread::available_parallelism()?.get()
    } else {
        0
    };
    let load: Vec<_> = (0..cores)
        .map(|_| {
            let busy = busy.clone();
            std::thread::spawn(move || {
                while busy.load(Relaxed) {
                    std::hint::spin_loop();
                }
            })
        })
        .collect();

    let started = Instant::now();
    let mut detector = Detector::new(rate);
    let mut frames = 0u64;
    let mut problems = Vec::new();
    while started.elapsed() < length {
        if let Ok(block) = captured.recv_timeout(Duration::from_millis(200)) {
            frames += block.len() as u64;
            block.into_iter().for_each(|x| detector.push(x));
        }
        if player.failed() || player.default_changed() || player.state() != State::Playing {
            problems.push("the output device failed or changed".into());
            break;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    busy.store(false, Relaxed);
    load.into_iter().for_each(|thread| drop(thread.join()));

    let heard = frames as f64 / f64::from(rate);
    let health = player.report().ok_or("the stream went away")?;
    println!(
        "     captured {heard:.0} of {elapsed:.0} s; player: {health}; capture losses {}",
        lost.load(Relaxed)
    );
    player.stop();

    if detector.reference().is_none() {
        problems.push("nothing was captured, so nothing was checked".into());
    }
    if heard < elapsed - 2.0 {
        problems.push(format!("{:.1} s of audio never arrived", elapsed - heard));
    }
    if lost.load(Relaxed) > 0 || health.glitches > 0 || health.late > 0 {
        problems.push("Windows reported late or lost audio".into());
    }
    problems.extend(detector.faults().iter().cloned());
    Ok(problems)
}

fn main() {
    let args: Vec<f64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let minutes = args.first().copied().unwrap_or(10.0);
    let hours = args.get(1).copied().unwrap_or(30.0);
    // A third argument of 0 leaves the processor alone, to find a cause.
    let stress = args.get(2) != Some(&0.0);
    let mut passed = true;

    if hours > 0.0 {
        println!("rendering {hours} hours of audio...");
        passed &= report("soak", &verify::soak(hours, 48_000));
        passed &= report("sleep timer", &verify::timer(48_000));
    }
    if minutes > 0.0 {
        let load = if stress { "busy" } else { "left alone" };
        println!("playing quietly for {minutes} minutes with the processor {load}...");
        let problems = loopback(Duration::from_secs_f64(minutes * 60.0), stress)
            .unwrap_or_else(|error| vec![error.to_string()]);
        passed &= report("speaker feed", &problems);
    }

    println!("{}", if passed { "ALL PASSED" } else { "FAILED" });
    std::process::exit(i32::from(!passed));
}
