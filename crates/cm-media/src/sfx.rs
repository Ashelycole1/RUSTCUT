//! Sound effects: real recordings, and stand-ins for when there are none.
//!
//! The recordings are CC0 (free for any use, no attribution) from Freesound,
//! named here one by one so getting them needs no key and no search. They are
//! downloaded to the person's own folder and never shipped with RustCut. The
//! stand-ins are synthesised from oscillators and noise.
//!
//! What sells an effect is its loudest moment landing on the frame where the
//! thing happens, so every sound reports where that moment is.

use std::f64::consts::TAU;
use std::path::Path;

pub const RATE: u32 = 48_000;

/// How many versions of each sound there are, so repeats do not sound stamped.
pub const VARIANTS: u32 = 3;

pub struct Sound {
    pub name: &'static str,
    /// When to use it, for people and agents.
    pub usage: &'static str,
    /// A level that sits under a voice.
    pub gain_db: f64,
    /// Length of the synthesised stand-in; 0 when only recordings exist.
    seconds: f64,
    /// Seconds of a recording worth keeping.
    keep: f64,
    pub recordings: &'static [Recording],
}

/// A CC0 recording on Freesound.
pub struct Recording {
    pub id: u32,
    user: u32,
    pub title: &'static str,
    pub author: &'static str,
}

impl Recording {
    pub fn url(&self) -> String {
        let (id, user) = (self.id, self.user);
        format!(
            "https://cdn.freesound.org/previews/{}/{id}_{user}-hq.mp3",
            id / 1000
        )
    }
    pub fn page(&self) -> String {
        format!("https://freesound.org/s/{}/", self.id)
    }
}

