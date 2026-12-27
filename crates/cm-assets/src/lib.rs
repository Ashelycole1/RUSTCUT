//! # cm-assets
//!
//! Search and fetch free footage, images, music and sound effects, with a
//! machine-readable license for every hit. Every fetch is written to the
//! project's `licenses.json` ledger; `credits_markdown` builds `credits.md`.
//!
//! HTTP goes through the system `curl` so the build stays dependency-light.
//! API keys are read from the environment (or `~/.rustcut/config.json`) and
//! handed to curl via a temporary header file, never on the command line.
#![forbid(unsafe_code)]

use cm_core::License;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Hit {
    pub provider: String,
    pub id: String,
    /// video | image | audio
    pub kind: String,
    pub title: String,
    pub thumbnail: Option<String>,
    pub preview_url: Option<String>,
    pub download_url: String,
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub author: Option<String>,
    pub page_url: Option<String>,
    pub license: License,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Query {
    pub query: String,
    /// video | image | audio | sfx
    pub kind: String,
    /// portrait | landscape | square
    #[serde(default)]
    pub orientation: Option<String>,
    #[serde(default = "per_page")]
    pub limit: u32,
    /// Restrict to one provider.
    #[serde(default)]
    pub provider: Option<String>,
}

fn per_page() -> u32 {
    12
}

/// Read a key from the environment or the user config file.
pub fn key(name: &str) -> Option<String> {
    if let Ok(v) = std::env::var(name) {
        if !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    let cfg = cm_core::home::find_user_file("config.json")?;
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(cfg).ok()?).ok()?;
    v["keys"][name]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn curl_json(url: &str, header: Option<(&str, &str)>) -> Result<serde_json::Value, String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "-L", "--max-time", "25", "-A", "rustcut/0.1"]);
    let hdr_file = match header {
        Some((k, v)) => {
            let f = std::env::temp_dir().join(format!("cm-hdr-{}-{}", std::process::id(), k.len()));
            std::fs::write(&f, format!("{k}: {v}")).map_err(|e| e.to_string())?;
            cmd.arg("-H").arg(format!("@{}", f.display()));
            Some(f)
        }
        None => None,
    };
    let out = cmd.arg(url).output();
    if let Some(f) = hdr_file {
        let _ = std::fs::remove_file(f);
    }
    let out = out.map_err(|e| format!("curl not available: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "request failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| {
        format!(
            "bad JSON from provider: {e}: {}",
            String::from_utf8_lossy(&out.stdout)
                .chars()
                .take(200)
                .collect::<String>()
        )
    })
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn lic(
    id: &str,
    provider: &str,
    author: Option<String>,
    url: Option<String>,
    commercial: bool,
    attribution: bool,
) -> License {
    let attr = author
        .as_ref()
        .map(|a| format!("{} by {a} via {provider}", url.clone().unwrap_or_default()));
    License {
        id: id.into(),
        source_url: url,
        author,
        attribution: attr,
        provider: Some(provider.into()),
        fetched_at: Some(now()),
        commercial_ok: commercial,
        requires_attribution: attribution,
    }
}

/// Creative Commons code (e.g. "by-nc", "cc0") → license record.
fn cc(
    code: &str,
    version: &str,
    provider: &str,
    author: Option<String>,
    url: Option<String>,
) -> License {
    let c = code.to_lowercase();
    let id = match c.as_str() {
        "cc0" => "CC0-1.0".to_string(),
        "pdm" => "Public-Domain".to_string(),
        other => format!(
            "CC-{}-{}",
            other.to_uppercase(),
            if version.is_empty() { "4.0" } else { version }
        ),
    };
    lic(
        &id,
        provider,
        author,
        url,
        !c.contains("nc"),
        c.starts_with("by"),
    )
}

/// Parse a license someone states for media they imported ("CC-BY-3.0",
/// "cc by-nc 4.0", "CC0", "public domain", "own"). Unknown strings are refused so
/// the ledger never guesses.
pub fn license_from_id(
    id: &str,
    author: Option<String>,
    source_url: Option<String>,
) -> Result<License, String> {
    let norm = id.trim().to_lowercase().replace(['_', ' '], "-");
    let simple = |id: &str, commercial: bool, attribute: bool| {
        Ok(lic(
            id,
            "imported",
            author.clone(),
            source_url.clone(),
            commercial,
            attribute,
        ))
    };
    match norm.as_str() {
        "own" | "owned" | "original" => return simple("Own", true, false),
        "public-domain" | "pd" | "pdm" => return simple("Public-Domain", true, false),
        "cc0" | "cc0-1.0" | "cc-0" => return simple("CC0-1.0", true, false),
        _ => {}
    }
    let rest = norm.strip_prefix("cc-").ok_or_else(|| {
        format!("unknown license '{id}': use CC0, CC-BY-4.0, CC-BY-SA-4.0, CC-BY-NC-4.0, Public-Domain or Own")
    })?;
    let (terms, version) = match rest.rfind('-') {
        Some(i)
            if rest[i + 1..]
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.') =>
        {
            (&rest[..i], &rest[i + 1..])
        }
        _ => (rest, ""),
    };
    let valid = ["by", "by-sa", "by-nc", "by-nd", "by-nc-sa", "by-nc-nd"];
    if !valid.contains(&terms) {
        return Err(format!("unknown Creative Commons terms '{terms}'"));
    }
    let mut l = cc(terms, version, "imported", author, source_url);
    l.provider = Some("imported".into());
    Ok(l)
}

pub struct ProviderInfo {
    pub name: &'static str,
    pub kinds: &'static [&'static str],
    pub key_env: Option<&'static str>,
    pub notes: &'static str,
}

pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo { name: "pexels", kinds: &["video", "image"], key_env: Some("PEXELS_API_KEY"), notes: "Free stock video and photos; commercial use allowed." },
    ProviderInfo { name: "pixabay", kinds: &["video", "image"], key_env: Some("PIXABAY_API_KEY"), notes: "Free stock video and images; commercial use allowed." },
    ProviderInfo { name: "openverse", kinds: &["image", "audio"], key_env: None, notes: "Openly licensed images and audio (CC/public domain), no key needed; filtered to commercial-safe licenses." },
    ProviderInfo { name: "freesound", kinds: &["sfx", "audio"], key_env: Some("FREESOUND_API_KEY"), notes: "Sound effects; per-sound CC0/CC-BY licenses." },
];

/// Providers usable now (keys present) for a kind.
pub fn available(kind: &str) -> Vec<&'static ProviderInfo> {
    PROVIDERS
        .iter()
        .filter(|p| p.kinds.contains(&kind) || (kind == "music" && p.kinds.contains(&"audio")))
        .filter(|p| p.key_env.map(|k| key(k).is_some()).unwrap_or(true))
        .collect()
}

fn pexels(q: &Query) -> Result<Vec<Hit>, String> {
    let k = key("PEXELS_API_KEY").ok_or("PEXELS_API_KEY missing")?;
    let orient = q
        .orientation
        .as_deref()
        .map(|o| format!("&orientation={o}"))
        .unwrap_or_default();
    if q.kind == "video" {
        let v = curl_json(
            &format!(
                "https://api.pexels.com/videos/search?query={}&per_page={}{orient}",
                enc(&q.query),
                q.limit
            ),
            Some(("Authorization", &k)),
        )?;
        Ok(v["videos"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|x| {
                let mut files = x["video_files"].as_array()?.clone();
                files.retain(|f| f["file_type"] == "video/mp4");
                // Smallest file that is at least 1080 on the short side, else the largest.
                files.sort_by_key(|f| {
                    f["width"].as_u64().unwrap_or(0) * f["height"].as_u64().unwrap_or(0)
                });
                let best = files
                    .iter()
                    .find(|f| {
                        f["width"]
                            .as_u64()
                            .unwrap_or(0)
                            .min(f["height"].as_u64().unwrap_or(0))
                            >= 1080
                    })
                    .or(files.last())?;
                let author = x["user"]["name"].as_str().map(String::from);
                let page = x["url"].as_str().map(String::from);
                Some(Hit {
                    provider: "pexels".into(),
                    id: x["id"].to_string(),
                    kind: "video".into(),
                    title: page
                        .clone()
                        .unwrap_or_default()
                        .rsplit('/')
                        .nth(1)
                        .unwrap_or("pexels video")
                        .replace('-', " "),
                    thumbnail: x["image"].as_str().map(String::from),
                    preview_url: files
                        .first()
                        .and_then(|f| f["link"].as_str())
                        .map(String::from),
                    download_url: best["link"].as_str()?.to_string(),
                    duration: x["duration"].as_f64(),
                    width: best["width"].as_u64().map(|w| w as u32),
                    height: best["height"].as_u64().map(|h| h as u32),
                    license: lic(
                        "Pexels",
                        "Pexels",
                        author.clone(),
                        page.clone(),
                        true,
                        false,
                    ),
                    author,
                    page_url: page,
                })
            })
            .collect())
    } else {
        let v = curl_json(
            &format!(
                "https://api.pexels.com/v1/search?query={}&per_page={}{orient}",
                enc(&q.query),
                q.limit
            ),
            Some(("Authorization", &k)),
        )?;
        Ok(v["photos"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|x| {
                let author = x["photographer"].as_str().map(String::from);
                let page = x["url"].as_str().map(String::from);
                Some(Hit {
                    provider: "pexels".into(),
                    id: x["id"].to_string(),
                    kind: "image".into(),
                    title: x["alt"].as_str().unwrap_or("pexels photo").to_string(),
                    thumbnail: x["src"]["medium"].as_str().map(String::from),
                    preview_url: x["src"]["large"].as_str().map(String::from),
                    download_url: x["src"]["original"].as_str()?.to_string(),
                    duration: None,
                    width: x["width"].as_u64().map(|w| w as u32),
                    height: x["height"].as_u64().map(|h| h as u32),
                    license: lic(
                        "Pexels",
                        "Pexels",
                        author.clone(),
                        page.clone(),
                        true,
                        false,
                    ),
                    author,
                    page_url: page,
                })
            })
            .collect())
    }
}

