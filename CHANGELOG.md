# Changelog

## Unreleased

- **Connect your agent from Settings:** ready-made commands for Claude Code and Codex, and the settings for Claude Desktop, Cursor and others, each with a copy button. They use the full path of the program, so they work with the Windows download. The command shown in 1.0.0 did not.

## 1.0.0 (2026-12-24)

The first release. RustCut is young, and it runs on your computer only: there is no phone app or online version yet.

### The big things

- **Cinemind is now RustCut.** The command is `rustcut`. Old projects, settings, keys and `CINEMIND_*` variables keep working.
- **A new editor:** media, player, inspector and Director chat around a full-width timeline, with a command palette, trim-to-playhead, a blade, ripple and in/out marks. The layout adapts to small windows.
- **Undo a whole Director turn** with one click. It stops exactly where the turn began, and never touches your earlier edits.
- **"Not saved" shows in the top bar** while saving fails, and clears once it works again.
- **Faster pictures:** previews, contact sheets and exports reuse what has already been rendered, and long exports render in pieces side by side. On a 2016 laptop a new frame takes 131 ms (was 905), a 36-shot contact sheet 1.5 s (was 8.1), and anything already rendered about 1 ms.
- Timeline clips show filmstrips and waveforms.
- A new website, in `site/`.
- **Agent edits no longer wait:** adding, changing or undoing a clip over MCP takes under 1 ms. It took about 420 ms with no editor open, and 6 to 9 ms with one.
- `project_batch` runs many tool calls in one go, as one undo step, all or nothing. Later calls can use the results of earlier ones.
- **Attach things to a message to the director:** images, videos, audio, text files and links, plus what you have selected. The conversation is kept with the project.
- `POST /api/upload` takes a media file straight into the project.
- `project_inspect` can show just part of an edit, and leaves out fields at their default.
- `rustcut bench` times the calls an agent makes.
- Proxies are made for footage without a single cut. Before, that failed and editing used the full-size file.
- Photos get thumbnails again.
- Cutting to the beat no longer fails when the last beat runs past the end of the song.
- Building filmstrips no longer holds up the preview.
- Edits are saved in the background. If saving fails, every tool answer says so, and it keeps trying.
- **A Windows download** that needs nothing but FFmpeg and a Chromium browser (Edge is already there). Opening `rustcut.exe` starts the editor and adds RustCut to the Desktop and Start menu.
- **Show in folder** on the Export page opens File Explorer (Finder on Mac) with the finished video selected. Agents get it as `export_reveal`.
- **Accent words in titles:** wrap a word in `*stars*` and it takes the highlight color.

### Fixed

- Exports no longer fail on phone footage with effects: one clip could end with non-square pixels and FFmpeg refused to join it to the others.

## 0.1.0 (pre-release)

### New

- The in-app director runs on any provider: Anthropic, OpenAI, OpenRouter, Gemini, Groq, DeepSeek, Mistral, xAI, local Ollama or any OpenAI-compatible server.
- `cinemind app`: the editor as a desktop app window; `--install` adds shortcuts.
- Timeline clips show their own first frame.
- References: `reference_add` studies a video or a link (yt-dlp for YouTube, TikTok and others) for pacing, tempo, loudness and look; `review_compare_reference` says how the edit differs. A References section in the Brief panel and a `following-a-reference` skill.
- `analyze_transcribe` can transcribe just a section (`start`, `end`) and merge it into the transcript.
- Play starts in seconds: the editor streams the edit in 3-second pieces, rendering the next ones while one plays, and keeps each piece cached until an edit touches it (the Kennedy short: first frame after 6.5 s instead of 235 s, no stalls).
- Speed: one decode builds a 540p proxy and scores shot changes in the background; previews read proxies; faster export presets.

### Fixed

- The preview no longer grows over the timeline for landscape projects.
- Whisper gets 30 s windows: 2.8x faster on speech, and sentences are no longer split mid-way.
- Cached analysis never becomes an undo step, so undo always undoes an edit.
- The critic and the reference comparison count full-frame B-roll as cuts (a long take under B-roll is not a slow edit).
- yt-dlp and Deno installed while the editor is open are found without a restart, and YouTube's signature check is passed with Deno.
- Rendering a range seeks into long clips instead of decoding from their start; previews skip zoom supersampling and encode ultrafast.
- Renders work on FFmpeg 6 (`-filter_complex_script` before FFmpeg 7), so CI on Ubuntu passes.
- Unknown tool names suggest tools that share a word (`history_undo` suggests `project_undo`).

### Found by editing a real film

- Beat-timed clips and color cards meet frame-exact (no one-frame black gaps).
- Trims land the moved edge on a frame, so off-grid edges can be corrected.
- The critic no longer calls a cut across a detected shot change a jump cut, or flags black under a title card.
- Exports are measured and gain-corrected to the loudness target.
- `assets_set_license` records licenses for imported media; credits list only what the edit uses.
- Openverse music and sound-effect searches return results; MSYS `/c/...` paths work on Windows.

### Everything else

The first slice of the whole product, end to end.

- **Model**: rational time, multi-track projects, invertible operations, undo/redo, named versions and diffs.
- **Editing**: split, trim, move, delete with ripple; roll, slip, slide; speed; gap closing; range removal; silence and filler removal; beat-synced montage.
- **Picture**: transforms, fit modes, keyframes, 17 transitions, 12 original looks, LUTs, blur, sharpen, vignette, grain, chroma key, zoom, shake, glitch.
- **Text**: animated titles and word-timed captions rendered through ASS, with safe-area checks.
- **Audio**: music beds, gain, fades, ducking under speech, loudness normalization with a measured correction pass on every export.
- **Analysis**: silence, scenes, loudness, beats (own FFT), local Whisper transcription, reframe focus points.
- **Critic**: measured review of pacing, hook, captions, safe areas, loudness, black frames, licenses and platform spec, with fixes phrased as tool calls.
- **Assets**: Pexels, Pixabay, Openverse and Freesound search, with a license ledger and `credits.md`.
- **Director**: 85 tools shared by the CLI, HTTP, MCP and the built-in Claude agent; 15 craft skills.
- **Editor**: eleven frames for phone, tablet and desktop; timeline drag, trim and split; frame-accurate monitor; screen control for agents with a visible marker.
- **CLI**: `serve`, `mcp`, `agent`, `demo`, `init`, `inspect`, `frame`, `render`, `tools`, `call`, `key`, `doctor`, `setup whisper`.