pub const SOUNDS: &[Sound] = &[
    Sound {
        name: "impact",
        usage: "A deep hit. The hook, a big claim, a title slam.",
        gain_db: -8.0,
        seconds: 1.4,
        keep: 2.5,
        recordings: &[
            Recording {
                id: 559387,
                user: 10825267,
                title: "Cinematic Impact",
                author: "Rizzard",
            },
            Recording {
                id: 560156,
                user: 10825267,
                title: "Soft Cinematic Impact",
                author: "Rizzard",
            },
            Recording {
                id: 430978,
                user: 8698658,
                title: "Low impact.wav",
                author: "AudioPapkin",
            },
        ],
    },
    Sound {
        name: "riser",
        usage: "Tension that builds into a reveal. It ends on the cue.",
        gain_db: -14.0,
        seconds: 1.6,
        keep: 2.5,
        recordings: &[
            Recording {
                id: 561207,
                user: 10825267,
                title: "Riser",
                author: "Rizzard",
            },
            Recording {
                id: 609765,
                user: 13504080,
                title: "Bright riser",
                author: "xkeril",
            },
            Recording {
                id: 609767,
                user: 13504080,
                title: "Tension riser",
                author: "xkeril",
            },
        ],
    },
    Sound {
        name: "whoosh",
        usage: "Air moving past. A scene change or a card sliding in.",
        gain_db: -14.0,
        seconds: 0.55,
        keep: 1.4,
        recordings: &[
            Recording {
                id: 60007,
                user: 71257,
                title: "Swipe Whoosh",
                author: "qubodup",
            },
            Recording {
                id: 423798,
                user: 3982955,
                title: "Little Whoosh 3",
                author: "ch_ase",
            },
            Recording {
                id: 351256,
                user: 2247456,
                title: "Deep Whoosh #1",
                author: "Kinoton",
            },
        ],
    },
    Sound {
        name: "swish",
        usage: "A short, light whoosh. A punch-in or a quick swipe.",
        gain_db: -16.0,
        seconds: 0.26,
        keep: 0.6,
        recordings: &[
            Recording {
                id: 60026,
                user: 71257,
                title: "Swosh swoosh whoosh air sound, free, high quality",
                author: "qubodup",
            },
            Recording {
                id: 60000,
                user: 71257,
                title: "13th Whoosh Swing Sound",
                author: "qubodup",
            },
            Recording {
                id: 19307,
                user: 84709,
                title: "hi speed electronic whoosh 1.wav",
                author: "martian",
            },
        ],
    },
    Sound {
        name: "pop",
        usage: "A soft pop. A word, sticker or label appearing.",
        gain_db: -14.0,
        seconds: 0.12,
        keep: 0.3,
        recordings: &[
            Recording {
                id: 258269,
                user: 4824549,
                title: "Mouth pop",
                author: "jcallison",
            },
            Recording {
                id: 269501,
                user: 3094998,
                title: "Mouth Pop 1",
                author: "michorvath",
            },
            Recording {
                id: 269500,
                user: 3094998,
                title: "Mouth Pop 2",
                author: "michorvath",
            },
        ],
    },
    Sound {
        name: "click",
        usage: "A mouse click. A cursor pressing something on screen.",
        gain_db: -14.0,
        seconds: 0.09,
        keep: 0.22,
        recordings: &[
            Recording {
                id: 333575,
                user: 5889445,
                title: "Mouse Click",
                author: "Sillyslimeball",
            },
            Recording {
                id: 447938,
                user: 9159316,
                title: "Mouse clicks",
                author: "Breviceps",
            },
            Recording {
                id: 347544,
                user: 5662401,
                title: "Mouse click sounds",
                author: "Masgame",
            },
        ],
    },
    Sound {
        name: "typing",
        usage: "Quiet keys. Text being typed on screen.",
        gain_db: -18.0,
        seconds: 1.1,
        keep: 2.0,
        recordings: &[
            Recording {
                id: 250390,
                user: 10476,
                title: "Keyboard Typing Tapping.wav",
                author: "Psykophobia",
            },
            Recording {
                id: 379418,
                user: 6207707,
                title: "Keyboard Typing",
                author: "fennelliott",
            },
            Recording {
                id: 348369,
                user: 6138336,
                title: "Keyboard typing",
                author: "FrostyFrost",
            },
        ],
    },
    Sound {
        name: "shutter",
        usage: "A camera shutter. A photo, screenshot or freeze frame.",
        gain_db: -13.0,
        seconds: 0.2,
        keep: 0.7,
        recordings: &[
            Recording {
                id: 170229,
                user: 3133582,
                title: "Camera Shutter",
                author: "roachpowder",
            },
            Recording {
                id: 213180,
                user: 3635427,
                title: "1/100 second camera shutter",
                author: "FenrirFangs",
            },
            Recording {
                id: 338220,
                user: 5450487,
                title: "Camera shutter analogue film SLR 1/4 01",
                author: "cabled_mess",
            },
        ],
    },
    Sound {
        name: "ding",
        usage: "A clear bell. The call to action, a tick, a right answer.",
        gain_db: -16.0,
        seconds: 1.2,
        keep: 2.0,
        recordings: &[
            Recording {
                id: 127149,
                user: 667113,
                title: "ding.wav",
                author: "Daphne_in_Wonderland",
            },
            Recording {
                id: 611113,
                user: 1629501,
                title: "bell ding 1.wav",
                author: "5ro4",
            },
            Recording {
                id: 221515,
                user: 1282865,
                title: "service bell ring",
                author: "AlaskaRobotics",
            },
        ],
    },
    Sound {
        name: "sparkle",
        usage: "Rising chimes. A win, a result, something new.",
        gain_db: -18.0,
        seconds: 1.1,
        keep: 1.2,
        recordings: &[Recording {
            id: 243701,
            user: 3752922,
            title: "correct",
            author: "ertfelda",
        }],
    },
    Sound {
        name: "notification",
        usage: "A phone alert. A message or comment popping up. Recorded only.",
        gain_db: -16.0,
        seconds: 0.0,
        keep: 1.5,
        recordings: &[
            Recording {
                id: 235911,
                user: 2391840,
                title: "Notification Sound",
                author: "yfjesse",
            },
            Recording {
                id: 538149,
                user: 7724198,
                title: "Notification",
                author: "Fupicat",
            },
            Recording {
                id: 380482,
                user: 6512973,
                title: "Chime Notification",
                author: "Jofae",
            },
        ],
    },
    Sound {
        name: "cash",
        usage: "A cash register. A price, a sale, money made. Recorded only.",
        gain_db: -15.0,
        seconds: 0.0,
        keep: 1.6,
        recordings: &[
            Recording {
                id: 721774,
                user: 15555277,
                title: "Cash register",
                author: "MaoDin204",
            },
            Recording {
                id: 728224,
                user: 15719741,
                title: "cash register chching",
                author: "disman",
            },
            Recording {
                id: 474239,
                user: 10066278,
                title: "Cash Register Sound Effect.mp3",
                author: "kayliebenson",
            },
        ],
    },
];

