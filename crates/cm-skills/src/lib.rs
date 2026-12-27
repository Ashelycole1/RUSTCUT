//! # cm-skills
//!
//! Craft knowledge (editing, pacing, color, sound, captions...) as Markdown
//! skills embedded in the binary, plus any `*.md` skill packs found in a
//! user folder. `recommend` picks the skills that fit a brief.
#![forbid(unsafe_code)]

use serde::Serialize;
use std::path::Path;

macro_rules! embed {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../../skills/", $name, ".md")))),*]
    };
}

const BUILTIN: &[(&str, &str)] = embed!(
    "editing-fundamentals",
    "pacing-and-structure",
    "shot-language",
    "color-grading",
    "sound-design",
    "typography-and-captions",
    "short-form-playbook",
    "trailer-and-cinematic",
    "documentary-and-interview",
    "music-sync",
    "transitions-with-purpose",
    "platform-specs",
    "asset-sourcing-and-licensing",
    "critique-and-revision",
    "following-a-reference",
    "talking-head-reel",
    "filmed-talk-explainer",
    "torn-paper-words",
    "teaser-and-thumbnail",
    "research-before-editing",
    "motion-graphics-with-code",
    "globe-and-map-moves",
    "words-that-move",
    "graphics-inside-the-room",
    "props-that-tell-the-story",
    "subtitles-and-languages",
    "publish-and-grow",
);

#[derive(Clone, Debug, Serialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub when_to_use: String,
    pub tools: Vec<String>,
    pub tags: Vec<String>,
    #[serde(skip)]
    pub body: String,
    pub source: String,
}

/// Parse `---` frontmatter (simple `key: value` lines) and body.
pub fn parse(text: &str, source: &str) -> Option<Skill> {
    let t = text.trim_start_matches('\u{feff}');
    let rest = t.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let (fm, body) = (&rest[..end], &rest[end + 4..]);
    let get = |k: &str| {
        fm.lines()
            .find_map(|l| {
                l.strip_prefix(&format!("{k}:"))
                    .map(|v| v.trim().to_string())
            })
            .unwrap_or_default()
    };
    let list = |k: &str| {
        get(k)
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
    };
    let name = get("name");
    if name.is_empty() {
        return None;
    }
    Some(Skill {
        name,
        description: get("description"),
        when_to_use: get("when_to_use"),
        tools: get("tools")
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        tags: list("tags"),
        body: body.trim().to_string(),
        source: source.into(),
    })
}

/// All skills: built-in plus any in `extra_dir` (skill packs). Later ones with
/// the same name override built-ins, so packs can refine core skills.
pub fn load(extra_dir: Option<&Path>) -> Vec<Skill> {
    let mut v: Vec<Skill> = BUILTIN
        .iter()
        .filter_map(|(n, t)| parse(t, &format!("builtin:{n}")))
        .collect();
    if let Some(dir) = extra_dir {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "md").unwrap_or(false) {
                    if let Ok(t) = std::fs::read_to_string(&p) {
                        if let Some(s) = parse(&t, &p.display().to_string()) {
                            v.retain(|x| x.name != s.name);
                            v.push(s);
                        }
                    }
                }
            }
        }
    }
    v
}

#[derive(Clone, Debug, Serialize)]
pub struct Recommendation {
    pub skills: Vec<(String, f64, String)>,
    pub plan_skeleton: String,
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != ':')
        .filter(|w| w.len() > 1)
        .map(String::from)
        .collect()
}

