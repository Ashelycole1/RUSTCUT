//! Timings of the renderer on real footage, for tuning. Not run by default:
//! `CINEMIND_BENCH_MEDIA=<folder of videos> cargo test -p cm-media --test bench -- --ignored --nocapture`

use cm_core::*;
use cm_media::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn r(s: f64) -> Rational {
    Rational::from_secs_f64(s)
}

fn time(what: &str, n: usize, mut f: impl FnMut(usize)) {
    // CINEMIND_BENCH_ONLY=frame measures just the lines that start so.
    if let Ok(only) = std::env::var("CINEMIND_BENCH_ONLY") {
        if !what.starts_with("proxy of") && !what.starts_with(&only) {
            return;
        }
    }
    let mut ms: Vec<f64> = (0..n)
        .map(|i| {
            let t = Instant::now();
            f(i);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    println!(
        "{what:44} median {:8.1} ms  best {:8.1} ms",
        ms[n / 2],
        ms[0]
    );
}

#[test]
#[ignore]
fn renderer() {
    let media = PathBuf::from(std::env::var("CINEMIND_BENCH_MEDIA").expect("CINEMIND_BENCH_MEDIA"));
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut p = Project::new("bench", Settings::preset(Aspect::Landscape));
    let mut files: Vec<PathBuf> = std::fs::read_dir(media)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    let mut ids = vec![];
    for (i, f) in files.iter().enumerate() {
        let mut a = probe(f).unwrap();
        a.id = format!("a{i}");
        let proxy = dir.join(format!("proxy{i}.mp4"));
        time(&format!("proxy of {}", a.name), 1, |_| {
            make_proxy(f, &proxy).unwrap();
        });
        a.proxy = Some(proxy.display().to_string());
        ids.push(a.id.clone());
        p.assets.insert(a.id.clone(), a);
    }
    for i in 0..200 {
        p.tracks[0].clips.push(Clip::media(
            ids[i % ids.len()].as_str(),
            r((i * 7 % 90) as f64 / 10.0),
            r(i as f64 * 2.0),
            r(2.0),
        ));
    }
    let mut originals = p.clone();
    for a in originals.assets.values_mut() {
        a.proxy = None;
    }
    let out = |n: &str| dir.join(n);
    let frame = |p: &Project, t: f64, scale: f64| {
        render_frame(p, dir, r(t), &out("f.jpg"), scale, None).unwrap();
    };
    let at = [1.0, 31.0, 77.0, 143.0, 251.0];
    time("frame, proxy, 0.5", 20, |i| frame(&p, at[i % 5], 0.5));
    time("frame, original, 0.5", 20, |i| {
        frame(&originals, at[i % 5], 0.5)
    });
    time("frame, original, 1.0", 10, |i| {
        frame(&originals, at[i % 5], 1.0)
    });
    time("key of a frame", 50, |i| {
        let t = r(i as f64);
        let _ = render_key(&p, &request(dir, t, t, Output::Frame, false)).unwrap();
    });
    let times = |k: usize| -> Vec<Rational> {
        (0..36)
            .map(|i| r(0.4 + 2.0 * i as f64 + 72.0 * k as f64))
            .collect()
    };
    time("contact sheet of 36, all new", 3, |k| {
        cached_sheet(&p, dir, &times(k), None).unwrap();
    });
    time("contact sheet of 36, again", 5, |_| {
        assert!(cached_sheet(&p, dir, &times(0), None).unwrap().hit);
    });
    time("contact sheet of 36, one frame changed", 3, |k| {
        let mut q = p.clone();
        q.tracks[0].clips[5].opacity = 0.5 + k as f64 / 10.0;
        cached_sheet(&q, dir, &times(0), None).unwrap();
    });
    let draft = Output::Video {
        codec: Codec::H264,
        quality: Quality::Draft,
    };
    for (what, a, b, loud) in [
        ("preview 3 s", 0.0, 3.0, false),
        ("preview 10 s", 0.0, 10.0, false),
        ("preview 10 s, loudnorm", 0.0, 10.0, true),
        ("preview 60 s, loudnorm", 0.0, 60.0, true),
    ] {
        for (kind, q) in [("proxy", &p), ("original", &originals)] {
            time(&format!("{what}, {kind}"), 3, |_| {
                let mut req = request(dir, r(a), r(b), draft.clone(), loud);
                req.output = out("p.mp4");
                render(q, &req).unwrap();
            });
        }
    }
}

fn request(dir: &Path, a: Rational, b: Rational, kind: Output, loudnorm: bool) -> RenderRequest {
    RenderRequest {
        range: Some((a, b)),
        output: PathBuf::new(),
        kind,
        scale: 0.5,
        loudnorm,
        project_dir: dir.into(),
        fonts_dir: None,
    }
}