pub fn sound(name: &str) -> Option<&'static Sound> {
    SOUNDS.iter().find(|s| s.name == name)
}

/// White noise from a xorshift generator: the same every time, on every machine.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f64 / u32::MAX as f64 * 2.0 - 1.0
    }
}

/// A resonant state-variable filter; returns (low, band).
#[derive(Default)]
struct Filter {
    low: f64,
    band: f64,
}

impl Filter {
    fn run(&mut self, x: f64, hz: f64, damping: f64) -> (f64, f64) {
        let k = 2.0 * (std::f64::consts::PI * hz.min(7_000.0) / RATE as f64).sin();
        self.low += k * self.band;
        let high = x - self.low - damping * self.band;
        self.band += k * high;
        (self.low, self.band)
    }
}

/// The samples of a sound (mono, -1..1), or None if there is no such sound.
pub fn synth(name: &str, variant: u32) -> Option<Vec<f32>> {
    let snd = sound(name).filter(|s| s.seconds > 0.0)?;
    let variant = variant % VARIANTS;
    // A few percent up or down is a different take of the same sound.
    let tune = [1.0, 1.06, 0.94][variant as usize];
    let n = (snd.seconds * RATE as f64) as usize;
    let mut noise = Noise(0x9E37_79B9 ^ (variant + 1).wrapping_mul(0x85EB_CA6B));
    let mut filter = Filter::default();
    let mut phase = 0.0f64;
    let mut wave: Vec<f64> = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / RATE as f64;
        let p = t / snd.seconds;
        let white = noise.next();
        wave.push(match name {
            "impact" => {
                phase += TAU * tune * (42.0 + 90.0 * (-t * 22.0).exp()) / RATE as f64;
                let (low, _) = filter.run(white, 900.0 * (-t * 9.0).exp() + 80.0, 1.2);
                phase.sin() * (-t * 3.6).exp() + 0.5 * low * (-t * 16.0).exp()
            }
            "riser" => {
                phase += TAU * tune * (180.0 + 700.0 * p * p) / RATE as f64;
                let (_, band) = filter.run(white, 400.0 + 5_000.0 * p * p, 0.5);
                (0.8 * band + 0.18 * phase.sin()) * p.powf(2.2)
            }
            "whoosh" | "swish" => {
                let shape = (std::f64::consts::PI * p).sin().powi(3);
                let top = if name == "whoosh" { 2_600.0 } else { 4_200.0 };
                let (_, band) = filter.run(white, tune * (350.0 + top * shape), 0.7);
                band * shape
            }
            "pop" => {
                phase += TAU * tune * (380.0 + 620.0 * (-t * 60.0).exp()) / RATE as f64;
                phase.sin() * (-t * 45.0).exp()
            }
            "click" => {
                let hit = |at: f64| {
                    if t >= at {
                        (-(t - at) * 900.0).exp()
                    } else {
                        0.0
                    }
                };
                let (_, band) = filter.run(white, 3_200.0 * tune, 0.6);
                band * (hit(0.002) + 0.55 * hit(0.055))
            }
            "typing" => {
                // Uneven gaps: a person, not a machine.
                let keys = [0.01, 0.13, 0.22, 0.37, 0.46, 0.6, 0.69, 0.83, 0.95];
                let (_, band) = filter.run(white, 2_100.0 * tune, 0.5);
                let env: f64 = keys
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| t >= **k)
                    .map(|(j, k)| {
                        (0.65 + 0.35 * ((j * 7) % 3) as f64 / 2.0) * (-(t - k) * 160.0).exp()
                    })
                    .sum();
                band * env
            }
            "shutter" => {
                let hit = |at: f64, d: f64| if t >= at { (-(t - at) * d).exp() } else { 0.0 };
                let (_, band) = filter.run(white, 2_600.0 * tune, 0.8);
                band * (hit(0.004, 180.0) + 0.8 * hit(0.085, 110.0))
            }
            "ding" => [(1.0, 1.0, 3.2), (2.76, 0.4, 5.5), (5.4, 0.18, 9.0)]
                .iter()
                .map(|(ratio, level, decay)| {
                    level * (TAU * 1_318.5 * tune * ratio * t).sin() * (-t * decay).exp()
                })
                .sum(),
            _ => [1.0, 1.25, 1.5, 2.0]
                .iter()
                .enumerate()
                .map(|(j, ratio)| {
                    let at = j as f64 * 0.075;
                    if t < at {
                        return 0.0;
                    }
                    let u = t - at;
                    (TAU * 1_046.5 * tune * ratio * u).sin() * (-u * 6.0).exp()
                })
                .sum(),
        });
    }
    // Same peak for all of them, and no click at either end.
    let peak = wave.iter().fold(1e-9f64, |m, x| m.max(x.abs()));
    let (attack, release) = (48usize, (RATE as usize / 100).min(n / 4));
    Some(
        wave.iter()
            .enumerate()
            .map(|(i, x)| {
                let edge = (i as f64 / attack as f64)
                    .min((n - 1 - i) as f64 / release as f64)
                    .min(1.0);
                (x / peak * 0.89 * edge) as f32
            })
            .collect(),
    )
}

