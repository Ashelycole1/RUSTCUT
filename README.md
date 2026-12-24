<div align="center">

# RustCut

**A video editor in Rust that an AI agent operates like a director.**

Describe the video. The director plans the shots, cuts to the beat, grades, captions and mixes,
then reviews its own edit and fixes what fails, while you watch its marker move across the editor.

[![CI](https://github.com/Ashelycole1/RUSTCUT/actions/workflows/ci.yml/badge.svg)](https://github.com/Ashelycole1/RUSTCUT/actions/workflows/ci.yml)
![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-3b3a38)
![rust](https://img.shields.io/badge/rust-stable-3b3a38)
![MCP](https://img.shields.io/badge/MCP-87%20tools-f2552c)

<img src="docs/media/agent-drives-editor.gif" width="860" alt="The AI agent driving the RustCut editor: it opens the storyboard, circles shot 3 with a note, drags the zoom slider, moves the playhead, types into the director box and opens the critic.">

<sub>Recorded in Chrome: an agent calling <code>ui_navigate</code>, <code>ui_point</code>, <code>ui_drag</code>, <code>ui_seek</code>, <code>ui_type</code> and <code>ui_click</code>. Red marks are always the AI; teal is you.</sub>

</div>

---

**Website:** [rustcut-cm-cli.vercel.app](https://rustcut-cm-cli.vercel.app)

## Try it in 60 seconds

You need [Rust](https://rustup.rs) and [FFmpeg](https://ffmpeg.org/download.html) on your PATH (a "full" build, for libass and loudnorm).

```sh
cargo install --git https://github.com/Ashelycole1/RUSTCUT cm-cli
rustcut demo            # generates footage and music, edits, critiques and exports an MP4
rustcut app --project rustcut-demo/project   # the editor in its own window
```

`rustcut app` opens the editor as a desktop app: its own window and taskbar entry, no browser
tabs or toolbars, and it quits when you close the window. It uses the Edge, Chrome, Chromium or
Brave already on your machine, so there is nothing else to install. `rustcut app --install` adds
Desktop and Start-menu shortcuts (a launcher entry on Linux). Prefer a browser tab? `rustcut serve --open`.

`rustcut demo` needs no API key and no downloads. Every frame and note in it is generated locally,
so it is free to share. `rustcut doctor` checks FFmpeg, its filters, Whisper and your key.

## Use it from Claude Code (or any MCP client)

```sh
claude mcp add rustcut -- rustcut mcp
```

Other clients take the same server:

```json
{ "mcpServers": { "rustcut": { "command": "rustcut", "args": ["mcp"] } } }
```

Then ask: *"Make a 30 second vertical reel from the clips in ~/Videos/trip, cut to this song, with captions."*
If `rustcut serve` is running, the MCP agent's edits appear live in the editor, and its `ui_*`
tools move the marker on your screen.

## Or let the built-in director do it

```sh
rustcut key set anthropic     # or openai, openrouter, gemini, groq, deepseek, mistral, xai
rustcut app                   # type in the Director panel
rustcut agent "Tighten the hook and add whip transitions on the drops" --project my-edit
```

Bring any model. The director runs on Claude natively and on any service that speaks the
OpenAI-style Chat Completions API: OpenAI, OpenRouter (hundreds of models behind one key), Google
Gemini, Groq, DeepSeek, Mistral and xAI, a local [Ollama](https://ollama.com) with no key at all,
or any other compatible server (`rustcut key use custom`, then set its address in Settings).
Pick the provider and model in Settings, or with `rustcut key use openrouter --model <id>`.
Keys are also read from the usual variables (`OPENAI_API_KEY`, `OPENROUTER_API_KEY`,
`GEMINI_API_KEY`, ...) or `.env.local`, are stored only in `~/.rustcut/config.json`, and go only to
the provider you chose. Results depend on the model: editing takes many careful tool calls, and
smaller models may give up or call tools wrongly.

The key is optional. Everything except the in-app director works without it.

## What makes it different

| | |
| --- | --- |
| **The agent is the primary user** | 87 tools with agent-facing descriptions: project, assets, analysis, timeline, effects, captions, audio, review, export, skills and screen control. One registry serves the CLI, the HTTP API, MCP and the in-app agent. |
| **It sees what it makes** | `review_render_frame` and `review_contact_sheet` return images the model looks at. The editor's `/api/frame` renders any instant of the composite. |
| **It reviews itself** | A measured critic scores pacing, the hook, caption safety, title safe areas, loudness (LUFS, true peak), black frames, licenses and platform spec. Each finding comes with the tool call that fixes it. |
| **It knows the craft** | 15 editing playbooks (`skills/`): pacing, shot language, music sync, short-form, documentary, trailer, color, captions, sound design. They are plain Markdown, so anyone can add one. |
| **Full screen control, scoped to the editor** | `ui_snapshot` reads every control by its stable `data-cm` id; click, type, drag, scroll, key, point, seek and say act with real DOM events. A visible marker nib circles clicks and draws arrows on drags. |
| **It follows a reference** | Give it a link (YouTube, TikTok, Instagram, Vimeo... through yt-dlp) or a file. `reference_add` measures its shot lengths, how the pace builds, tempo, cuts on the beat, loudness and look, and shows the model every shot. `review_compare_reference` then says where your edit differs. References are studied, never used: the critic blocks any reference footage in the edit. |
| **Every edit is undoable** | Edits are invertible operations on a rational-time model (no float drift). Undo works the same for you, the director and any MCP agent. |
| **Licenses are tracked** | Free stock search (Pexels, Pixabay, Openverse, Freesound) records every import in a license ledger, and exports ship a `credits.md`. |
| **Local first** | Std-only HTTP server, local Whisper transcription, FFmpeg rendering. No cloud needed except the optional director. |

<img src="docs/media/editor.jpg" width="100%" alt="The RustCut editor on desktop: frame rail, storyboard with numbered shots, program monitor, timeline with titles, numbered main-track shots and music, and the director console.">

## The editor

Media on the left, the player in the middle, the inspector and the Director chat on the right, the timeline
along the bottom: the arrangement most editors already know. It adapts to tablets and phones.

Attach clips, photos, notes or links to a message, along with the playhead, selection or range you mean.
Everything the Director does in one turn can be undone with one click.

Drag clips to move them across lanes, drag edges to trim, `S` to split, `Space` to play, `Ctrl+Z` to undo.
`Q` and `W` trim to the playhead, `Ctrl+K` finds any action, `?` lists every shortcut.
Clips the director touched get red circled numbers until you look at them.

## What's in the box

```
crates/
  cm-core      rational time, project model, invertible operations, history, edit algorithms
  cm-media     FFmpeg probe, timeline→filtergraph renderer, ASS titles and captions, looks
  cm-analysis  silence, scenes, loudness, beats (own FFT), Whisper transcription
  cm-critic    measured review with fixes phrased as tool calls
  cm-skills    editing playbooks, embedded and recommendable
  cm-assets    free stock providers + license ledger
  cm-director  tool registry, studio state, event bus, UI bridge, the in-app agent
  cm-server    HTTP + SSE editor server, frame endpoint, MCP over stdio
  cm-cli       the `rustcut` binary
web/           the editor: plain HTML/CSS/JS, embedded in the binary, no build step
skills/        the craft playbooks (Markdown)
```

<details>
<summary>All 87 tools</summary>

Run `rustcut tools` for descriptions. Groups:

- **project**: create, open, inspect, set_settings, set_brief, write_plan, undo, redo, history, save/list/restore/diff versions, apply_ops, batch
- **assets**: import, list, providers, search, fetch, set_license
- **analyze**: transcribe, silence, scenes, beats, loudness, reframe
- **timeline**: add_clip, add_text, add_color, add_track, set_track, split, trim, move, delete, roll, slip, slide, set_speed, update_clip, close_gaps, remove_ranges, remove_silence, remove_fillers, cut_to_beats, add_marker
- **fx**: list, apply, remove, apply_look, color_grade, set_keyframes, plus transition_apply
- **text**: add_captions, style_captions, set_words
- **audio**: add_music, set_gain, duck, normalize
- **review**: render_frame, contact_sheet, render_preview, run_critic, compare_reference
- **reference**: add, list
- **export**: render, presets, credits, reveal (show the file in Explorer/Finder)
- **skills**: list, read, recommend
- **ui**: navigate, snapshot, click, type, drag, scroll, key, point, seek, say

</details>

<img src="docs/media/demo-contact-sheet.jpg" width="420" align="right" alt="Contact sheet of the 16 shots in the generated demo edit.">

## Gallery

**[Big Buck Bunny: a 30-second trailer](examples/big-buck-bunny-trailer/).** A real edit of the Blender
Foundation's open film, made entirely through the tool API: 125 shots detected, 20 chosen, cut on a
99.4 BPM beat grid, titled, letterboxed, reviewed and exported. Its critic reports found six engine
bugs, now fixed. The write-up shows each one.

**[We choose to go to the moon](examples/we-choose-the-moon/).** A vertical short of Kennedy's 1962 Rice
University speech: transcribed locally with Whisper, captioned word by word, then re-cut in the style of a
viral 5.6M-view motivational edit given as a YouTube reference, with public-domain NASA footage and a
96 BPM music bed whose drop lands on the line. All public domain or CC BY.

## Honest status

This is **alpha**. What works today: multi-track editing with ripple, roll, slip and slide; speed;
transforms and keyframes; 17 transitions; 12 looks and LUT support; blur, sharpen, vignette, grain,
chroma key, push-ins, shake and glitch; animated titles; word-timed captions; beat-synced montage;
silence and filler removal; ducking; loudness-normalized export (H.264, H.265, AV1, VP9, ProRes, GIF) to every aspect ratio; the critic; MCP;
and the in-app director.

Not yet: GPU preview (frames render through FFmpeg: scrubbing is near-real-time, and Play streams pieces that start in a few seconds rather than instantly),
OpenTimelineIO and FCPXML interchange, tracking and stabilization, and prebuilt binaries.
See [`docs/capability-map.md`](docs/capability-map.md) for the full list.

<br clear="right">

## Coming from Cinemind?

RustCut is the same program under a new name. Projects saved as `*.cinemind.json`, settings and keys in
`~/.cinemind`, and `CINEMIND_*` variables all keep working. The command is now `rustcut`, so reconnect
Claude Code with `claude mcp add rustcut -- rustcut mcp`.

## Contributing

The easiest place to start is a **skill pack**: a Markdown playbook in `skills/` (wedding highlights,
cooking reels, football recaps, anime edits...), with no Rust required. See [CONTRIBUTING.md](CONTRIBUTING.md).

RustCut is a clean-room project. It is not affiliated with, and contains no code, assets or presets
from, any commercial editor.

## License

MIT or Apache-2.0, at your option.
