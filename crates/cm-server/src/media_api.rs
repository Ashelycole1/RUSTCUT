//! Pictures and sound for the editor: composite frames, playable pieces of the
//! edit, and per-asset stills, filmstrips and waveforms. Everything is served
//! from the render cache the agent's tools use, so what one has rendered the
//! other gets for free.

use crate::http::{json, send_file, Request};
use crate::Server;
use cm_core::{Asset, AssetKind, Project, Rational};
use cm_media::cache::{get_or_make, source_key, Cached, Kind};
use cm_media::MediaResult;
use serde_json::json;
use std::net::TcpStream;
use std::path::PathBuf;

fn num(req: &Request, key: &str) -> Option<f64> {
    req.query
        .get(key)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

fn reply(s: &mut TcpStream, req: &Request, r: MediaResult<Cached>) {
    match r {
        Ok(c) => send_file(s, req, &c.path),
        Err(e) => json(s, 500, &json!({"error": e.to_string()})),
    }
}

impl Server {
    fn snapshot(&self) -> Option<(Project, PathBuf)> {
        let ws = self.studio.ws.lock().unwrap();
        ws.as_ref().map(|w| (w.project.clone(), w.dir.clone()))
    }

    /// The asset a request names, the file to read it from (the proxy when it
    /// exists), and the project folder.
    fn asset(&self, req: &Request) -> Option<(Asset, PathBuf, PathBuf)> {
        let ws = self.studio.ws.lock().unwrap();
        let w = ws.as_ref()?;
        let a = w.project.assets.get(req.query.get("asset")?)?;
        let src = a
            .proxy
            .as_deref()
            .map(|p| w.resolve(p))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| w.resolve(&a.path));
        let slim = Asset {
            analysis: Default::default(),
            ..a.clone()
        };
        Some((slim, src, w.dir.clone()))
    }

    /// Composite frame at `t` seconds, for the monitor and storyboard.
    pub(crate) fn frame(&self, s: &mut TcpStream, req: &Request) {
        let t = num(req, "t").unwrap_or(0.0).max(0.0);
        let scale = num(req, "scale").unwrap_or(0.5).clamp(0.1, 1.0);
        let Some((p, dir)) = self.snapshot() else {
            return json(s, 404, &json!({"error": "no project open"}));
        };
        if !p.duration().is_positive() {
            return json(s, 404, &json!({"error": "the timeline is empty"}));
        }
        let fonts = self.studio.fonts_dir.clone();
        let r = cm_media::cached_frame(&p, &dir, Rational::from_secs_f64(t), scale, fonts);
        reply(s, req, r)
    }

    /// One playable piece of the edit, `len` seconds starting at `i * len`, at
    /// preview quality. The editor plays pieces back to back while the next
    /// ones render, so playback starts in seconds.
    pub(crate) fn chunk(&self, s: &mut TcpStream, req: &Request) {
        let i = num(req, "i").unwrap_or(0.0).max(0.0).floor();
        let len = num(req, "len").unwrap_or(3.0).clamp(1.0, 10.0);
        let scale = num(req, "scale").unwrap_or(0.5).clamp(0.1, 1.0);
        let Some((p, dir)) = self.snapshot() else {
            return json(s, 404, &json!({"error": "no project open"}));
        };
        let total = p.duration().as_f64();
        let a = i * len;
        if a >= total - 1e-3 {
            return json(s, 404, &json!({"error": "past the end of the timeline"}));
        }
        let b = (a + len).min(total);
        let r = cm_media::cached_render(
            &p,
            &cm_media::RenderRequest {
                range: Some((Rational::from_secs_f64(a), Rational::from_secs_f64(b))),
                output: PathBuf::new(),
                kind: cm_media::Output::Video {
                    codec: cm_media::Codec::H264,
                    quality: cm_media::Quality::Draft,
                },
                scale,
                loudnorm: false,
                project_dir: dir,
                fonts_dir: self.studio.fonts_dir.clone(),
            },
        );
        reply(s, req, r)
    }

    /// A small still of one asset at a source time, for timeline thumbnails.
    pub(crate) fn thumb(&self, s: &mut TcpStream, req: &Request) {
        let Some((a, src, dir)) = self.asset(req) else {
            return json(s, 404, &json!({"error": "no such asset"}));
        };
        let end = a.duration.map(|d| d.as_f64() - 0.1).unwrap_or(0.0);
        let t = num(req, "t").unwrap_or(0.0).min(end).max(0.0);
        let t = (t * 10.0).round() / 10.0;
        let key = source_key(&format!("thumb {t:.1}"), &src);
        let r = get_or_make(&dir, Kind::Thumb, &key, |f| {
            let mut args: Vec<String> = vec!["-y".into()];
            // A JPEG gives no frame at all once it is asked to seek, even to 0.
            if t > 0.0 {
                args.extend(["-ss".into(), format!("{t:.2}")]);
            }
            args.extend([
                "-i".into(),
                src.display().to_string(),
                "-frames:v".into(),
                "1".into(),
                "-vf".into(),
                "scale=-2:96".into(),
                "-q:v".into(),
                "5".into(),
                "-update".into(),
                "1".into(),
                f.display().to_string(),
            ]);
            cm_media::ffmpeg::run(&args).map(|_| ())
        });
        reply(s, req, r)
    }

    /// The filmstrip of an asset as one JPEG row, or its layout with `meta=1`.
    pub(crate) fn strip(&self, s: &mut TcpStream, req: &Request) {
        let Some((a, src, dir)) = self
            .asset(req)
            .filter(|(a, ..)| a.has_video && a.kind != AssetKind::Audio)
        else {
            return json(
                s,
                404,
                &json!({"error": "no such asset, or no picture in it"}),
            );
        };
        let aspect = a
            .width
            .zip(a.height)
            .map(|(w, h)| w as f64 / h.max(1) as f64)
            .unwrap_or(16.0 / 9.0);
        let duration = a.duration.map(|d| d.as_f64()).unwrap_or(0.0);
        let layout = cm_media::strip_layout(duration, aspect);
        if req.query.get("meta").is_some_and(|m| m == "1") {
            return json(s, 200, &json!(layout));
        }
        let key = source_key(&format!("strip {layout:?}"), &src);
        let r = get_or_make(&dir, Kind::Strip, &key, |f| {
            cm_media::filmstrip(&src, layout, f)
        });
        reply(s, req, r)
    }

    /// Loudness peaks of an asset, 50 per second of source.
    pub(crate) fn waveform(&self, s: &mut TcpStream, req: &Request) {
        const RATE: u32 = 50;
        let Some((a, src, dir)) = self.asset(req).filter(|(a, ..)| a.has_audio) else {
            return json(
                s,
                404,
                &json!({"error": "no such asset, or no sound in it"}),
            );
        };
        let key = source_key(&format!("wave {RATE}"), &src);
        let r = get_or_make(&dir, Kind::Wave, &key, |f| {
            let peaks = cm_media::waveform(&src, RATE)?;
            let duration = a
                .duration
                .map(|d| d.as_f64())
                .unwrap_or(peaks.len() as f64 / RATE as f64);
            // Peaks as text: f32 through JSON would print 0.25 as 0.25 but 0.1
            // as 0.10000000149011612.
            let list: Vec<String> = peaks.iter().map(|p| p.to_string()).collect();
            let text = format!(
                "{{\"rate\":{RATE},\"duration\":{duration},\"peaks\":[{}]}}",
                list.join(",")
            );
            Ok(std::fs::write(f, text)?)
        });
        reply(s, req, r)
    }
}