/// Seconds from the start of a sound to its loudest moment. A riser counts as
/// loudest at its very end: what it leads to happens there.
pub fn peak(name: &str, samples: &[f32]) -> f64 {
    let len = samples.len() as f64 / RATE as f64;
    match name {
        "riser" => len,
        // A run of keys or chimes begins with what it goes with.
        "typing" | "sparkle" => 0.0,
        _ => {
            let win = RATE as usize / 200;
            let loud = |c: &[f32]| c.iter().map(|x| x * x).sum::<f32>();
            samples
                .chunks(win)
                .enumerate()
                .max_by(|a, b| loud(a.1).total_cmp(&loud(b.1)))
                .map_or(0.0, |(i, _)| (i * win) as f64 / RATE as f64)
        }
    }
}

/// Cut a recording down to the part that is the sound: no silence in front,
/// no second click, a clean end, and the same peak level as the others.
pub fn trim(name: &str, wave: &[f32]) -> Option<Vec<f32>> {
    let snd = sound(name)?;
    let top = wave.iter().fold(0f32, |m, x| m.max(x.abs()));
    if top < 0.003 {
        return None;
    }
    let keep = (snd.keep * RATE as f64) as usize;
    let first = wave.iter().position(|x| x.abs() > top * 0.03)?;
    let (a, b) = if name == "riser" {
        // What matters is the climb, so keep what comes before the loudest part.
        let win = RATE as usize / 20;
        let loud = |c: &[f32]| c.iter().map(|x| x * x).sum::<f32>();
        let best = wave
            .chunks(win)
            .enumerate()
            .max_by(|x, y| loud(x.1).total_cmp(&loud(y.1)))
            .map_or(0, |(i, _)| i);
        let b = ((best + 1) * win).min(wave.len());
        (b.saturating_sub(keep).max(first.min(b - 1)), b)
    } else {
        // A few milliseconds of run-up, so the attack is whole.
        let a = first.saturating_sub(RATE as usize / 250);
        (a, (a + keep).min(wave.len()))
    };
    let part = &wave[a..b];
    let top = part.iter().fold(1e-6f32, |m, x| m.max(x.abs()));
    let (n, rise) = (part.len(), 48usize);
    let fall = if name == "riser" {
        RATE as usize / 100
    } else {
        n / 4
    }
    .max(1);
    Some(
        part.iter()
            .enumerate()
            .map(|(i, x)| {
                let edge = (i as f32 / rise as f32)
                    .min((n - 1 - i) as f32 / fall as f32)
                    .min(1.0);
                x / top * 0.89 * edge
            })
            .collect(),
    )
}

