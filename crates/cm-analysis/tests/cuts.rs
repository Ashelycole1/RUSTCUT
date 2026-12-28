//! Where speech is cut.
use cm_analysis::{pause_cuts, quiet_edges};

#[test]
fn pauses_are_cut_without_slivers() {
    // Pauses measured in a real talk: two almost touching, then one close behind.
    let quiet = [
        (3.651, 4.025),
        (4.026, 4.414),
        (4.611, 5.136),
        (14.14, 14.574),
        (22.0, 22.578),
    ];
    let cuts = pause_cuts(&quiet, 0.12);
    assert_eq!(cuts.len(), 2, "{cuts:?}");
    assert!((cuts[0].0 - 3.771).abs() < 1e-6 && (cuts[0].1 - 4.294).abs() < 1e-6);
    assert!((cuts[1].0 - 22.12).abs() < 1e-6);
    // Quiet before the first word goes entirely.
    assert_eq!(pause_cuts(&[(0.0, 1.0)], 0.1), [(0.0, 0.9)]);
}

#[test]
fn an_edge_moves_to_the_quiet_beside_a_word() {
    // Sound everywhere but at 0.90-0.95 and 1.40-1.45 s.
    let sr = 16000;
    let pcm: Vec<f32> = (0..sr * 2)
        .map(|i| {
            let t = i as f64 / sr as f64;
            let quiet = (0.90..0.95).contains(&t) || (1.40..1.45).contains(&t);
            if quiet {
                0.0
            } else {
                (t * 2000.0).sin() as f32 * 0.5
            }
        })
        .collect();
    let (a, b) = quiet_edges(&pcm, sr, 1.0, 1.35);
    assert!((0.89..0.96).contains(&a), "{a}");
    assert!((1.39..1.46).contains(&b), "{b}");
}
