//! Speech to text with word timings. Local first:
//! 1. `whisper-cli` (whisper.cpp) — true word timestamps.
//! 2. FFmpeg's built-in `whisper` filter — segment timestamps, words spread by length.
//! 3. OpenAI's API — only when `CINEMIND_CLOUD_WHISPER=1` and `OPENAI_API_KEY` is set.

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

/// Where Cinemind keeps downloaded models.
pub fn models_dir() -> PathBuf {
    if let Ok(d) = std::env::var("CINEMIND_MODELS") {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".cinemind").join("models")
}

/// The whisper ggml model to use, if one is present.
pub fn find_model() -> Option<PathBuf> {
    if let Ok(m) = std::env::var("CINEMIND_WHISPER_MODEL") {
        let p = PathBuf::from(m);
        if p.is_file() {
            return Some(p);
        }
    }
    let dir = models_dir();
    for name in [
        "ggml-small.bin",
        "ggml-base.bin",
        "ggml-base.en.bin",
        "ggml-small.en.bin",
        "ggml-tiny.bin",
        "ggml-tiny.en.bin",
        "ggml-medium.bin",
        "ggml-large-v3-turbo.bin",
    ] {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn find_cli() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("CINEMIND_WHISPER_CLI") {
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
                && std::env::var("CINEMIND_CLOUD_WHISPER")
                    .map(|v| v == "1")
                    .unwrap_or(false),
            "needs OPENAI_API_KEY and CINEMIND_CLOUD_WHISPER=1".into(),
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
                words.extend(spread_words(text, a, b));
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

    if std::env::var("CINEMIND_CLOUD_WHISPER")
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
        "no speech-to-text backend ready. Run `cinemind setup whisper` to download a local model into {}, or set CINEMIND_CLOUD_WHISPER=1 with OPENAI_API_KEY.",
        models_dir().display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spreads_words_proportionally() {
        let w = spread_words("hi there friend", 1.0, 2.5);
        assert_eq!(w.len(), 3);
        assert!((w[0].start - 1.0).abs() < 1e-9);
        assert!((w[2].end - 2.5).abs() < 1e-9);
        assert!(w[1].end - w[1].start > w[0].end - w[0].start);
    }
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