/// Rank skills for a brief by tag/keyword overlap; always include the core
/// editing and critique skills. Returns 3-6 skills and a plan skeleton.
pub fn recommend(skills: &[Skill], brief: &str) -> Recommendation {
    let bw = words(brief);
    let mut scored: Vec<(f64, &Skill)> = skills
        .iter()
        .map(|s| {
            let mut score = 0.0;
            for t in &s.tags {
                let tw = words(t);
                if tw.iter().all(|w| bw.contains(w)) {
                    score += 2.0 + tw.len() as f64;
                }
            }
            for w in words(&s.description) {
                if w.len() > 3 && bw.contains(&w) {
                    score += 0.5;
                }
            }
            if s.name == "editing-fundamentals" || s.name == "critique-and-revision" {
                score += 1.5;
            }
            (score, s)
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    let picked: Vec<(String, f64, String)> = scored
        .iter()
        .filter(|(sc, _)| *sc > 0.9)
        .take(6)
        .map(|(sc, s)| (s.name.clone(), *sc, s.description.clone()))
        .collect();
    let picked = if picked.len() < 3 {
        scored
            .iter()
            .take(3)
            .map(|(sc, s)| (s.name.clone(), *sc, s.description.clone()))
            .collect()
    } else {
        picked
    };
    let vertical = bw.iter().any(|w| {
        [
            "tiktok", "reels", "shorts", "vertical", "9:16", "reel", "short",
        ]
        .contains(&w.as_str())
    });
    let plan_skeleton = format!(
        "# Edit plan\n\n## Brief\n{brief}\n\n## Format\n- Platform / aspect: {}\n- Target length: \n- Pace (avg shot length): \n\n## Hook (0-2s)\n- \n\n## Structure\n1. Hook\n2. \n3. Payoff\n4. Ending (button / loop / CTA)\n\n## Shot list\n| # | Time | Shot | Source | Why |\n|---|---|---|---|---|\n\n## Music\n- Track, BPM, where the drop lands, cut density per section\n\n## Look\n- Grade / look and strength\n\n## Text & captions\n- Caption preset, hook title, lower thirds\n\n## Skills consulted\n{}\n",
        if vertical { "9:16 vertical" } else { "decide from brief" },
        picked.iter().map(|(n, _, _)| format!("- {n}")).collect::<Vec<_>>().join("\n")
    );
    Recommendation {
        skills: picked,
        plan_skeleton,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtin_skills_parse() {
        let s = load(None);
        assert_eq!(s.len(), BUILTIN.len());
        assert!(s.iter().all(|x| !x.body.is_empty() && !x.tags.is_empty()));
    }

    #[test]
    fn recommends_short_form_for_tiktok() {
        let s = load(None);
        let r = recommend(
            &s,
            "30 second TikTok about my coffee shop with music and captions",
        );
        let names: Vec<&str> = r.skills.iter().map(|x| x.0.as_str()).collect();
        assert!(names.contains(&"short-form-playbook"), "{names:?}");
        assert!(r.skills.len() >= 3 && r.skills.len() <= 6);
    }

    #[test]
    fn recommends_the_skill_that_fits_the_job() {
        let s = load(None);
        for (brief, want) in [
            (
                "Turn my filmed classroom talk into an explainer",
                "filmed-talk-explainer",
            ),
            (
                "Put the key words on torn vintage paper",
                "torn-paper-words",
            ),
            (
                "Make a small teaser to share the YouTube link with",
                "teaser-and-thumbnail",
            ),
            (
                "Animate a globe travelling from Kampala to Seattle",
                "globe-and-map-moves",
            ),
            ("Kinetic typography with rotating words", "words-that-move"),
            (
                "Make a Remotion overlay with a counter",
                "motion-graphics-with-code",
            ),
            (
                "Put the words behind the speaker, on the projector screen",
                "graphics-inside-the-room",
            ),
            (
                "Show the price as a price tag and the deadline as a calendar",
                "props-that-tell-the-story",
            ),
            (
                "Translate the subtitles into French",
                "subtitles-and-languages",
            ),
            (
                "Write the YouTube title, description and chapters",
                "publish-and-grow",
            ),
            (
                "Research a topic and give me ideas for a script",
                "research-before-editing",
            ),
            (
                "A talking head reel with sound effects",
                "talking-head-reel",
            ),
        ] {
            let r = recommend(&s, brief);
            assert_eq!(r.skills[0].0, want, "{brief}: {:?}", r.skills);
        }
    }
}
