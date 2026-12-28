//! A reference video becomes numbers an editor can follow, and an edit can be
//! measured against it.
use cm_director::reference::{compare, profile};

#[test]
fn profile_reads_pacing_beat_sync_and_look() {
    // 10 s: slow first half (2.5 s shots), fast second half (0.5 s shots).
    let cuts = [2.5, 5.0, 5.5, 6.0, 6.5, 7.0, 7.5, 8.0, 8.5, 9.0, 9.5];
    let beats: Vec<f64> = (0..20).map(|i| i as f64 * 0.5).collect();
    let p = profile(
        10.0,
        &cuts,
        &beats,
        Some(120.0),
        Some(-9.0),
        Some((0.7, 0.6)),
    );
    assert_eq!(p["shots"], 12);
    assert!((p["avg_shot"].as_f64().unwrap() - 10.0 / 12.0).abs() < 1e-6);
    assert_eq!(p["first_cut"], 2.5);
    assert_eq!(p["on_beat"], 1.0);
    assert_eq!(p["pace"], "speeds up");
    let d = p["description"].as_str().unwrap();
    assert!(d.contains("12 shots"), "{d}");
    assert!(d.contains("120 BPM"), "{d}");
    assert!(d.contains("bright"), "{d}");
}

#[test]
fn a_single_shot_has_no_cuts() {
    let p = profile(8.0, &[], &[], None, None, None);
    assert_eq!(p["shots"], 1);
    assert!(p["first_cut"].is_null());
    assert!(p["on_beat"].is_null());
}

#[test]
fn comparison_says_how_to_close_the_gap() {
    let reference = profile(
        30.0,
        &(1..30).map(|i| i as f64).collect::<Vec<_>>(),
        &[],
        None,
        None,
        None,
    );
    // The edit: 30 s cut into 6 shots of 5 s.
    let c = compare(&reference, 30.0, &[5.0, 10.0, 15.0, 20.0, 25.0]);
    assert_eq!(c["edit"]["shots"], 6);
    assert!((c["shot_length_ratio"].as_f64().unwrap() - 5.0).abs() < 1e-6);
    assert_eq!(c["target_shots"], 30);
    let advice = c["advice"].as_array().unwrap();
    assert!(advice[0].as_str().unwrap().contains("faster"), "{advice:?}");
}

#[test]
fn a_reference_is_measured_shown_and_kept_off_the_timeline() {
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = dir.path().join("ref.mp4");
    cm_media::ffmpeg::run(
        &[
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "smptebars=s=640x360:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=f=440:d=4",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0[v]",
            "-map",
            "[v]",
            "-map",
            "2:a",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            clip.to_str().unwrap(),
        ]
        .map(String::from),
    )
    .unwrap();
    let st = cm_director::Studio::new(dir.path().to_path_buf());
    let call = |name: &str, args: serde_json::Value| cm_director::call(&st, name, &args, "agent");
    call("project_create", serde_json::json!({"name": "Ref", "aspect": "16:9", "dir": dir.path().join("p").display().to_string()})).unwrap();
    let r = call(
        "reference_add",
        serde_json::json!({"source": clip.display().to_string(), "note": "the pacing"}),
    )
    .unwrap();
    assert_eq!(r.data["profile"]["shots"], 2, "{}", r.summary);
    assert!(
        r.image.as_ref().is_some_and(|p| p.is_file()),
        "a contact sheet to look at"
    );
    let id = r.data["asset_id"].as_str().unwrap().to_string();
    let err = call(
        "timeline_add_clip",
        serde_json::json!({"asset_id": id, "start": 0}),
    )
    .unwrap_err();
    assert!(err.contains("reference"), "{err}");
    assert_eq!(
        call("reference_list", serde_json::json!({})).unwrap().data["references"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Unused references don't block export.
    let critic = call("review_run_critic", serde_json::json!({})).unwrap();
    assert!(
        !critic.data.to_string().contains("license_nc"),
        "{}",
        critic.data
    );
}

#[test]
fn full_frame_broll_counts_as_cuts_but_pip_does_not() {
    use cm_director::reference::{picture_cuts, Layer};
    // One 30 s main shot; B-roll over 5-8 and 8-12 (two shots back to back);
    // a small picture-in-picture over 20-25 changes nothing about the cut.
    let main = [Layer {
        start: 0.0,
        end: 30.0,
        full_frame: true,
    }];
    let over = [
        Layer {
            start: 5.0,
            end: 8.0,
            full_frame: true,
        },
        Layer {
            start: 8.0,
            end: 12.0,
            full_frame: true,
        },
        Layer {
            start: 20.0,
            end: 25.0,
            full_frame: false,
        },
    ];
    assert_eq!(picture_cuts(&main, &over, 30.0), vec![5.0, 8.0, 12.0]);
}

#[test]
fn a_picture_a_link_to_one_and_a_page_with_one_can_be_followed() {
    use std::io::{BufRead, BufReader, Write};
    if cm_media::tools().is_err() {
        eprintln!("skipping: ffmpeg not found");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let pic = dir.path().join("look.jpg");
    cm_media::ffmpeg::run(
        &[
            "-y",
            "-f",
            "lavfi",
            "-i",
            "smptebars=s=320x180:d=1",
            "-frames:v",
            "1",
            &pic.display().to_string(),
        ]
        .map(String::from),
    )
    .unwrap();
    let bytes = std::fs::read(&pic).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let page = format!("<html><head><meta property=\"og:image\" content=\"{base}/shared?a=1&amp;b=2\"></head></html>");
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let mut s = s.unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            let _ = r.read_line(&mut line);
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                    break;
                }
            }
            let (t, b): (_, &[u8]) = if line.contains("/pin") {
                ("text/html; charset=utf-8", page.as_bytes())
            } else {
                ("image/jpeg", &bytes)
            };
            let _ = write!(s, "HTTP/1.1 200 OK\r\ncontent-type: {t}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", b.len());
            if !line.starts_with("HEAD") {
                let _ = s.write_all(b);
            }
        }
    });
    let st = cm_director::Studio::new(dir.path().to_path_buf());
    let call = |name: &str, args: serde_json::Value| cm_director::call(&st, name, &args, "agent");
    call("project_create", serde_json::json!({"name": "Ref", "aspect": "16:9", "dir": dir.path().join("p").display().to_string()})).unwrap();
    for source in [
        pic.display().to_string(),
        format!("{base}/look.jpg?w=300"),
        format!("{base}/pin/1"),
    ] {
        let r = call("reference_add", serde_json::json!({"source": source}))
            .unwrap_or_else(|e| panic!("{source}: {e}"));
        assert_eq!(r.data["kind"], "image", "{source}");
        assert!(r.image.is_some_and(|p| p.is_file()), "{source}");
        assert_eq!(r.data["note"].is_string(), source.contains("/pin"));
        let id = r.data["asset_id"].clone();
        let e = call(
            "timeline_add_clip",
            serde_json::json!({"asset_id": id, "start": 0}),
        );
        assert!(e.unwrap_err().contains("reference"));
    }
    let list = call("reference_list", serde_json::json!({})).unwrap();
    assert!(list.data["references"][0]["profile"]["description"].is_string());
}
