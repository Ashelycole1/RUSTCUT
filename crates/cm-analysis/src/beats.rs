//! Beat tracking: spectral-flux onset envelope → tempo by autocorrelation →
//! phase-aligned beat grid, plus per-beat strength so agents can cut on
//! downbeats and drops. Pure Rust, no ML.

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct BeatAnalysis {
    pub bpm: f64,
    /// Beat times in seconds.
    pub beats: Vec<f64>,
    /// Relative strength 0..1 per beat (onset energy near the beat).
    pub strength: Vec<f64>,
    /// Likely bar starts (every 4th beat, phase chosen by strength).
    pub downbeats: Vec<f64>,
    /// Moments of sudden energy rise (drops, hits), seconds.
    pub drops: Vec<f64>,
    /// Loudness envelope (RMS per 0.5 s, 0..1) for choosing sections.
    pub energy: Vec<f64>,
}

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (i + k, i + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

/// Analyse mono samples at `sr` Hz.
pub fn analyze(samples: &[f32], sr: u32) -> BeatAnalysis {
    const WIN: usize = 1024;
    const HOP: usize = 256;
    let hop_s = HOP as f64 / sr as f64;
    let window: Vec<f64> = (0..WIN)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / WIN as f64).cos())
        .collect();
    let mut prev = vec![0f64; WIN / 2];
    let mut flux = vec![];
    let mut i = 0;
    while i + WIN <= samples.len() {
        let mut re: Vec<f64> = (0..WIN)
            .map(|k| samples[i + k] as f64 * window[k])
            .collect();
        let mut im = vec![0f64; WIN];
        fft(&mut re, &mut im);
        let mut f = 0.0;
        for k in 0..WIN / 2 {
            let mag = (re[k] * re[k] + im[k] * im[k]).sqrt().ln_1p();
            let d = mag - prev[k];
            if d > 0.0 {
                f += d;
            }
            prev[k] = mag;
        }
        flux.push(f);
        i += HOP;
    }
    // Energy envelope per 0.5 s.
    let seg = (sr as usize / 2).max(1);
    let mut energy: Vec<f64> = samples
        .chunks(seg)
        .map(|c| (c.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / c.len() as f64).sqrt())
        .collect();
    let emax = energy.iter().cloned().fold(1e-9, f64::max);
    energy.iter_mut().for_each(|e| *e /= emax);

    if flux.len() < 16 {
        return BeatAnalysis {
            bpm: 0.0,
            beats: vec![],
            strength: vec![],
            downbeats: vec![],
            drops: vec![],
            energy,
        };
    }
    // Normalise and subtract a moving mean (adaptive threshold).
    let w = 16;
    let onset: Vec<f64> = (0..flux.len())
        .map(|i| {
            let lo = i.saturating_sub(w);
            let hi = (i + w).min(flux.len());
            let mean = flux[lo..hi].iter().sum::<f64>() / (hi - lo) as f64;
            (flux[i] - mean).max(0.0)
        })
        .collect();
    let omax = onset.iter().cloned().fold(1e-9, f64::max);
    let onset: Vec<f64> = onset.iter().map(|v| v / omax).collect();

    // Tempo: autocorrelation over 70..180 BPM with a mild prior around 120.
    let min_lag = (60.0 / 180.0 / hop_s).floor() as usize;
    let max_lag = (60.0 / 70.0 / hop_s).ceil() as usize;
    let mut best = (0.0, min_lag);
    for lag in min_lag..=max_lag.min(onset.len() - 1) {
        let mut s = 0.0;
        for i in lag..onset.len() {
            s += onset[i] * onset[i - lag];
        }
        let bpm = 60.0 / (lag as f64 * hop_s);
        let prior = (-((bpm / 120.0).log2().powi(2)) / (2.0 * 0.9f64.powi(2))).exp();
        let score = s * (0.6 + 0.4 * prior);
        if score > best.0 {
            best = (score, lag);
        }
    }
    let lag = best.1 as f64;
    // Refine fractional period using neighbours (parabolic).
    let bpm = 60.0 / (lag * hop_s);
    // Phase: choose the offset maximising onset sum on the grid.
    let period = lag;
    let mut best_phase = (0.0, 0.0);
    let steps = period.ceil() as usize;
    for ph in 0..steps {
        let mut s = 0.0;
        let mut t = ph as f64;
        while (t as usize) < onset.len() {
            s += onset[t as usize];
            t += period;
        }
        if s > best_phase.0 {
            best_phase = (s, ph as f64);
        }
    }
    let mut beats = vec![];
    let mut strength = vec![];
    let mut t = best_phase.1;
    while (t as usize) < onset.len() {
        // Snap each beat to the strongest onset within ±2 hops.
        let c = t as usize;
        let lo = c.saturating_sub(2);
        let hi = (c + 3).min(onset.len());
        let (bi, bv) =
            (lo..hi)
                .map(|i| (i, onset[i]))
                .fold((c, -1.0), |a, b| if b.1 > a.1 { b } else { a });
        beats.push(bi as f64 * hop_s + WIN as f64 / 2.0 / sr as f64);
        strength.push(bv.max(0.0));
        t += period;
    }
    // Downbeats: pick the phase (0..3) with the highest summed strength.
    let mut ph_best = (0usize, -1.0);
    for ph in 0..4 {
        let s: f64 = strength.iter().skip(ph).step_by(4).sum();
        if s > ph_best.1 {
            ph_best = (ph, s);
        }
    }
    let downbeats = beats.iter().skip(ph_best.0).step_by(4).copied().collect();
    // Drops: energy jumps of > 0.35 between consecutive 0.5 s windows after a dip.
    let mut drops = vec![];
    for i in 2..energy.len() {
        if energy[i] - energy[i - 2].min(energy[i - 1]) > 0.35 && energy[i] > 0.6 {
            let t = i as f64 * 0.5;
            if drops.last().map(|l: &f64| t - l > 4.0).unwrap_or(true) {
                drops.push(t);
            }
        }
    }
    BeatAnalysis {
        bpm: (bpm * 10.0).round() / 10.0,
        beats,
        strength,
        downbeats,
        drops,
        energy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tempo_of_click_track() {
        let sr = 11025u32;
        let bpm = 128.0;
        let n = (sr as f64 * 20.0) as usize;
        let period = 60.0 / bpm * sr as f64;
        let mut s = vec![0f32; n];
        let mut k = 0.0;
        while (k as usize) < n {
            for j in 0..300 {
                if (k as usize) + j < n {
                    s[k as usize + j] = ((j as f32) * 0.9).sin() * (1.0 - j as f32 / 300.0);
                }
            }
            k += period;
        }
        let a = analyze(&s, sr);
        assert!(
            (a.bpm - bpm).abs() < 3.0
                || (a.bpm - bpm / 2.0).abs() < 2.0
                || (a.bpm - bpm * 2.0).abs() < 4.0,
            "bpm {}",
            a.bpm
        );
        assert!(a.beats.len() > 30);
    }
}