/// Decode any sound file to mono samples at [`RATE`].
pub fn decode(path: &Path) -> crate::MediaResult<Vec<f32>> {
    let raw = path.with_extension("pcm");
    let done = crate::ffmpeg::run(&[
        "-y".into(),
        "-i".into(),
        path.to_string_lossy().into(),
        "-t".into(),
        "20".into(),
        "-ac".into(),
        "1".into(),
        "-ar".into(),
        RATE.to_string(),
        "-f".into(),
        "s16le".into(),
        raw.to_string_lossy().into(),
    ]);
    let bytes = std::fs::read(&raw);
    let _ = std::fs::remove_file(&raw);
    done?;
    let bytes = bytes.map_err(|e| crate::MediaError::Other(format!("{}: {e}", raw.display())))?;
    Ok((0..bytes.len() / 2)
        .map(|i| i16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]) as f32 / 32_768.0)
        .collect())
}

/// Write samples as a 16-bit mono WAV file.
pub fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    let bytes = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    for x in samples {
        out.extend(((x.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_audible_clean_and_repeatable() {
        for s in SOUNDS.iter().filter(|s| s.seconds > 0.0) {
            for v in 0..VARIANTS {
                let a = synth(s.name, v).unwrap();
                let top = a.iter().fold(0f32, |m, x| m.max(x.abs()));
                assert!(a.iter().all(|x| x.is_finite()), "{} {v}", s.name);
                assert!((0.5..=0.9).contains(&top), "{} {v}: peak {top}", s.name);
                assert_eq!(a[0], 0.0, "{} starts with a click", s.name);
                assert!(
                    a.last().unwrap().abs() < 0.01,
                    "{} ends with a click",
                    s.name
                );
                assert_eq!(a, synth(s.name, v).unwrap());
            }
            assert_ne!(synth(s.name, 0), synth(s.name, 1), "{}", s.name);
        }
        assert!(synth("kazoo", 0).is_none());
        assert!(synth("cash", 0).is_none(), "only recorded");
    }

    #[test]
    fn peaks_are_where_the_sound_lands() {
        let at = |n: &str| peak(n, &synth(n, 0).unwrap());
        assert!((at("whoosh") - 0.275).abs() < 0.12, "{}", at("whoosh"));
        assert!(at("pop") < 0.02);
        assert!(at("impact") < 0.1);
        assert!((at("riser") - 1.6).abs() < 0.01);
    }

    #[test]
    fn a_recording_is_cut_to_its_sound() {
        // Half a second of silence, a click, silence, another click.
        let mut wave = vec![0f32; RATE as usize * 2];
        for at in [24_000, 60_000] {
            for i in 0..500 {
                wave[at + i] = 0.3 * (1.0 - i as f32 / 500.0) * if i % 2 == 0 { 1.0 } else { -1.0 };
            }
        }
        let cut = trim("click", &wave).unwrap();
        assert!(cut.len() <= (0.22 * RATE as f64) as usize, "one click only");
        assert!(peak("click", &cut) < 0.02, "starts at once");
        assert!(
            cut.iter().fold(0f32, |m, x| m.max(x.abs())) > 0.8,
            "made loud enough"
        );
        assert!(
            trim("click", &[0.0; 1000]).is_none(),
            "silence is not a sound"
        );
    }

    #[test]
    fn every_sound_has_a_recording() {
        for s in SOUNDS {
            assert!(!s.recordings.is_empty(), "{}", s.name);
            for r in s.recordings {
                assert!(r.url().ends_with("-hq.mp3") && !r.author.is_empty());
            }
        }
    }
}
