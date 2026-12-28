# Changelog

## Unreleased

## 1.0.4

### New

- **Correct a misheard word once:** `text_set_words` takes `replace` and fixes it everywhere it is said, in captions and transcripts, without moving the timing.
- **Usage you can see:** a strip in the Director panel and a Usage section in Settings. OpenRouter keys with a limit show how much is left; other providers do not tell apps, so there is the address of their usage page.
- `rustcut setup whisper` can fetch the larger speech models, and the most accurate one installed is used.

### Fixed

- A stretched green bar covered the editor after reopening it.
- Settings and the other pages, and error messages in the chat, can be closed.
- Settings lists only models that can edit: retired ones and those for pictures, live voice and robots are gone, and a model is tried when you choose it.
- When a free plan's requests for the day are used up, the Director says so and what to do. When a provider asks to wait a few seconds, it waits.
- Captions could be missing in the player when playback started partway through a line.
- Captions stay on the screen at any size, a cut no longer doubles a word, and notes such as "(audience laughs)" are left out.
- Cuts keep clear of words, leave no shots that flash by, and filler words are cut at the quiet beside them.
- Automatic sound effects no longer put a swish under every zoom.
- The player says what it is doing while a large video that was just loaded gets ready, instead of staying black.

## 1.0.3

### New

- **Your own playbooks:** put a Markdown guide, or a skill folder made for Claude, in `~/.rustcut/skills` and the Director and your agents can read it straight away. They stay on your computer. Settings lists them and opens the folder.
- **More models:** Qwen, Moonshot, Z.ai, MiniMax, Cohere, Together, Fireworks, Cerebras, NVIDIA, Hugging Face, Vercel AI Gateway and LM Studio join the list, and Settings offers the models your provider has today.
- **A picture can be a reference:** give the Director an image, a link to one, or a page that shows one, and it follows its look.

### Fixed

- Gemini 3 models stopped after the first step with "missing a thought_signature".
- Models that cannot see pictures stopped with "No endpoints found that support image input". The Director now carries on without the pictures and tells you.
- A model with a smaller reply limit, or its own rules for tool calls, no longer ends the chat: the Director adapts and tries again.

## 1.0.2 (2026-12-27)

### Better

- **A cleaner desktop app:** no black command window behind the editor on Windows. Messages go to `~/.rustcut/app.log`.
- Opening RustCut twice shows the editor that is already running. Before, two of them could save over each other's edits in one project.
- The app ends within about ten seconds of closing its window.

## 1.0.1 (2026-12-27)

Better at videos of people talking, and a Director you can watch at work.

### New

- **Any agent can edit, in one click:** Settings has a Connect button for Claude Code, Codex, Gemini CLI, Antigravity, Kiro, Cursor, OpenCode, GitHub Copilot, Windsurf and Claude Desktop, or run `rustcut connect all`. Anything else that speaks MCP can use the settings shown there. Your other servers are kept, with a copy of the original file.
- **Ready-made commands in your agent:** `reel`, `talking`, `captions`, `sounds`, `tighten`, `teaser`, `ideas`, `check` and `direct`, each with its playbook. Many agents show them when you type `/`.
- **Any other agent connects itself:** copy the message in Settings and paste it into the agent.
- **See who did what:** each agent is shown by name, with its steps, failures and when it was last active. The built-in Director also shows its tokens.
- **Watch the Director work:** its marker glides to each clip it changes, outlines it, takes the player there and says who did what, one thing at a time. It never slows the agent down, and leaves the view alone while you are using the editor. There is a button to turn it off.
- **Sound effects:** 34 real recordings (clicks, shutters, whooshes, impacts, a cash register), all CC0, downloaded once with `audio_get_sounds`. `audio_add_sfx` puts one on a spoken word or a time, or goes over the whole edit by itself. In the editor: Audio, then Sound effects.
- **Punch in on a word** with `fx_punch_in`, **split the screen** with `timeline_split_screen`, and **hide jump cuts** with `timeline_hide_jump_cuts`. In the editor: Effects, then Reel.
- **Five caption styles:** keyword, layered, typewriter, flip and burst. Wrap a word in `*stars*` to choose the one that is coloured.
- **Twelve new playbooks:** talking-head reels, filmed talks as explainers, torn paper words, words that move, graphics inside the room, props that tell the story, globes and maps, motion graphics with code, subtitles and languages, research before editing, teasers and thumbnails, and publishing.

### Better

- **Playback:** the edit is prepared while your hands are off it, so it is ready when you press play.
- **Ollama:** Settings lists the models you have installed, and the Director says right away when Ollama is not running or the model is missing.

### Fixed

- With FFmpeg 6, cutaways and cards no longer vanish one frame early.
- The connect command in Settings did not work with the Windows download.
- Codex no longer gives up on exports that take longer than a minute.
- Clips with a transparent background keep it in the fast preview copies too.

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
