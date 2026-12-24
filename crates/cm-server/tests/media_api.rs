//! The editor's picture and sound endpoints, over HTTP, on real footage.

use cm_director::Studio;
use cm_server::http::local_request;
use cm_server::Server;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

struct Rig {
    port: u16,
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = Server::new(Studio::new(dir.path().to_path_buf()), port);
        std::thread::spawn(move || srv.serve(l));
        let r = Rig { port, dir };
        let p = r.dir.path().join("p").display().to_string();
        r.tool(
            "project_create",
            json!({"name": "m", "aspect": "16:9", "dir": p}),
        );
        r
    }
    /// GETs are safe to repeat: Windows now and then resets a local connection
    /// as the server closes it, which is not what these tests are about.
    fn get(&self, path: &str) -> (u16, Vec<u8>) {
        let ask = || local_request(self.port, "GET", path, None, Duration::from_secs(60));
        ask().or_else(|_| ask()).unwrap()
    }
    fn tool(&self, name: &str, args: Value) -> Value {
        let (c, b) = local_request(
            self.port,
            "POST",
            &format!("/api/tools/{name}"),
            Some(&args),
            Duration::from_secs(120),
        )
        .unwrap();
        let v: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(c, 200, "{name}: {v}");
        v["data"].clone()
    }
    fn import(&self, f: &Path) -> String {
        self.tool("assets_import", json!({"path": f.display().to_string()}))["assets"][0]["id"]
            .as_str()
            .unwrap()
            .to_string()
    }
    /// Width and height of a returned picture.
    fn size(&self, body: &[u8]) -> (u32, u32) {
        let f = self.dir.path().join("got.jpg");
        std::fs::write(&f, body).unwrap();
        let a = cm_media::probe(&f).unwrap();
        (a.width.unwrap(), a.height.unwrap())
    }
}

/// 3 s: one second each of red, green and blue; silent except the middle second.
fn colours(f: &Path) {
    cm_media::ffmpeg::run(
        &[
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=red:s=320x180:r=30:d=1,format=yuv420p[a];color=green:s=320x180:r=30:d=1,format=yuv420p[b];color=blue:s=320x180:r=30:d=1,format=yuv420p[c];[a][b][c]concat=n=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:sample_rate=48000:duration=3,volume='if(between(t,1,2),4,0)':eval=frame",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
            f.to_str().unwrap(),
        ]
        .map(String::from),
    )
    .unwrap();
}

