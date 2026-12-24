//! Titles and captions rendered through libass. We generate an ASS script for
//! every text clip and caption track in a render range.

use cm_core::*;

/// `#RRGGBB` or `#RRGGBBAA` → ASS `&HAABBGGRR` (ASS alpha: 00 = opaque).
pub fn ass_color(hex: &str) -> String {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("FF"), 16).unwrap_or(255);
    let (r, g, b) = (p(0), p(2), p(4));
    let a = if h.len() >= 8 { 255 - p(6) } else { 0 };
    format!("&H{a:02X}{b:02X}{g:02X}{r:02X}")
}

fn ts(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as i64;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360_000,
        (cs / 6000) % 60,
        (cs / 100) % 60,
        cs % 100
    )
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', "\\N")
}

/// Title text where `*word*` spans take the highlight color (one accent per
/// line is the creator-caption look). Unpaired stars stay literal.
fn accent(txt: &str, st: &TextStyle) -> String {
    let parts: Vec<&str> = txt.split('*').collect();
    if parts.len() < 3 {
        return esc(txt);
    }
    let hl = ass_color(st.highlight_color.as_deref().unwrap_or("#FFD84D"));
    let base = ass_color(&st.color);
    let n = parts.len();
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        // An odd count of stars leaves the last one unpaired: keep it literal.
        if i % 2 == 1 && (n % 2 == 1 || i < n - 1) {
            out.push_str(&format!("{{\\c{hl}}}{}{{\\c{base}}}", esc(part)));
        } else {
            if i > 0 && i % 2 == 1 {
                out.push('*');
            }
            out.push_str(&esc(part));
        }
    }
    out
}

pub struct AssBuilder {
    w: u32,
    h: u32,
    styles: Vec<String>,
    events: Vec<String>,
}

/// Anchor and position for a text position preset.
fn place(pos: TextPosition, w: u32, h: u32) -> (u8, f64, f64) {
    let (w, h) = (w as f64, h as f64);
    let vertical = h > w;
    match pos {
        TextPosition::Top => (8, w / 2.0, h * if vertical { 0.16 } else { 0.10 }),
        TextPosition::Center => (5, w / 2.0, h / 2.0),
        TextPosition::Bottom => (2, w / 2.0, h * 0.90),
        TextPosition::LowerThird => (1, w * 0.07, h * if vertical { 0.74 } else { 0.86 }),
        // Vertical feeds cover the bottom ~25% with UI; sit above it.
        TextPosition::CaptionSafe => (5, w / 2.0, h * if vertical { 0.68 } else { 0.84 }),
        TextPosition::Custom { x, y } => (5, w * x.clamp(0.0, 1.0), h * y.clamp(0.0, 1.0)),
    }
}

impl AssBuilder {
    pub fn new(w: u32, h: u32) -> Self {
        AssBuilder {
            w,
            h,
            styles: vec![],
            events: vec![],
        }
    }

    fn style(&mut self, st: &TextStyle) -> String {
        let name = format!("S{}", self.styles.len());
        let size = (st.size * self.h as f64).round().max(8.0);
        let k = self.h as f64 / 1080.0;
        let boxed = st.box_color.is_some();
        let outline_c = if boxed {
            st.box_color.clone().unwrap()
        } else {
            st.outline_color.clone().unwrap_or("#000000".into())
        };
        self.styles.push(format!(
            "Style: {name},{font},{size},{pc},{sc},{oc},{bc},{b},{i},0,0,100,100,{sp:.1},0,{bs},{ol:.1},{sh:.1},5,0,0,0,1",
            font = st.font,
            pc = ass_color(&st.color),
            sc = ass_color(st.highlight_color.as_deref().unwrap_or(&st.color)),
            oc = ass_color(&outline_c),
            bc = "&H80000000",
            b = if st.bold { -1 } else { 0 },
            i = if st.italic { -1 } else { 0 },
            sp = st.tracking * k,
            bs = if boxed { 3 } else { 1 },
            ol = if boxed { 14.0 * k } else { st.outline * k },
            sh = st.shadow * k,
        ));
        name
    }

