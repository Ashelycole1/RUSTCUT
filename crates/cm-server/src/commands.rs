//! Ready-made requests, offered to agents as MCP prompts. Many agents show
//! them as slash commands, so a person can pick one instead of writing it out.
use serde_json::{json, Value};
use std::path::Path;

struct Command {
    name: &'static str,
    description: &'static str,
    /// The one thing it may be given, what that is, and whether it must be.
    arg: Option<(&'static str, &'static str, bool)>,
    /// `{}` is where the argument goes.
    with: &'static str,
    without: &'static str,
    /// The playbook to read first.
    skill: &'static str,
}

const COMMANDS: &[Command] = &[
    Command {
        name: "direct",
        description: "Edit a video from start to finish",
        arg: Some(("goal", "What the video should achieve", true)),
        with: "Direct this edit with RustCut: {}",
        without: "",
        skill: "editing-fundamentals",
    },
    Command {
        name: "reel",
        description: "Turn clips into a vertical reel with captions",
        arg: Some(("clips", "The folder or files, and what it is about", true)),
        with: "Make a vertical 9:16 reel of about 30 seconds from: {}. Put the strongest moment first, add captions inside the safe area, and level the sound.",
        without: "",
        skill: "short-form-playbook",
    },
    Command {
        name: "talking",
        description: "Polish a video of someone talking",
        arg: Some(("clip", "The recording; leave out to use the open project", false)),
        with: "Edit this recording of someone talking: {}. Remove the silences and filler words, hide the jump cuts, add captions, and punch in on the few words that matter most.",
        without: "Edit the open project, a recording of someone talking. Remove the silences and filler words, hide the jump cuts, add captions, and punch in on the few words that matter most.",
        skill: "talking-head-reel",
    },
    Command {
        name: "captions",
        description: "Add word-by-word captions",
        arg: Some(("style", "Such as karaoke, keyword, typewriter or burst", false)),
        with: "Transcribe the speech in the open project and add captions in this style: {}. Correct names and technical words, and keep the text inside the safe area.",
        without: "Transcribe the speech in the open project and add captions in the style that suits it. Correct names and technical words, and keep the text inside the safe area.",
        skill: "typography-and-captions",
    },
    Command {
        name: "sounds",
        description: "Add sound effects and level the audio",
        arg: Some(("mood", "The feeling you want", false)),
        with: "Add sound effects and music that fits to the open project: {}. Keep the voice on top and use only free, licensed sounds.",
        without: "Add sound effects where they help the open project. Keep the voice on top, use only free, licensed sounds, and level the audio.",
        skill: "sound-design",
    },
    Command {
        name: "tighten",
        description: "Make the edit shorter and faster",
        arg: Some(("length", "How long it should be", false)),
        with: "Tighten the open project to about {}. Cut slow starts, pauses and repeats, and keep the story clear.",
        without: "Tighten the open project. Cut slow starts, pauses and repeats, and keep the story clear.",
        skill: "pacing-and-structure",
    },
    Command {
        name: "teaser",
        description: "Make a short teaser that sends people to the full video",
        arg: Some(("video", "The full video; leave out to use the open project", false)),
        with: "Make a vertical teaser of about 15 seconds for this video: {}. Leave the question open, so people want the full video.",
        without: "Make a vertical teaser of about 15 seconds from the open project, as a new version. Leave the question open, so people want the full video.",
        skill: "teaser-and-thumbnail",
    },
    Command {
        name: "ideas",
        description: "Research a topic and suggest hooks and a script",
        arg: Some(("topic", "What the video is about", true)),
        with: "Research this topic and give me three hooks and a short script: {}. Name the source of every fact. Do not edit yet.",
        without: "",
        skill: "research-before-editing",
    },
    Command {
        name: "check",
        description: "Find what is wrong with the edit and fix it",
        arg: None,
        with: "",
        without: "Run review_run_critic on the open project, fix every finding you can, and tell me what is left.",
        skill: "critique-and-revision",
    },
];

pub fn list() -> Value {
    let all: Vec<Value> = COMMANDS
        .iter()
        .map(|c| {
            let args: Vec<Value> = c
                .arg
                .iter()
                .map(|(n, d, must)| json!({"name": n, "description": d, "required": must}))
                .collect();
            json!({"name": c.name, "description": c.description, "arguments": args})
        })
        .collect();
    json!({"prompts": all})
}

pub fn get(name: &str, args: &Value, root: &Path) -> Result<Value, String> {
    let c = COMMANDS
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("unknown prompt '{name}'"))?;
    let given = c
        .arg
        .and_then(|(n, ..)| args[n].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let ask = match (given, c.arg) {
        (Some(v), _) => c.with.replace("{}", v),
        (None, Some((n, d, true))) => return Err(format!("'{n}' is needed: {d}")),
        _ => c.without.to_string(),
    };
    let playbook = cm_director::studio::skills(root)
        .into_iter()
        .find(|s| s.name == c.skill)
        .map(|s| s.body)
        .unwrap_or_default();
    let text = format!("{ask}\n\nUse the RustCut tools. Look at the frames before and after you change something, and finish with review_run_critic. Follow this playbook:\n\n{playbook}");
    Ok(
        json!({"description": c.description, "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_a_playbook_and_checks_what_it_is_given() {
        let none = Path::new("no such folder");
        for c in COMMANDS {
            let args = c.arg.map(|(n, ..)| json!({n: "my {clip}"}));
            let r = get(c.name, &args.unwrap_or(json!({})), none).unwrap();
            let text = r["messages"][0]["content"]["text"].as_str().unwrap();
            assert!(text.len() > 1000, "{} is missing its playbook", c.name);
            assert_eq!(text.contains("my {clip}"), c.arg.is_some(), "{}", c.name);
            let must = c.arg.is_some_and(|a| a.2);
            assert_eq!(get(c.name, &Value::Null, none).is_err(), must, "{}", c.name);
        }
        assert!(get("nope", &Value::Null, none).is_err());
    }
}