fn pixabay(q: &Query) -> Result<Vec<Hit>, String> {
    let k = key("PIXABAY_API_KEY").ok_or("PIXABAY_API_KEY missing")?;
    let orient = match q.orientation.as_deref() {
        Some("portrait") => "&orientation=vertical",
        Some("landscape") => "&orientation=horizontal",
        _ => "",
    };
    let video = q.kind == "video";
    // Pixabay takes its key as a query parameter; it is not logged anywhere.
    let url = if video {
        format!(
            "https://pixabay.com/api/videos/?key={k}&q={}&per_page={}&safesearch=true",
            enc(&q.query),
            q.limit.max(3)
        )
    } else {
        format!("https://pixabay.com/api/?key={k}&q={}&per_page={}&image_type=photo&safesearch=true{orient}", enc(&q.query), q.limit.max(3))
    };
    let v = curl_json(&url, None)?;
    Ok(v["hits"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|x| {
            let author = x["user"].as_str().map(String::from);
            let page = x["pageURL"].as_str().map(String::from);
            let l = lic(
                "Pixabay-Content-License",
                "Pixabay",
                author.clone(),
                page.clone(),
                true,
                false,
            );
            if video {
                let vids = &x["videos"];
                let best = ["large", "medium", "small"]
                    .iter()
                    .map(|s| &vids[*s])
                    .find(|f| f["url"].as_str().map(|u| !u.is_empty()).unwrap_or(false))?;
                Some(Hit {
                    provider: "pixabay".into(),
                    id: x["id"].to_string(),
                    kind: "video".into(),
                    title: x["tags"].as_str().unwrap_or("pixabay video").to_string(),
                    thumbnail: vids["tiny"]["thumbnail"]
                        .as_str()
                        .or(vids["small"]["thumbnail"].as_str())
                        .map(String::from),
                    preview_url: vids["tiny"]["url"].as_str().map(String::from),
                    download_url: best["url"].as_str()?.to_string(),
                    duration: x["duration"].as_f64(),
                    width: best["width"].as_u64().map(|w| w as u32),
                    height: best["height"].as_u64().map(|h| h as u32),
                    license: l,
                    author,
                    page_url: page,
                })
            } else {
                Some(Hit {
                    provider: "pixabay".into(),
                    id: x["id"].to_string(),
                    kind: "image".into(),
                    title: x["tags"].as_str().unwrap_or("pixabay image").to_string(),
                    thumbnail: x["previewURL"].as_str().map(String::from),
                    preview_url: x["webformatURL"].as_str().map(String::from),
                    download_url: x["largeImageURL"].as_str()?.to_string(),
                    duration: None,
                    width: x["imageWidth"].as_u64().map(|w| w as u32),
                    height: x["imageHeight"].as_u64().map(|h| h as u32),
                    license: l,
                    author,
                    page_url: page,
                })
            }
        })
        .collect())
}

/// Whether an audio hit of this length suits the requested kind. Openverse leaves
/// `category` empty on most audio, so music and sound effects are told apart by length.
fn suits_kind(kind: &str, duration: Option<f64>) -> bool {
    match (kind, duration) {
        ("music", Some(d)) => d >= 20.0,
        ("sfx", Some(d)) => d <= 15.0,
        _ => true,
    }
}