    /// Animation tags. `e` = milliseconds of the event that already elapsed
    /// before the render range began, so a preview frame taken mid-title shows
    /// the title as it really looks at that moment (not its first, invisible
    /// fade-in frame).
    fn anim_tags(&self, st: &TextStyle, x: f64, y: f64, dur_ms: i64, e: i64) -> String {
        let fo = 150.min(dur_ms / 3);
        match st.animation {
            TextAnimation::None => String::new(),
            TextAnimation::Fade => format!("\\fad({},{fo})", (200.min(dur_ms / 3) - e).max(0)),
            TextAnimation::Pop => {
                if e >= 190 {
                    format!("\\fad(0,{fo})")
                } else if e > 0 {
                    format!(
                        "\\fscx95\\fscy95\\t(0,{},\\fscx100\\fscy100)\\fad(0,{fo})",
                        190 - e
                    )
                } else {
                    format!("\\fscx70\\fscy70\\t(0,110,\\fscx108\\fscy108)\\t(110,190,\\fscx100\\fscy100)\\fad(60,{fo})")
                }
            }
            TextAnimation::SlideUp => {
                let dy = self.h as f64 * 0.04;
                if e >= 260 {
                    format!("\\fad(0,{fo})")
                } else {
                    let left = 1.0 - e as f64 / 260.0;
                    format!(
                        "\\move({x:.0},{:.0},{x:.0},{y:.0},0,{})\\fad({},{fo})",
                        y + dy * left,
                        260 - e,
                        (160 - e).max(0)
                    )
                }
            }
            TextAnimation::Blur => {
                if e >= 320 {
                    format!("\\fad(0,{fo})")
                } else {
                    format!(
                        "\\blur{:.1}\\t(0,{},\\blur0)\\fad({},{fo})",
                        12.0 * (1.0 - e as f64 / 320.0),
                        320 - e,
                        (120 - e).max(0)
                    )
                }
            }
            TextAnimation::Typewriter => format!("\\fad(0,{fo})"),
        }
    }

