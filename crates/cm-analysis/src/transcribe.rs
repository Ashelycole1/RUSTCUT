//! Speech to text with word timings. Local first:
//! 1. `whisper-cli` (whisper.cpp) — true word timestamps.
//! 2. FFmpeg's built-in `whisper` filter — segment timestamps, words spread by length.
//! 3. OpenAI's API — only when `RUSTCUT_CLOUD_WHISPER=1` and `OPENAI_API_KEY` is set.

use cm_media::ffmpeg::{filter_path, has_filter, run};
use cm_media::{MediaError, MediaResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TWord {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transcript {
    pub backend: String,
    pub language: Option<String>,
    pub text: String,
    pub words: Vec<TWord>,
}

/// Where RustCut keeps downloaded models.
pub fn models_dir() -> PathBuf {
    if let Some(d) = cm_core::home::var("MODELS") {
        return PathBuf::from(d);
    }
    cm_core::home::find_user_file("models").unwrap_or_else(|| PathBuf::from("models"))
}

/// The whisper ggml model to use, if one is present.
pub fn find_model() -> Option<PathBuf> {
    if let Some(m) = cm_core::home::var("WHISPER_MODEL") {
        let p = PathBuf::from(m);
        if p.is_file() {
            return Some(p);
        }
    }
    let dir = models_dir();
    // The most accurate one installed; whoever added a big one wants it used.
    for name in [
        "ggml-large-v3-turbo.bin",
        "ggml-large-v3-turbo-q5_0.bin",
        "ggml-medium.bin",
        "ggml-small.bin",
        "ggml-small.en.bin",
        "ggml-base.bin",
        "ggml-base.en.bin",
        "ggml-tiny.bin",
        "ggml-tiny.en.bin",
    ] {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn find_cli() -> Option<PathBuf> {
    if let Some(p) = cm_core::home::var("WHISPER_CLI") {
        return Some(PathBuf::from(p));
    }
    let exe = if cfg!(windows) {
        "whisper-cli.exe"
    } else {
        "whisper-cli"
    };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.push(models_dir().join("bin"));
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file())
}

/// Which backends are usable right now, for `doctor` and the agent.
pub fn backends() -> Vec<(&'static str, bool, String)> {
    let model = find_model();
    vec![
        (
            "whisper-cli",
            find_cli().is_some() && model.is_some(),
            format!("cli={:?} model={:?}", find_cli(), model),
        ),
        (
            "ffmpeg-whisper",
            has_filter("whisper") && model.is_some(),
            format!("filter={} model={:?}", has_filter("whisper"), model),
        ),
        (
            "openai",
            std::env::var("OPENAI_API_KEY").is_ok()
                && cm_core::home::var("CLOUD_WHISPER")
                    .map(|v| v == "1")
                    .unwrap_or(false),
            "needs OPENAI_API_KEY and RUSTCUT_CLOUD_WHISPER=1".into(),
        ),
    ]
}

fn extract_wav(src: &Path, out: &Path) -> MediaResult<()> {
    run(&[
        "-y".into(),
        "-i".into(),
        src.to_string_lossy().into(),
        "-vn".into(),
        "-ac".into(),
        "1".into(),
        "-ar".into(),
        "16000".into(),
        "-c:a".into(),
        "pcm_s16le".into(),
        out.to_string_lossy().into(),
    ])
    .map(|_| ())
}

/// Drop what Whisper writes about sounds nobody said: "(audience laughs)",
/// "[Music]", music notes. Captions show words, not stage directions.
pub fn drop_notes(words: Vec<TWord>) -> Vec<TWord> {
    let mut out: Vec<TWord> = vec![];
    let mut held: Vec<TWord> = vec![];
    for w in words {
        let t = w.text.trim();
        if held.is_empty() && !t.starts_with(['(', '[']) {
            if t.chars().any(|c| !matches!(c, '♪' | '♫' | '*' | ' ')) {
                out.push(w);
            }
            continue;
        }
        let closes = t
            .trim_end_matches(['.', ',', '!', '?'])
            .ends_with([')', ']']);
        held.push(w);
        if closes {
            held.clear();
        } else if held.len() > 8 {
            // Never closed: it was speech after all.
            out.append(&mut held);
        }
    }
    out.append(&mut held);
    out
}

/// Spread a segment's words over the parts of its time where someone speaks,
/// so no word sits on a pause.
pub fn spread_in_speech(text: &str, start: f64, end: f64, silence: &[(f64, f64)]) -> Vec<TWord> {
    let mut parts = vec![];
    let mut at = start;
    for &(a, b) in silence {
        if b <= at || a >= end {
            continue;
        }
        if a - at > 0.05 {
            parts.push((at, a));
        }
        at = at.max(b);
    }
    if end - at > 0.05 {
        parts.push((at, end));
    }
    let spoken: f64 = parts.iter().map(|(a, b)| b - a).sum();
    if spoken < 0.2 {
        return spread_words(text, start, end);
    }
    let mut words = spread_words(text, 0.0, spoken);
    for w in &mut words {
        // The part this word mostly falls in.
        let mid = (w.start + w.end) / 2.0;
        let mut before = 0.0;
        for (i, (a, b)) in parts.iter().enumerate() {
            let len = b - a;
            if mid <= before + len || i + 1 == parts.len() {
                w.start = a + (w.start - before).clamp(0.0, len);
                w.end = a + (w.end - before).clamp(0.0, len);
                break;
            }
            before += len;
        }
    }
    words
}

/// Spread a segment's words over its time by character length.
pub fn spread_words(text: &str, start: f64, end: f64) -> Vec<TWord> {
    let toks: Vec<&str> = text.split_whitespace().collect();
    if toks.is_empty() {
        return vec![];
    }
    let total: usize = toks.iter().map(|t| t.chars().count() + 1).sum();
    let mut t = start;
    let span = (end - start).max(0.05);
    toks.iter()
        .map(|w| {
            let d = span * (w.chars().count() + 1) as f64 / total as f64;
            let tw = TWord {
                text: w.to_string(),
                start: t,
                end: t + d,
            };
            t += d;
            tw
        })
        .collect()
}

/// Transcribe a media file. `language` is an ISO code or None for auto.
pub fn transcribe(src: &Path, language: Option<&str>, work_dir: &Path) -> MediaResult<Transcript> {
    std::fs::create_dir_all(work_dir)?;
    let wav = work_dir.join("speech-16k.wav");
    extract_wav(src, &wav)?;
    let lang = language.unwrap_or("auto");

    if let (Some(cli), Some(model)) = (find_cli(), find_model()) {
        let base = work_dir.join("whisper-out");
        let out = Command::new(&cli)
            .args([
                "-m",
                &model.to_string_lossy(),
                "-f",
                &wav.to_string_lossy(),
                "-l",
                lang,
                "-ml",
                "1",
                "-sow",
                "-oj",
                "-of",
                &base.to_string_lossy(),
                "-np",
            ])
            .output()?;
        if out.status.success() {
            let j: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(base.with_extension("json"))?)
                    .map_err(|e| MediaError::Other(e.to_string()))?;
            let mut words = vec![];
            for seg in j["transcription"].as_array().cloned().unwrap_or_default() {
                let text = seg["text"].as_str().unwrap_or("").trim().to_string();
                if text.is_empty() {
                    continue;
                }
                let a = seg["offsets"]["from"].as_f64().unwrap_or(0.0) / 1000.0;
                let b = seg["offsets"]["to"].as_f64().unwrap_or(0.0) / 1000.0;
                words.push(TWord {
                    text,
                    start: a,
                    end: b.max(a + 0.02),
                });
            }
            let words = drop_notes(words);
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            return Ok(Transcript {
                backend: "whisper-cli".into(),
                language: j["result"]["language"].as_str().map(String::from),
                text,
                words,
            });
        }
    }

    if let Some(model) = find_model() {
        if has_filter("whisper") {
            let dest = work_dir.join("whisper-ff.json");
            let _ = std::fs::remove_file(&dest);
            // Whisper always decodes a 30 s window: feed it 30 s at a time. Short
            // queues cost the same per call (2.8x slower overall on speech) and
            // cut sentences mid-way, which also hurts accuracy.
            run(&[
                "-y".into(),
                "-i".into(),
                wav.to_string_lossy().into(),
                "-af".into(),
                format!(
                    "whisper=model='{}':language={lang}:queue=30:destination='{}':format=json",
                    filter_path(&model),
                    filter_path(&dest)
                ),
                "-f".into(),
                "null".into(),
                "-".into(),
            ])?;
            let raw = std::fs::read_to_string(&dest).unwrap_or_default();
            let quiet: Vec<_> = crate::silence(&wav, -35.0, 0.25)
                .unwrap_or_default()
                .iter()
                .map(|r| (r.start, r.end))
                .collect();
            let mut words = vec![];
            for line in raw.lines() {
                let line = line.trim().trim_end_matches(',');
                let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                    continue;
                };
                let text = v["text"].as_str().unwrap_or("").trim();
                // Filter reports milliseconds.
                let a = v["start"].as_f64().unwrap_or(0.0) / 1000.0;
                let b = v["end"].as_f64().unwrap_or(0.0) / 1000.0;
                let said = drop_notes(spread_words(text, a, b));
                let said: Vec<_> = said.iter().map(|w| w.text.as_str()).collect();
                words.extend(spread_in_speech(&said.join(" "), a, b, &quiet));
            }
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            return Ok(Transcript {
                backend: "ffmpeg-whisper".into(),
                language: language.map(String::from),
                text,
                words,
            });
        }
    }

    if cm_core::home::var("CLOUD_WHISPER")
        .map(|v| v == "1")
        .unwrap_or(false)
    {
        if let Ok(key) = std::env::var("OPENAI_API_KEY") {
            let mp3 = work_dir.join("speech.mp3");
            run(&[
                "-y".into(),
                "-i".into(),
                wav.to_string_lossy().into(),
                "-b:a".into(),
                "64k".into(),
                mp3.to_string_lossy().into(),
            ])?;
            // Pass the key through a header file so it never shows in process lists.
            let hdr = work_dir.join(".auth-header");
            std::fs::write(&hdr, format!("Authorization: Bearer {key}"))?;
            let out = Command::new("curl")
                .args([
                    "-sS",
                    "https://api.openai.com/v1/audio/transcriptions",
                    "-H",
                ])
                .arg(format!("@{}", hdr.display()))
                .args([
                    "-F",
                    &format!("file=@{}", mp3.display()),
                    "-F",
                    "model=whisper-1",
                    "-F",
                    "response_format=verbose_json",
                    "-F",
                    "timestamp_granularities[]=word",
                ])
                .output();
            let _ = std::fs::remove_file(&hdr);
            let out = out?;
            let v: serde_json::Value = serde_json::from_slice(&out.stdout)
                .map_err(|e| MediaError::Other(format!("cloud whisper: {e}")))?;
            if let Some(err) = v.get("error") {
                return Err(MediaError::Other(format!(
                    "cloud whisper: {}",
                    err["message"]
                )));
            }
            let words = v["words"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|w| TWord {
                    text: w["word"].as_str().unwrap_or("").to_string(),
                    start: w["start"].as_f64().unwrap_or(0.0),
                    end: w["end"].as_f64().unwrap_or(0.0),
                })
                .collect();
            return Ok(Transcript {
                backend: "openai".into(),
                language: v["language"].as_str().map(String::from),
                text: v["text"].as_str().unwrap_or("").to_string(),
                words,
            });
        }
    }

    Err(MediaError::Other(format!(
        "no speech-to-text backend ready. Run `rustcut setup whisper` to download a local model into {}, or set RUSTCUT_CLOUD_WHISPER=1 with OPENAI_API_KEY.",
        models_dir().display()
    )))
}

/// Transcribe only `[start, end)` seconds of a source: long recordings where the
/// edit uses a few minutes needn't be transcribed whole. Word times are in the
/// source's timeline.
pub fn transcribe_range(
    src: &Path,
    start: f64,
    end: f64,
    language: Option<&str>,
    work_dir: &Path,
) -> MediaResult<Transcript> {
    std::fs::create_dir_all(work_dir)?;
    let part = work_dir.join("range.wav");
    run(&[
        "-y".into(),
        "-ss".into(),
        format!("{:.3}", start.max(0.0)),
        "-t".into(),
        format!("{:.3}", (end - start).max(0.1)),
        "-i".into(),
        src.to_string_lossy().into(),
        "-vn".into(),
        "-ar".into(),
        "16000".into(),
        "-ac".into(),
        "1".into(),
        part.to_string_lossy().into(),
    ])?;
    let mut t = transcribe(&part, language, &work_dir.join("asr"))?;
    for w in &mut t.words {
        w.start += start.max(0.0);
        w.end += start.max(0.0);
    }
    Ok(t)
}

/// Put a section's words into a transcript, replacing whatever it had in
/// `[start, end)`. Words stay in time order and the text follows the words.
pub fn merge_section(
    base: Option<Transcript>,
    section: Transcript,
    start: f64,
    end: f64,
) -> Transcript {
    let mut t = match base {
        Some(b) => b,
        None => return section,
    };
    t.words.retain(|w| w.end <= start || w.start >= end);
    t.words.extend(section.words);
    t.words.sort_by(|a, b| a.start.total_cmp(&b.start));
    t.text = t
        .words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    t.backend = section.backend;
    t
}

#[cfg(test)]
mod merge_tests {
    use super::*;
    fn w(text: &str, a: f64) -> TWord {
        TWord {
            text: text.into(),
            start: a,
            end: a + 0.4,
        }
    }
    fn t(words: Vec<TWord>) -> Transcript {
        Transcript {
            backend: "x".into(),
            language: None,
            text: String::new(),
            words,
        }
    }
    #[test]
    fn a_section_replaces_its_range_only() {
        let base = t(vec![
            w("one", 1.0),
            w("bad", 5.0),
            w("wrod", 6.0),
            w("ten", 10.0),
        ]);
        let sec = t(vec![w("good", 5.1), w("word", 6.1)]);
        let m = merge_section(Some(base), sec, 4.0, 8.0);
        assert_eq!(m.text, "one good word ten");
        assert!(
            merge_section(None, t(vec![w("a", 0.0)]), 0.0, 1.0)
                .words
                .len()
                == 1
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_about_sounds_are_not_words() {
        let t = |s: &str| {
            let w = drop_notes(spread_words(s, 0.0, 5.0));
            w.iter()
                .map(|w| w.text.clone())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            t("That's okay. (audience laughs) Next."),
            "That's okay. Next."
        );
        assert_eq!(t("(speaks in foreign language)"), "");
        assert_eq!(t("[Music] ♪ hello"), "hello");
        assert_eq!(
            t("(one two three four five six seven eight nine ten"),
            "(one two three four five six seven eight nine ten"
        );
    }

    #[test]
    fn words_stay_out_of_pauses() {
        let quiet = [(1.0, 3.0)];
        let w = spread_in_speech("one two six ten", 0.0, 4.0, &quiet);
        assert_eq!(w.len(), 4);
        for x in &w {
            assert!(x.end <= 1.0 + 1e-9 || x.start >= 3.0 - 1e-9, "{x:?}");
            assert!(x.end > x.start);
        }
        assert!(w.windows(2).all(|p| p[0].end <= p[1].start + 1e-9));
        // Silent all through: keep the plain spread.
        assert_eq!(
            spread_in_speech("a b", 1.0, 2.0, &quiet),
            spread_words("a b", 1.0, 2.0)
        );
    }

    #[test]
    fn spreads_words_proportionally() {
        let w = spread_words("hi there friend", 1.0, 2.5);
        assert_eq!(w.len(), 3);
        assert!((w[0].start - 1.0).abs() < 1e-9);
        assert!((w[2].end - 2.5).abs() < 1e-9);
        assert!(w[1].end - w[1].start > w[0].end - w[0].start);
    }
}