fn openverse(q: &Query) -> Result<Vec<Hit>, String> {
    let wanted = q.limit.max(1) as usize;
    let mut hits = match q.kind.as_str() {
        "sfx" => {
            let tagged = openverse_page(q, "&category=sound_effect", wanted)?;
            if tagged.is_empty() {
                openverse_page(q, "", wanted * 3)?
            } else {
                tagged
            }
        }
        "music" => openverse_page(q, "", (wanted * 3).max(20))?,
        _ => openverse_page(q, "", wanted)?,
    };
    hits.retain(|h| suits_kind(&q.kind, h.duration));
    hits.truncate(wanted);
    Ok(hits)
}

fn openverse_page(q: &Query, extra: &str, page_size: usize) -> Result<Vec<Hit>, String> {
    let audio = matches!(q.kind.as_str(), "audio" | "music" | "sfx");
    let ep = if audio { "audio" } else { "images" };
    let v = curl_json(
        &format!(
            "https://api.openverse.org/v1/{ep}/?q={}&license_type=commercial&page_size={}{extra}",
            enc(&q.query),
            page_size.min(50)
        ),
        None,
    )?;
    Ok(v["results"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|x| {
            let author = x["creator"].as_str().map(String::from);
            let page = x["foreign_landing_url"].as_str().map(String::from);
            let mut l = cc(
                x["license"].as_str().unwrap_or("unknown"),
                x["license_version"].as_str().unwrap_or(""),
                "Openverse",
                author.clone(),
                page.clone(),
            );
            if let Some(a) = x["attribution"].as_str() {
                l.attribution = Some(a.to_string());
            }
            Some(Hit {
                provider: "openverse".into(),
                id: x["id"].as_str()?.to_string(),
                kind: if audio {
                    "audio".into()
                } else {
                    "image".into()
                },
                title: x["title"].as_str().unwrap_or("untitled").to_string(),
                thumbnail: x["thumbnail"].as_str().map(String::from),
                preview_url: x["url"].as_str().map(String::from),
                download_url: x["url"].as_str()?.to_string(),
                duration: x["duration"].as_f64().map(|ms| ms / 1000.0),
                width: x["width"].as_u64().map(|w| w as u32),
                height: x["height"].as_u64().map(|h| h as u32),
                license: l,
                author,
                page_url: page,
            })
        })
        .collect())
}

fn freesound(q: &Query) -> Result<Vec<Hit>, String> {
    let k = key("FREESOUND_API_KEY").ok_or("FREESOUND_API_KEY missing")?;
    let v = curl_json(
        &format!("https://freesound.org/apiv2/search/text/?query={}&page_size={}&fields=id,name,username,license,duration,previews,url,images", enc(&q.query), q.limit),
        Some(("Authorization", &format!("Token {k}"))),
    )?;
    Ok(v["results"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|x| {
            let lurl = x["license"].as_str().unwrap_or("");
            let code = if lurl.contains("publicdomain/zero") {
                "cc0"
            } else if lurl.contains("by-nc") {
                "by-nc"
            } else if lurl.contains("sampling") {
                "sampling+"
            } else if lurl.contains("/by/") {
                "by"
            } else {
                "unknown"
            };
            let author = x["username"].as_str().map(String::from);
            let page = x["url"].as_str().map(String::from);
            let mut l = cc(code, "", "Freesound", author.clone(), page.clone());
            if code == "unknown" || code == "sampling+" {
                l.commercial_ok = false;
            }
            Some(Hit {
                provider: "freesound".into(),
                id: x["id"].to_string(),
                kind: "audio".into(),
                title: x["name"].as_str().unwrap_or("sound").to_string(),
                thumbnail: x["images"]["waveform_m"].as_str().map(String::from),
                preview_url: x["previews"]["preview-hq-mp3"].as_str().map(String::from),
                // Previews are downloadable with a token; originals need OAuth.
                download_url: x["previews"]["preview-hq-mp3"].as_str()?.to_string(),
                duration: x["duration"].as_f64(),
                width: None,
                height: None,
                license: l,
                author,
                page_url: page,
            })
        })
        .collect())
}

