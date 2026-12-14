//! Listening harness for the audio engine. Run `cargo run --example listen`,
//! then type commands. Starts at the default 35% volume.

use rainbow_noise_app::player::Player;
use std::io::BufRead;
use std::time::{Duration, Instant};

const HELP: &str = "\
start | pause | stop            transport (start also resumes)
white|pink|brown|green N        channel level, 0 to 100
warmth N | volume N             0 to 100
timer N                         sleep after N seconds, 0 is off
level                           meter reading
wait N                          sleep N seconds
quit                            stop and exit";

fn report_timer(player: &mut Player) {
    if player.poll() {
        println!("sleep timer finished, device released");
    }
}

fn main() {
    let mut player = Player::default();
    println!("{HELP}");

    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let mut words = line.split_whitespace();
        let Some(command) = words.next() else {
            continue;
        };
        let number = words.next().and_then(|w| w.parse::<f64>().ok());
        let mut controls = player.controls();
        let control = match command {
            "white" => Some(&mut controls.white),
            "pink" => Some(&mut controls.pink),
            "brown" => Some(&mut controls.brown),
            "green" => Some(&mut controls.green),
            "warmth" => Some(&mut controls.warmth),
            "volume" => Some(&mut controls.volume),
            _ => None,
        };

        if let Some(control) = control {
            let Some(percent) = number else {
                println!("usage: {command} N");
                continue;
            };
            *control = (percent / 100.0).clamp(0.0, 1.0);
            player.set_controls(controls);
        } else {
            match command {
                "start" => {
                    if let Err(error) = player.start() {
                        println!("could not start: {error}");
                    }
                }
                "pause" => player.pause(),
                "stop" => player.stop(),
                "level" => {}
                "timer" => {
                    player.set_timer(Duration::from_secs_f64(number.unwrap_or(0.0).max(0.0)))
                }
                "wait" => {
                    let until = Instant::now() + Duration::from_secs_f64(number.unwrap_or(1.0));
                    while Instant::now() < until {
                        report_timer(&mut player);
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                "quit" => break,
                _ => {
                    println!("{HELP}");
                    continue;
                }
            }
        }

        report_timer(&mut player);
        let left = player
            .timer_remaining()
            .map(|d| format!(", {:.0} s left", d.as_secs_f64()))
            .unwrap_or_default();
        if player.default_changed() {
            println!("the default output device is not the one playing");
        }
        let failed = if player.failed() {
            ", DEVICE FAILED"
        } else {
            ""
        };
        println!(
            "{line:<12} -> {:?}, level {:.4}{left}{failed}",
            player.state(),
            player.level()
        );
    }
}