#[test]
fn waveform_and_filmstrip_follow_the_source() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let r = Rig::new();
    let f = r.dir.path().join("rgb.mp4");
    colours(&f);
    let id = r.import(&f);

    let (c, b) = r.get(&format!("/api/waveform?asset={id}"));
    assert_eq!(c, 200);
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(v["rate"], 50);
    assert!((v["duration"].as_f64().unwrap() - 3.0).abs() < 0.1);
    let peaks: Vec<f64> = v["peaks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_f64().unwrap())
        .collect();
    assert!((148..=156).contains(&peaks.len()), "{} peaks", peaks.len());
    assert!(peaks.iter().all(|p| (0.0..=1.0).contains(p)));
    let loudest = |a: usize, b: usize| peaks[a..b].iter().cloned().fold(0.0, f64::max);
    assert!(loudest(60, 90) > 0.3, "{}", loudest(60, 90));
    assert!(loudest(0, 40) < 0.02 && loudest(110, 140) < 0.02);

    let (c, b) = r.get(&format!("/api/strip?asset={id}&meta=1"));
    assert_eq!(c, 200);
    let m: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(m["tile_h"], 54);
    let (n, w, every) = (
        m["count"].as_u64().unwrap() as u32,
        m["tile_w"].as_u64().unwrap() as u32,
        m["every"].as_f64().unwrap(),
    );
    assert_eq!((w, n as f64 * every >= 3.0), (96, true));
    let (c, jpg) = r.get(&format!("/api/strip?asset={id}"));
    assert_eq!(c, 200);
    assert_eq!(r.size(&jpg), (n * w, 54));
    // Tile i shows the source at i * every: read each tile's middle.
    let px = cm_media::ffmpeg::run_stdout(
        &[
            "-v",
            "error",
            "-i",
            r.dir.path().join("got.jpg").to_str().unwrap(),
            "-vf",
            &format!("scale={n}:1:flags=area,format=rgb24"),
            "-f",
            "rawvideo",
            "-",
        ]
        .map(String::from),
    )
    .unwrap();
    for i in 0..n as usize {
        let rgb = &px[i * 3..i * 3 + 3];
        let brightest = (0..3).max_by_key(|c| rgb[*c]).unwrap();
        let t = i as f64 * every;
        assert_eq!(brightest, (t as usize).min(2), "tile {i} at {t} s: {rgb:?}");
    }

    // Kept on disk: asking again renders nothing.
    let files = || {
        let mut v: Vec<_> = std::fs::read_dir(cm_media::cache::dir(&r.dir.path().join("p")))
            .unwrap()
            .flatten()
            .map(|e| (e.file_name(), e.metadata().unwrap().modified().unwrap()))
            .collect();
        v.sort();
        v
    };
    let before = files();
    assert_eq!(r.get(&format!("/api/strip?asset={id}")).1, jpg);
    assert_eq!(r.get(&format!("/api/waveform?asset={id}")).0, 200);
    assert_eq!(files(), before);

    // A photo has a thumbnail as well.
    let photo = r.dir.path().join("photo.jpg");
    cm_media::thumbnail(&f, 0.0, &photo, 640).unwrap();
    let (c, b) = r.get(&format!("/api/thumb?asset={}", r.import(&photo)));
    assert_eq!((c, r.size(&b).1), (200, 96));

    for bad in ["strip", "waveform", "thumb"] {
        assert_eq!(r.get(&format!("/api/{bad}?asset=nope")).0, 404);
        assert_eq!(r.get(&format!("/api/{bad}")).0, 404);
    }
}

#[test]
fn frames_and_pieces_survive_far_edits_and_follow_near_ones() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let r = Rig::new();
    assert_eq!(r.get("/api/frame?t=0").0, 404); // empty timeline
    for i in 0..4 {
        r.tool(
            "timeline_add_color",
            json!({"color": format!("#{i}040{i}0"), "start": i * 5, "duration": 5}),
        );
    }
    let clips = r.tool("project_get_json", json!({}));
    let clips = clips
        .pointer("/project/tracks/0/clips")
        .or_else(|| clips.pointer("/tracks/0/clips"))
        .unwrap()
        .clone();
    let made = || {
        std::fs::read_dir(cm_media::cache::dir(&r.dir.path().join("p")))
            .map(|d| d.count())
            .unwrap_or(0)
    };
    let (c, first) = r.get("/api/frame?t=2&scale=0.2");
    assert_eq!((c, r.size(&first)), (200, (384, 216)));
    let (c, piece) = r.get("/api/chunk?i=0&len=2&scale=0.2");
    assert_eq!(c, 200);
    let n = made();

    // The agent asks for what the editor already showed.
    let v = r.tool("review_render_frame", json!({"time": 2, "scale": 0.2}));
    assert_eq!(std::fs::read(v["path"].as_str().unwrap()).unwrap(), first);
    let url = v["url"].as_str().unwrap();
    assert_eq!(r.get(url), (200, first.clone()));
    assert_eq!(made(), n);

    let patch = |i: usize, o: f64| {
        r.tool(
            "timeline_update_clip",
            json!({"clip_id": clips[i]["id"], "patch": {"opacity": o}}),
        );
    };
    patch(3, 0.3);
    assert_eq!(r.get("/api/frame?t=2&scale=0.2").1, first);
    assert_eq!(r.get("/api/chunk?i=0&len=2&scale=0.2").1, piece);
    assert_eq!(made(), n);
    patch(0, 0.3);
    assert_ne!(r.get("/api/frame?t=2&scale=0.2").1, first);
    assert_ne!(r.get("/api/chunk?i=0&len=2&scale=0.2").1, piece);
    assert_eq!(made(), n + 2);
    assert_eq!(r.get("/api/chunk?i=99&len=2").0, 404);
}