/// Search one or all providers for a kind. Errors per provider are collected,
/// not fatal, so one missing key never blocks the rest.
pub fn search(q: &Query) -> (Vec<Hit>, Vec<String>) {
    let mut hits = vec![];
    let mut errors = vec![];
    let names: Vec<&str> = match &q.provider {
        Some(p) => vec![p.as_str()],
        None => available(&q.kind).iter().map(|p| p.name).collect(),
    };
    if names.is_empty() {
        errors.push(format!("no provider ready for kind '{}'. Openverse needs no key (images/audio); set PEXELS_API_KEY or PIXABAY_API_KEY for video, FREESOUND_API_KEY for sfx.", q.kind));
    }
    for n in names {
        let r = match n {
            "pexels" => pexels(q),
            "pixabay" => pixabay(q),
            "openverse" => openverse(q),
            "freesound" => freesound(q),
            other => Err(format!("unknown provider '{other}'")),
        };
        match r {
            Ok(h) => hits.extend(h),
            Err(e) => errors.push(format!("{n}: {e}")),
        }
    }
    (hits, errors)
}

/// Download a hit into `dir` and append it to the ledger. Returns the file path.
pub fn fetch(hit: &Hit, dir: &Path, ledger: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let ext = hit
        .download_url
        .split('?')
        .next()
        .and_then(|u| u.rsplit('.').next())
        .filter(|e| e.len() <= 4)
        .unwrap_or(match hit.kind.as_str() {
            "video" => "mp4",
            "audio" => "mp3",
            _ => "jpg",
        });
    let safe: String = hit
        .title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .take(6)
        .collect::<Vec<_>>()
        .join("-");
    let file = dir.join(format!(
        "{}-{}-{}.{}",
        hit.provider,
        hit.id,
        safe,
        ext.to_lowercase()
    ));
    if !file.exists() {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-sS",
            "-L",
            "--fail",
            "--max-time",
            "300",
            "--max-filesize",
            "800000000",
            "-A",
            "rustcut/0.1",
            "-o",
        ])
        .arg(&file);
        let hdr = if hit.provider == "freesound" {
            key("FREESOUND_API_KEY").map(|k| {
                let f = std::env::temp_dir().join(format!("cm-fs-{}", std::process::id()));
                let _ = std::fs::write(&f, format!("Authorization: Token {k}"));
                cmd.arg("-H").arg(format!("@{}", f.display()));
                f
            })
        } else {
            None
        };
        let st = cmd.arg(&hit.download_url).status();
        if let Some(f) = hdr {
            let _ = std::fs::remove_file(f);
        }
        let st = st.map_err(|e| e.to_string())?;
        if !st.success() {
            let _ = std::fs::remove_file(&file);
            return Err(format!("download failed for {}", hit.download_url));
        }
    }
    record(ledger, &file, &hit.title, &hit.id, &hit.license)?;
    Ok(file)
}

/// Download one known file. Nothing is left behind if it fails.
pub fn download(url: &str, file: &Path) -> Result<(), String> {
    let ok = Command::new("curl")
        .args(["-sS", "-L", "--fail", "--max-time", "60"])
        // A stalled connection is dropped early and tried again.
        .args(["--connect-timeout", "10", "--speed-time", "8"])
        .args(["--speed-limit", "1000", "--retry", "2"])
        .args(["--max-filesize", "20000000", "-A", "rustcut/0.1", "-o"])
        .arg(file)
        .arg(url)
        .status()
        .map_err(|e| format!("curl: {e}"))?
        .success();
    if !ok {
        let _ = std::fs::remove_file(file);
        return Err(format!("download failed for {url}"));
    }
    Ok(())
}

/// Write down where a file came from and what its license allows.
pub fn record(
    ledger: &Path,
    file: &Path,
    title: &str,
    id: &str,
    license: &License,
) -> Result<(), String> {
    let mut entries: Vec<serde_json::Value> = std::fs::read_to_string(ledger)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    entries.retain(|e| e["file"] != file.display().to_string());
    entries.push(serde_json::json!({ "file": file.display().to_string(), "title": title, "provider": license.provider, "id": id, "license": license, "page_url": license.source_url, "author": license.author }));
    std::fs::write(ledger, serde_json::to_string_pretty(&entries).unwrap())
        .map_err(|e| e.to_string())
}

