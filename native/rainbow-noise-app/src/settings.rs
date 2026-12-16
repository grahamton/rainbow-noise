//! Saved control values and presets. A missing or damaged file never stops the
//! app: whatever cannot be read falls back to its default, as in `app.mjs`.

use crate::present::percent;
use noise_dsp::Controls;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const MAX_NAME: usize = 24;
const READ_TRIES: u32 = 10;
const READ_WAIT: Duration = Duration::from_millis(100);
const MIX_KEYS: [&str; 5] = ["white", "pink", "brown", "green", "warmth"];

/// The five values a preset stores. Volume and the timer are never included.
pub type Mix = [f64; 5];

pub fn mix_of(c: &Controls) -> Mix {
    [c.white, c.pink, c.brown, c.green, c.warmth]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub mix: Mix,
}

impl Preset {
    /// The controls with this preset's mix and the current volume.
    pub fn apply(&self, mut controls: Controls) -> Controls {
        [
            controls.white,
            controls.pink,
            controls.brown,
            controls.green,
            controls.warmth,
        ] = self.mix;
        controls
    }

    /// True if the controls show this mix, compared as whole percentages.
    pub fn matches(&self, controls: &Controls) -> bool {
        self.mix.map(percent) == mix_of(controls).map(percent)
    }
}

/// Trims a typed name to the limit, or `None` if nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_string())
}

pub fn summary(mix: Mix) -> String {
    let [white, pink, brown, green, warmth] = mix.map(percent);
    format!("WHT {white} · PNK {pink} · BRN {brown} · GRN {green} · WRM {warmth}")
}

/// The typeface of the window, one of the web app's four choices.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Typeface {
    #[default]
    Figtree,
    OpenDyslexic,
    Atkinson,
    System,
}

impl Typeface {
    pub const ALL: [Typeface; 4] = [
        Typeface::Figtree,
        Typeface::OpenDyslexic,
        Typeface::Atkinson,
        Typeface::System,
    ];

    /// The name it is saved under.
    fn key(self) -> &'static str {
        match self {
            Typeface::Figtree => "figtree",
            Typeface::OpenDyslexic => "opendyslexic",
            Typeface::Atkinson => "atkinson",
            Typeface::System => "system",
        }
    }

    /// The name it is shown under.
    pub fn label(self) -> &'static str {
        match self {
            Typeface::Figtree => "Figtree",
            Typeface::OpenDyslexic => "OpenDyslexic",
            Typeface::Atkinson => "Atkinson Hyperlegible",
            Typeface::System => "System",
        }
    }

    /// The font family to ask for, or `None` for the toolkit's own.
    pub fn family(self) -> Option<&'static str> {
        match self {
            Typeface::Figtree => Some("Figtree"),
            Typeface::OpenDyslexic => Some("OpenDyslexic"),
            Typeface::Atkinson => Some("Atkinson Hyperlegible Next"),
            Typeface::System => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub controls: Controls,
    pub presets: Vec<Preset>,
    pub typeface: Typeface,
}

/// `%APPDATA%\Rainbow Noise\settings.json`.
pub fn default_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Rainbow Noise")
            .join("settings.json"),
    )
}

/// Reads the settings. The flag is false when the file exists but must not be
/// overwritten, because it could not be read or set aside.
pub fn load(path: &Path) -> (Settings, bool) {
    let bytes = match read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (Settings::default(), true);
        }
        Err(error) => {
            eprintln!("could not read {}: {error}", path.display());
            return (Settings::default(), false);
        }
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) if value.is_object() => (parse(&value), true),
        _ => {
            // Keep the damaged file so that presets can be recovered by hand.
            let kept = fs::rename(path, unused_backup(path));
            eprintln!("settings file is damaged; using defaults");
            (Settings::default(), kept.is_ok())
        }
    }
}

/// Tries for about a second, because antivirus and backup tools can hold the
/// file for a moment just as the app starts.
fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut tries = 1;
    loop {
        match fs::read(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound && tries < READ_TRIES => {
                tries += 1;
                std::thread::sleep(READ_WAIT);
            }
            result => return result,
        }
    }
}

/// `settings.json.bad`, or `.bad2` and so on, so no earlier copy is replaced.
fn unused_backup(path: &Path) -> PathBuf {
    let first = path.with_extension("json.bad");
    let numbered = (2..).map(|n| path.with_extension(format!("json.bad{n}")));
    std::iter::once(first)
        .chain(numbered)
        .find(|backup| !backup.exists())
        .expect("an unused name")
}

