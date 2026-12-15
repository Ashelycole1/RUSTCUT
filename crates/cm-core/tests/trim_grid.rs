//! Trimming must be able to put an off-grid edge back on a frame. Snapping the
//! trim *distance* rounded sub-frame corrections to zero; snapping the
//! resulting *edge* lands it on the frame grid.
use cm_core::edit::{trim_end, trim_start};
use cm_core::*;

fn card(start: Rational, duration: Rational) -> (Project, String) {
    let mut p = Project::new("t", Settings::preset(Aspect::Landscape));
    let c = Clip::with_source(
        ClipSource::Color {
            color: "#000000".into(),
        },
        start,
        duration,
    );
    let id = c.id.clone();
    p.tracks[0].clips.push(c);
    (p, id)
}

#[test]
fn trimming_puts_off_grid_edges_on_frames() {
    let fps = Rational::new(30, 1);
    // 27.2094 s to 30.8281 s: neither edge is on a 30 fps frame.
    let (mut p, id) = card(Rational::new(272094, 10000), Rational::new(36187, 10000));
    let c = p.tracks[0].clips[0].clone();

    let to = Rational::new(816, 30); // 27.2 s
    trim_start(&p, &id, to - c.start, false)
        .unwrap()
        .apply(&mut p)
        .unwrap();
    let c = p.tracks[0].clips[0].clone();
    assert_eq!(c.start, to);

    let end = Rational::new(925, 30); // 30.8333 s
    trim_end(&p, &id, c.end() - end, false)
        .unwrap()
        .apply(&mut p)
        .unwrap();
    let c = p.tracks[0].clips[0].clone();
    assert_eq!(c.end(), end);
    assert_eq!(c.start.snap_to_frame(fps), c.start);
}