/// credits.md from asset licenses.
pub fn credits_markdown(project: &cm_core::Project) -> String {
    let mut s = format!(
        "# Credits\n\n**{}**\n\nMade with RustCut.\n\n",
        project.name
    );
    // Only what the edit actually uses: fetched-but-unused candidates owe nothing.
    let used: std::collections::BTreeSet<&str> = project
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter_map(|c| c.asset_id())
        .collect();
    let credited: Vec<(&cm_core::Asset, &License)> = project
        .assets
        .values()
        .filter(|a| used.contains(a.id.as_str()))
        .filter_map(|a| a.license.as_ref().map(|l| (a, l)))
        .filter(|(_, l)| l.id != "Own")
        .collect();
    if credited.is_empty() {
        s.push_str("All media is original or owned by the creator.\n");
        return s;
    }
    s.push_str("| Asset | Author | Source | License | Link |\n|---|---|---|---|---|\n");
    for (a, l) in &credited {
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            a.name,
            l.author.as_deref().unwrap_or("-"),
            l.provider.as_deref().unwrap_or("-"),
            l.id,
            l.source_url.as_deref().unwrap_or("-")
        ));
    }
    let attrib: Vec<String> = credited
        .iter()
        .filter(|(_, l)| l.requires_attribution)
        .map(|(a, l)| {
            l.attribution.clone().unwrap_or_else(|| {
                format!(
                    "\"{}\"{} is licensed under {}{}.",
                    a.name,
                    l.author
                        .as_deref()
                        .map(|x| format!(" by {x}"))
                        .unwrap_or_default(),
                    l.id.replace('-', " "),
                    l.source_url
                        .as_deref()
                        .map(|u| format!(" ({u})"))
                        .unwrap_or_default()
                )
            })
        })
        .collect();
    if !attrib.is_empty() {
        s.push_str("\n## Required attributions\n\n");
        for a in attrib {
            s.push_str(&format!("- {a}\n"));
        }
    }
    s
}

#[cfg(test)]
mod tests {

    #[test]
    fn license_ids_parse() {
        let l = license_from_id("CC-BY-3.0", Some("Blender Foundation".into()), None).unwrap();
        assert_eq!(l.id, "CC-BY-3.0");
        assert!(l.commercial_ok && l.requires_attribution);
        let nc = license_from_id("cc by-nc 4.0", None, None).unwrap();
        assert_eq!(nc.id, "CC-BY-NC-4.0");
        assert!(!nc.commercial_ok);
        assert_eq!(license_from_id("CC0", None, None).unwrap().id, "CC0-1.0");
        assert!(license_from_id("own", None, None).unwrap().commercial_ok);
        assert!(license_from_id("all rights reserved maybe", None, None).is_err());
    }

    #[test]
    fn credits_cover_used_assets_only_and_always_attribute() {
        use cm_core::*;
        let mut p = Project::new("Trailer", Settings::preset(Aspect::Landscape));
        let mk = |id: &str, name: &str, lic: License| -> Asset {
            let mut a: Asset = serde_json::from_value(serde_json::json!({
                "id": id, "name": name, "kind": "video", "path": name, "has_video": true
            }))
            .unwrap();
            a.license = Some(lic);
            a
        };
        let film = license_from_id(
            "CC-BY-3.0",
            Some("Blender Foundation".into()),
            Some("https://peach.blender.org".into()),
        )
        .unwrap();
        let spare = license_from_id("CC-BY-4.0", Some("Someone".into()), None).unwrap();
        Operation::AddAsset {
            asset: mk("film", "Big Buck Bunny", film),
        }
        .apply(&mut p)
        .unwrap();
        Operation::AddAsset {
            asset: mk("spare", "Unused Song", spare),
        }
        .apply(&mut p)
        .unwrap();
        p.tracks[0].clips.push(Clip::media(
            "film",
            Rational::ZERO,
            Rational::ZERO,
            Rational::from_secs(2),
        ));
        let md = credits_markdown(&p);
        assert!(md.contains("Big Buck Bunny"));
        assert!(md.contains("Blender Foundation"));
        assert!(md.contains("CC BY 3.0") || md.contains("CC-BY-3.0"));
        assert!(!md.contains("Unused Song"), "{md}");
        assert!(md.contains("## Required attributions"));
    }

    #[test]
    fn music_and_sfx_are_told_apart_by_length() {
        assert!(suits_kind("music", Some(87.6)));
        assert!(!suits_kind("music", Some(3.5)));
        assert!(suits_kind("sfx", Some(2.0)));
        assert!(!suits_kind("sfx", Some(60.0)));
        assert!(suits_kind("music", None));
        assert!(suits_kind("audio", Some(1.0)));
    }

    use super::*;
    #[test]
    fn cc_licenses_classify() {
        assert!(!cc("by-nc", "4.0", "x", None, None).commercial_ok);
        assert!(cc("by", "4.0", "x", None, None).requires_attribution);
        assert!(cc("cc0", "", "x", None, None).commercial_ok);
        assert_eq!(enc("city night"), "city+night");
    }
}
