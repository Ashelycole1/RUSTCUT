//! Which H.264 encoder makes drafts: previews, playback pieces and proxies.
//!
//! That is libx264 at its fastest preset until a hardware encoder has shown, on
//! this machine and with this FFmpeg, that it both works and is clearly faster.
//! Being listed by FFmpeg proves neither: builds list encoders for hardware
//! that is not there, and older graphics chips lose to x264 at preview sizes.
//! Exports never use this; they are always libx264 for its quality.

use crate::ffmpeg::{self, MediaResult};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    X264,
    Qsv,
    Nvenc,
    Amf,
    VideoToolbox,
}

impl Encoder {
    const HARDWARE: [Encoder; 4] = [
        Encoder::Nvenc,
        Encoder::Qsv,
        Encoder::Amf,
        Encoder::VideoToolbox,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Encoder::X264 => "libx264",
            Encoder::Qsv => "h264_qsv",
            Encoder::Nvenc => "h264_nvenc",
            Encoder::Amf => "h264_amf",
            Encoder::VideoToolbox => "h264_videotoolbox",
        }
    }

    /// Output options for draft quality.
    pub fn draft_args(self) -> Vec<String> {
        let settings = match self {
            Encoder::X264 => "-preset ultrafast -crf 26 -profile:v high -pix_fmt yuv420p",
            Encoder::Qsv => "-preset veryfast -global_quality 26 -pix_fmt nv12",
            Encoder::Nvenc => "-preset p1 -rc vbr -cq 26 -b:v 0 -pix_fmt yuv420p",
            Encoder::Amf => "-quality speed -rc cqp -qp_i 26 -qp_p 26 -pix_fmt yuv420p",
            Encoder::VideoToolbox => "-q:v 55 -pix_fmt yuv420p",
        };
        ["-c:v", self.name()]
            .into_iter()
            .chain(settings.split(' '))
            .map(String::from)
            .collect()
    }
}

static CHOICE: Mutex<Option<Encoder>> = Mutex::new(None);

fn choice() -> std::sync::MutexGuard<'static, Option<Encoder>> {
    CHOICE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Run a draft encode with the best encoder known, and again with libx264 if a
/// hardware encoder fails (its driver can go away while we run).
pub(crate) fn with_draft_encoder<T>(run: impl Fn(Encoder) -> MediaResult<T>) -> MediaResult<T> {
    attempt(draft_encoder(), run)
}

fn attempt<T>(first: Encoder, run: impl Fn(Encoder) -> MediaResult<T>) -> MediaResult<T> {
    match first {
        Encoder::X264 => run(Encoder::X264),
        hw => run(hw).or_else(|_| {
            let r = run(Encoder::X264);
            // Only when x264 manages the same job was the hardware to blame.
            if r.is_ok() {
                *choice() = Some(Encoder::X264);
            }
            r
        }),
    }
}

/// The encoder for drafts. Never waits: the trial runs later, on its own thread,
/// and its outcome is kept for the next start.
pub fn draft_encoder() -> Encoder {
    static ASKED: AtomicBool = AtomicBool::new(false);
    if let Some(c) = *choice() {
        return c;
    }
    if !ASKED.swap(true, Ordering::Relaxed) {
        if let Some(c) = remembered() {
            *choice() = Some(c);
            return c;
        }
        std::thread::spawn(|| {
            // Whoever asked wants the processor now.
            std::thread::sleep(Duration::from_secs(30));
            let (best, _) = trial();
            *choice() = Some(best.unwrap_or(Encoder::X264));
            if let (Some(best), Some(f)) = (best, memo()) {
                let _ = std::fs::write(f, best.name());
            }
        });
    }
    Encoder::X264
}

/// Where the outcome is kept, per FFmpeg build.
fn memo() -> Option<PathBuf> {
    let t = ffmpeg::tools().ok()?;
    let key = crate::cache::source_key("draft encoder", &t.ffmpeg);
    Some(std::env::temp_dir().join(format!("cinemind-encoder-{key}.txt")))
}

fn remembered() -> Option<Encoder> {
    let name = std::fs::read_to_string(memo()?).ok()?;
    std::iter::once(Encoder::X264)
        .chain(Encoder::HARDWARE)
        .find(|e| e.name() == name.trim())
}

/// Encode the same few seconds with each encoder in turn, three rounds, starting
/// the process included. A hardware encoder has to beat x264 by a fifth to be
/// worth its lower quality. Returns the best time of each encoder that works,
/// and the winner, or None if the machine was too busy to tell: x264 suffers
/// from other work far more than hardware does.
pub fn trial() -> (Option<Encoder>, Vec<(Encoder, Duration)>) {
    let encode = |e: Encoder| {
        let mut args: Vec<String> = "-y -f lavfi -i testsrc2=s=960x540:r=30:d=4"
            .split(' ')
            .map(String::from)
            .collect();
        args.extend(e.draft_args());
        args.extend(["-f", "null", "-"].map(String::from));
        let t = Instant::now();
        ffmpeg::run(&args).ok().map(|_| t.elapsed())
    };
    let mut best: Vec<(Encoder, Duration)> = std::iter::once(Encoder::X264)
        .chain(Encoder::HARDWARE)
        .filter_map(|e| Some((e, encode(e)?)))
        .collect();
    for _ in 0..2 {
        for (e, t) in &mut best {
            if let Some(again) = encode(*e) {
                *t = again.min(*t);
            }
        }
    }
    let choice = match best.first() {
        // Four seconds of video must not take longer than two.
        Some((Encoder::X264, base)) if *base < Duration::from_secs(2) => best
            .iter()
            .filter(|(e, t)| *e == Encoder::X264 || *t < base.mul_f64(0.8))
            .min_by_key(|b| b.1)
            .map(|b| b.0),
        _ => None,
    };
    (choice, best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MediaError;

    #[test]
    fn a_failing_hardware_encoder_falls_back_to_x264() {
        let tried = Mutex::new(vec![]);
        let made = attempt(Encoder::Nvenc, |e| {
            tried.lock().unwrap().push(e);
            match e {
                Encoder::X264 => Ok("made"),
                _ => Err(MediaError::Other("no device".into())),
            }
        });
        assert_eq!(made.unwrap(), "made");
        assert_eq!(*tried.lock().unwrap(), [Encoder::Nvenc, Encoder::X264]);
        // A job that fails either way reports the error of the encoder we trust.
        let e = attempt(Encoder::Nvenc, |e| -> MediaResult<()> {
            Err(MediaError::Other(e.name().into()))
        });
        assert_eq!(e.unwrap_err().to_string(), "libx264");
    }

    #[test]
    fn the_trial_only_reports_encoders_that_work() {
        if ffmpeg::tools().is_err() {
            eprintln!("skipping: ffmpeg not found");
            return;
        }
        let (best, times) = trial();
        eprintln!("draft encoder: {best:?} from {times:?}");
        assert_eq!(times[0].0, Encoder::X264);
        assert!(best.is_none_or(|b| times.iter().any(|t| t.0 == b)));
    }
}