/// Writes to a temporary file first, so an interruption leaves the old one.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let c = settings.controls;
    let presets: Vec<Value> = settings
        .presets
        .iter()
        .map(|preset| {
            let mut entry = json!({ "name": preset.name });
            for (key, value) in MIX_KEYS.iter().zip(preset.mix) {
                entry[*key] = json!(value);
            }
            entry
        })
        .collect();
    let value = json!({
        "white": c.white,
        "pink": c.pink,
        "brown": c.brown,
        "green": c.green,
        "warmth": c.warmth,
        "volume": c.volume,
        "presets": presets,
        "font": settings.typeface.key(),
    });

    let temporary = path.with_extension("json.tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(value.to_string().as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}

fn level(value: &Value, key: &str, fallback: f64) -> f64 {
    value[key].as_f64().map_or(fallback, |v| v.clamp(0.0, 1.0))
}

fn parse(value: &Value) -> Settings {
    let d = Controls::default();
    let controls = Controls {
        white: level(value, "white", d.white),
        pink: level(value, "pink", d.pink),
        brown: level(value, "brown", d.brown),
        green: level(value, "green", d.green),
        warmth: level(value, "warmth", d.warmth),
        volume: level(value, "volume", d.volume),
    };
    let presets = value["presets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            Some(Preset {
                name: clean_name(entry["name"].as_str()?)?,
                mix: MIX_KEYS.map(|key| level(entry, key, 0.0)),
            })
        })
        .collect();
    let typeface = Typeface::ALL
        .into_iter()
        .find(|face| value["font"].as_str() == Some(face.key()))
        .unwrap_or_default();
    Settings {
        controls,
        presets,
        typeface,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of its own for one test.
    fn scratch(test: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("rainbow-noise-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder.join("settings.json")
    }

    fn clean_up(path: &Path) {
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    fn sample() -> Settings {
        Settings {
            controls: Controls {
                pink: 0.6,
                warmth: 0.25,
                volume: 0.1,
                ..Controls::default()
            },
            presets: vec![Preset {
                name: "Deep Rain".into(),
                mix: [0.0, 0.2, 0.9, 0.0, 0.5],
            }],
            typeface: Typeface::OpenDyslexic,
        }
    }

    #[test]
    fn a_missing_file_gives_defaults() {
        let path = scratch("missing");
        assert_eq!(load(&path), (Settings::default(), true));
    }

    #[test]
    fn saving_twice_round_trips_and_leaves_no_temporary() {
        let path = scratch("round-trip");
        save(&path, &Settings::default()).unwrap();
        save(&path, &sample()).unwrap();
        assert_eq!(load(&path), (sample(), true));
        assert!(!path.with_extension("json.tmp").exists());
        clean_up(&path);
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        for (i, damaged) in ["", "{\"white\": 1", "[1, 2]", "nonsense"]
            .iter()
            .enumerate()
        {
            let path = scratch(&format!("damaged-{i}"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, damaged).unwrap();
            assert_eq!(load(&path), (Settings::default(), true));
            let kept = fs::read_to_string(path.with_extension("json.bad")).unwrap();
            assert_eq!(&kept, damaged);
            clean_up(&path);
        }
    }

    #[test]
    fn a_second_damaged_file_keeps_the_first_copy() {
        let path = scratch("damaged-again");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for damaged in ["first", "second", "third"] {
            fs::write(&path, damaged).unwrap();
            assert_eq!(load(&path), (Settings::default(), true));
        }
        for (extension, kept) in [("bad", "first"), ("bad2", "second"), ("bad3", "third")] {
            let copy = path.with_extension(format!("json.{extension}"));
            assert_eq!(fs::read_to_string(copy).unwrap(), kept);
        }
        clean_up(&path);
    }

    #[test]
    fn a_file_held_for_a_moment_is_still_read() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = scratch("held");
        save(&path, &sample()).unwrap();
        // Shared with nobody, as a scanner might open it.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            drop(held);
        });
        assert_eq!(load(&path), (sample(), true));
        release.join().unwrap();
        clean_up(&path);
    }

    #[test]
    fn bad_values_are_clamped_or_replaced() {
        let value = json!({
            "white": 7, "pink": -1, "volume": "loud",
            "presets": [
                { "name": "   ", "white": 1 },
                { "white": 1 },
                5,
                { "name": "a name far longer than the limit allows", "brown": 2 },
            ],
        });
        let settings = parse(&value);
        assert_eq!(settings.controls.white, 1.0);
        assert_eq!(settings.controls.pink, 0.0);
        assert_eq!(settings.controls.volume, 0.35);
        assert_eq!(
            settings.presets,
            [Preset {
                name: "a name far longer than t".into(),
                mix: [0.0, 0.0, 1.0, 0.0, 0.0],
            }]
        );
    }

    #[test]
    fn applying_a_preset_keeps_the_volume_and_then_matches() {
        let preset = &sample().presets[0];
        let start = Controls {
            volume: 0.8,
            ..Controls::default()
        };
        assert!(!preset.matches(&start));
        let applied = preset.apply(start);
        assert_eq!(applied.volume, 0.8);
        assert!(preset.matches(&applied));
        assert_eq!(
            summary(preset.mix),
            "WHT 0 · PNK 20 · BRN 90 · GRN 0 · WRM 50"
        );
    }

    #[test]
    fn names_are_trimmed_and_limited() {
        assert_eq!(clean_name("  Rain  ").as_deref(), Some("Rain"));
        assert_eq!(clean_name(" \t "), None);
        assert_eq!(clean_name(&"é".repeat(40)).unwrap().chars().count(), 24);
    }
}