    /// A title/text clip visible over `[start, end)` seconds (render-relative).
    pub fn text(&mut self, spec: &TextSpec, start: f64, end: f64) {
        let st = &spec.style;
        let style = self.style(st);
        let (an, x, y) = place(st.position, self.w, self.h);
        let dur_ms = ((end - start) * 1000.0) as i64;
        let e = ((-start).max(0.0) * 1000.0).round() as i64;
        let txt = if st.uppercase {
            spec.text.to_uppercase()
        } else {
            spec.text.clone()
        };
        let body = if st.animation == TextAnimation::Typewriter {
            let chars: Vec<char> = txt.chars().collect();
            let per = (dur_ms as f64 * 0.5 / chars.len().max(1) as f64).clamp(20.0, 90.0);
            chars
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let t0 = ((i as f64 * per) as i64 - e).max(0);
                    format!(
                        "{{\\alpha&HFF&\\t({t0},{},\\alpha&H00&)}}{}",
                        t0 + 1,
                        esc(&c.to_string())
                    )
                })
                .collect::<String>()
        } else {
            accent(&txt, st)
        };
        let tags = format!(
            "{{\\an{an}\\pos({x:.0},{y:.0}){}}}",
            self.anim_tags(st, x, y, dur_ms, e)
        );
        self.events.push(format!(
            "Dialogue: 1,{},{},{style},,0,0,0,,{tags}{body}",
            ts(start),
            ts(end)
        ));
    }

    /// Caption track: words are grouped into readable pages, then styled per preset.
    /// `offset` is subtracted from word times (render range start).
    pub fn captions(&mut self, cap: &CaptionTrack, offset: f64, range_len: f64) {
        let st = &cap.style;
        let style = self.style(&st.text);
        let hl = ass_color(st.text.highlight_color.as_deref().unwrap_or("#FFD84D"));
        let base = ass_color(&st.text.color);
        let (an, x, y) = place(st.text.position, self.w, self.h);
        for page in paginate(&cap.words, st.max_chars as usize, st.max_lines as usize) {
            let p0 = page.first().unwrap().start.as_f64() - offset;
            let p1 = page.last().unwrap().end.as_f64() - offset;
            if p1 <= 0.0 || p0 >= range_len {
                continue;
            }
            let word = |w: &Word| {
                if st.text.uppercase {
                    w.text.to_uppercase()
                } else {
                    w.text.clone()
                }
            };
            let lines = line_break(
                &page.iter().map(word).collect::<Vec<_>>(),
                st.max_chars as usize,
            );
            match st.preset.as_str() {
                "pop" => {
                    for (i, w) in page.iter().enumerate() {
                        let s = w.start.as_f64() - offset;
                        let e = page
                            .get(i + 1)
                            .map(|n| n.start.as_f64() - offset)
                            .unwrap_or(p1)
                            .max(s + 0.08);
                        let pop = if s >= 0.0 {
                            "\\fscx70\\fscy70\\t(0,90,\\fscx112\\fscy112)\\t(90,160,\\fscx100\\fscy100)"
                        } else {
                            ""
                        };
                        let tags = format!("{{\\an{an}\\pos({x:.0},{y:.0}){pop}}}");
                        self.events.push(format!(
                            "Dialogue: 2,{},{},{style},,0,0,0,,{tags}{}",
                            ts(s),
                            ts(e),
                            esc(&word(w))
                        ));
                    }
                }
                "phrase" | "bold_box" => {
                    let text = lines.iter().map(|l| esc(l)).collect::<Vec<_>>().join("\\N");
                    // Already on screen when the range starts: do not fade in again.
                    let fade = (80.0 + p0.min(0.0) * 1000.0).max(0.0) as i64;
                    let tags = format!("{{\\an{an}\\pos({x:.0},{y:.0})\\fad({fade},80)}}");
                    self.events.push(format!(
                        "Dialogue: 2,{},{},{style},,0,0,0,,{tags}{text}",
                        ts(p0),
                        ts(p1)
                    ));
                }
                _ => {
                    // karaoke: whole page visible, active word highlighted and lifted.
                    for (i, w) in page.iter().enumerate() {
                        let s = if i == 0 {
                            p0
                        } else {
                            w.start.as_f64() - offset
                        };
                        let e = page
                            .get(i + 1)
                            .map(|n| n.start.as_f64() - offset)
                            .unwrap_or(p1);
                        if e <= s {
                            continue;
                        }
                        let mut idx = 0;
                        let mut out_lines = vec![];
                        for l in &lines {
                            let mut parts = vec![];
                            for token in l.split(' ') {
                                if idx == i {
                                    parts.push(format!("{{\\c{hl}\\fscx110\\fscy110}}{}{{\\c{base}\\fscx100\\fscy100}}", esc(token)));
                                } else {
                                    parts.push(esc(token));
                                }
                                idx += 1;
                            }
                            out_lines.push(parts.join(" "));
                        }
                        let intro = if i == 0 && p0 >= 0.0 {
                            "\\fscx85\\fscy85\\t(0,100,\\fscx100\\fscy100)"
                        } else {
                            ""
                        };
                        let tags = format!("{{\\an{an}\\pos({x:.0},{y:.0}){intro}}}");
                        self.events.push(format!(
                            "Dialogue: 2,{},{},{style},,0,0,0,,{tags}{}",
                            ts(s),
                            ts(e),
                            out_lines.join("\\N")
                        ));
                    }
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn build(&self) -> String {
        format!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 2\nScaledBorderAndShadow: yes\nYCbCr Matrix: TV.709\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n{}\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n{}\n",
            self.styles.join("\n"),
            self.events.join("\n"),
            w = self.w,
            h = self.h
        )
    }
}

/// Group words into caption pages: break on long pauses, sentence ends, or
/// when the page would exceed `max_chars × max_lines`.
pub fn paginate(words: &[Word], max_chars: usize, max_lines: usize) -> Vec<Vec<Word>> {
    let budget = max_chars.max(4) * max_lines.max(1);
    let mut pages = vec![];
    let mut cur: Vec<Word> = vec![];
    let mut len = 0usize;
    for w in words {
        let wl = w.text.chars().count() + 1;
        let gap = cur
            .last()
            .map(|l: &Word| (w.start - l.end).as_f64())
            .unwrap_or(0.0);
        let sentence_end = cur
            .last()
            .map(|l| l.text.ends_with(['.', '!', '?']))
            .unwrap_or(false);
        if !cur.is_empty()
            && (len + wl > budget || gap > 0.6 || (sentence_end && len > max_chars / 2))
        {
            pages.push(std::mem::take(&mut cur));
            len = 0;
        }
        len += wl;
        cur.push(w.clone());
    }
    if !cur.is_empty() {
        pages.push(cur);
    }
    pages
}

/// Greedy line breaking that keeps lines balanced-ish.
pub fn line_break(words: &[String], max_chars: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    let mut cur = String::new();
    for w in words {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > max_chars {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, a: f64, b: f64) -> Word {
        Word {
            text: t.into(),
            start: Rational::from_secs_f64(a),
            end: Rational::from_secs_f64(b),
        }
    }

    #[test]
    fn colors() {
        assert_eq!(ass_color("#FF8000"), "&H000080FF");
        assert_eq!(ass_color("#00000080"), "&H7F000000");
    }

    #[test]
    fn pages_break_on_pause_and_length() {
        let words = vec![
            w("hello", 0.0, 0.3),
            w("world.", 0.3, 0.6),
            w("next", 2.0, 2.3),
            w("page", 2.3, 2.6),
        ];
        let pages = paginate(&words, 20, 2);
        assert_eq!(pages.len(), 2);
    }

    #[test]
    fn mid_title_frames_are_not_stuck_in_fade_in() {
        // Regression: a preview frame 0.8s into a pop title rendered it invisible.
        let spec = TextSpec {
            text: "Hi".into(),
            style: TextStyle {
                animation: TextAnimation::Pop,
                ..Default::default()
            },
        };
        let mut b = AssBuilder::new(540, 960);
        b.text(&spec, -0.8, 1.2);
        let s = b.build();
        assert!(s.contains("\\fad(0,"), "{s}");
        assert!(!s.contains("fscx70"), "{s}");
    }

    #[test]
    fn starred_words_in_a_title_take_the_highlight_color() {
        let spec = TextSpec {
            text: "life of *nairobi*".into(),
            style: TextStyle {
                uppercase: true,
                highlight_color: Some("#FFD84D".into()),
                ..Default::default()
            },
        };
        let mut b = AssBuilder::new(1080, 1920);
        b.text(&spec, 0.0, 2.0);
        let s = b.build();
        assert!(
            s.contains("LIFE OF {\\c&H004DD8FF}NAIROBI{\\c&H00FFFFFF}"),
            "{s}"
        );
        assert!(!s.contains('*'), "{s}");
    }

    #[test]
    fn builds_karaoke_script() {
        let cap = CaptionTrack {
            id: "c".into(),
            name: "c".into(),
            words: vec![w("hi", 0.0, 0.5), w("there", 0.5, 1.0)],
            style: CaptionStyle::default(),
            hidden: false,
        };
        let mut b = AssBuilder::new(1080, 1920);
        b.captions(&cap, 0.0, 10.0);
        let s = b.build();
        assert!(s.contains("PlayResY: 1920"));
        assert_eq!(s.matches("Dialogue:").count(), 2);
        assert!(s.contains("THERE"));
    }
}
