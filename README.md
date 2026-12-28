<div align="center">

<img src="docs/media/banner.svg" width="100%" alt="RustCut: edit video by asking. A small red crab walks the playhead along a timeline.">

### Tell it what you want. A crab does the editing. 🦀

RustCut is a video editor written in Rust, with an AI director inside. It plans the shots, cuts to the beat,
adds titles and captions, grades, mixes, then marks its own work. You watch it happen on a real timeline, and you can undo any of it.

<a href="https://github.com/Ashelycole1/RUSTCUT/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Ashelycole1/RUSTCUT/ci.yml?branch=main&style=for-the-badge&label=tests&labelColor=17191b&logo=githubactions&logoColor=white" alt="Test status"></a> <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/made%20with-Rust-f2552c?style=for-the-badge&labelColor=17191b&logo=rust&logoColor=white" alt="made with: Rust"></a> <a href="#-powered-by-rust"><img src="https://img.shields.io/badge/unsafe-zero%20lines-2fc4c4?style=for-the-badge&labelColor=17191b&logo=rust&logoColor=white" alt="unsafe: zero lines"></a> <a href="#-license"><img src="https://img.shields.io/badge/license-MIT%20or%20Apache%202.0-2fc4c4?style=for-the-badge&labelColor=17191b" alt="license: MIT or Apache 2.0"></a>

<a href="#-hand-it-to-your-agent"><img src="https://img.shields.io/badge/MCP-92%20tools-f2552c?style=for-the-badge&labelColor=17191b&logo=modelcontextprotocol&logoColor=white" alt="MCP: 92 tools"></a> <a href="https://ffmpeg.org"><img src="https://img.shields.io/badge/renders%20with-FFmpeg-2fc4c4?style=for-the-badge&labelColor=17191b&logo=ffmpeg&logoColor=white" alt="renders with: FFmpeg"></a> <img src="https://img.shields.io/badge/runs%20on-Windows%20macOS%20Linux-2fc4c4?style=for-the-badge&labelColor=17191b" alt="runs on: Windows macOS Linux"> <a href="https://github.com/Ashelycole1/RUSTCUT/releases/latest"><img src="https://img.shields.io/github/v/release/Ashelycole1/RUSTCUT?style=for-the-badge&label=download&labelColor=17191b&color=e0a526" alt="Latest release"></a> <a href="https://github.com/Ashelycole1/RUSTCUT/stargazers"><img src="https://img.shields.io/github/stars/Ashelycole1/RUSTCUT?style=for-the-badge&labelColor=17191b&color=e0a526&logo=github" alt="GitHub stars"></a>

**[🌐 Website](https://rustcut-site.vercel.app)** · **[🚀 Install it](#-install-it-step-by-step)** · **[🤖 Use it with Claude Code](#-hand-it-to-your-agent)** · **[⚡ Speed](#-fast-where-you-wait)** · **[💛 Contribute](#-join-the-crew)**

<img src="docs/media/director-at-work.gif" width="100%" alt="A message with two clips and a song goes to the Director. It finds the beat, cuts six shots to it, adds two titles and a warm look, and the player shows the result.">

<sub>The real editor, with a scripted example conversation and the waiting shortened. Orange-red is always the AI; teal is always you. Footage: <a href="site/media/SOURCES.md">Pexels</a>.</sub>

</div>

## 🚀 Install it, step by step

<details open>
<summary><b>🪟 Windows (nothing to build)</b></summary>

<br>

1. **[Download RustCut for Windows](https://github.com/Ashelycole1/RUSTCUT/releases/latest/download/rustcut-windows-x64.zip).**
2. **Unzip it.** Right-click the zip, choose **Extract All**, and pick a folder you keep, such as Documents.
3. **Install FFmpeg**, which does the rendering. Open the Start menu, type `PowerShell`, press Enter, and paste:
   ```powershell
   winget install Gyan.FFmpeg
   ```
4. **Open `rustcut.exe`** from the unzipped folder. The editor opens and adds itself to your Desktop and Start menu.

> ⚠️ Windows may say it protected your PC, because the app isn't signed yet. Choose **More info**, then **Run anyway**.

</details>

<details>
<summary><b>🍎 macOS (built from source)</b></summary>

<br>

1. **Install [Homebrew](https://brew.sh) and [Rust](https://rustup.rs)** by following the one line on each page.
2. **Install FFmpeg.** Get the full version, since captions need it:
   ```sh
   brew install ffmpeg-full && brew link --force ffmpeg-full
   ```
3. **Build RustCut.** The first build takes a while:
   ```sh
   cargo install --git https://github.com/Ashelycole1/RUSTCUT cm-cli
   ```
4. **Open the editor:**
   ```sh
   rustcut app --install
   ```

</details>

<details>
<summary><b>🐧 Linux (built from source)</b></summary>

<br>

1. **Install FFmpeg and a compiler** (Ubuntu and Debian shown):
   ```sh
   sudo apt install ffmpeg build-essential curl
   ```
2. **Install [Rust](https://rustup.rs)** by following the one line on its page, then open a new terminal.
3. **Build RustCut.** The first build takes a while:
   ```sh
   cargo install --git https://github.com/Ashelycole1/RUSTCUT cm-cli
   ```
4. **Open the editor:**
   ```sh
   rustcut app --install
   ```

</details>

You also need Chrome, Edge, Chromium or Brave, which RustCut uses to draw its window.

### Your first edit

1. **Add your clips.** Drag videos, photos or a song into the editor, or press **Import**.
2. **Wake up the Director.** Press the gear, pick your AI provider and paste your key. It stays on your computer. No key? Skip this and edit by hand.
3. **Ask for an edit.** Type something like *"Cut my clips to this song"*. Don't like it? Press **Undo these changes**.

No clips handy? This makes its own footage and music, edits them and exports a video, with no account and no key:

```sh
rustcut demo
```

> [!TIP]
> **Something not working?** Close RustCut and open it again after installing FFmpeg, then run this. It tells you what's missing.
>
> ```sh
> rustcut doctor
> ```
>
> On the Windows download, open the folder that has `rustcut.exe`, right-click an empty space, choose **Open in Terminal**, and type `./rustcut.exe` wherever this page says `rustcut`:
>
> ```powershell
> ./rustcut.exe doctor
> ```

## 🎬 What you can say to it

Copy one, or use your own words:

```text
Cut my clips to this song. Open on the sunrise, end at the fire.
```
```text
Take out the silences and the ums, then add captions.
```
```text
The hook is slow. Fix it.
```

Paste a link after this one:

```text
Make it feel like this video:
```

Attach clips, photos, notes or links to any message, plus the moment or selection you mean. If you don't like the answer, one click undoes everything the Director did in that turn.

## 🔑 Wake up the Director

Press the gear in the editor and paste your key there, or set it from a terminal. Swap `anthropic` for `openai`, `openrouter`, `gemini`, `groq`, `deepseek`, `mistral`, `xai` or another provider (`rustcut --help` lists them):

```sh
rustcut key set anthropic
```

Then open the editor and type in the Director panel:

```sh
rustcut app
```

The key is optional. Everything except the built-in Director works without one.

<details>
<summary><b>Models, local AI and where your key goes</b></summary>

<br>

Bring any model. The director runs on Claude natively and on any service that speaks the
OpenAI-style Chat Completions API: OpenAI, OpenRouter (hundreds of models behind one key), Google
Gemini, Groq, DeepSeek, Mistral, xAI, Qwen, Moonshot, Z.ai, MiniMax, Cohere, Together, Fireworks,
Cerebras, NVIDIA, Hugging Face and Vercel AI Gateway, a local [Ollama](https://ollama.com) or
[LM Studio](https://lmstudio.ai) with no key at all, or any other compatible server (`rustcut key use custom`, then set its address in Settings).
With Ollama, choose a model that can use tools and give it room: RustCut's tools alone fill a small
context, so set `OLLAMA_CONTEXT_LENGTH=32768` or more before starting it. Settings lists the models you have.
Settings offers the models your provider has today. A model must be able to use tools. One that cannot
see pictures still works: the Director then edits from measurements and says so.
Pick the provider and model in Settings, or with `rustcut key use openrouter --model <id>`.
Keys are also read from the usual variables (`OPENAI_API_KEY`, `OPENROUTER_API_KEY`,
`GEMINI_API_KEY`, ...) or `.env.local`, are stored only in `~/.rustcut/config.json`, and go only to
the provider you chose. Results depend on the model: editing takes many careful tool calls, and
smaller models may give up or call tools wrongly.

You can also direct from the terminal:

```sh
rustcut agent "Tighten the hook and add whip transitions on the drops" --project my-edit
```

</details>

## 🤖 Hand it to your agent

RustCut speaks MCP, so any AI agent that does can edit video with it: **Claude Code, Codex, Gemini CLI, Antigravity, Kiro, Cursor, OpenCode, GitHub Copilot, Windsurf, Claude Desktop** and more.

**1. Connect it, once.** In RustCut, press the gear and choose **Connect** next to your agent. That's all.

Prefer the terminal? With the **Windows download**, open the folder that has `rustcut.exe`, right-click an empty space, choose **Open in Terminal**, and run:

```powershell
./rustcut.exe connect all
```

If you **built it with `cargo`**:

```sh
rustcut connect all
```

`all` means every agent found on your computer. For just one, use its name: `claude`, `codex`, `gemini`, `antigravity`, `kiro`, `cursor`, `opencode`, `copilot`, `windsurf` or `claude-desktop`. `rustcut connect` alone shows which are connected. Your other MCP servers stay as they are, and the first time a settings file is changed, a copy of the original is kept beside it.

> [!NOTE]
> This needs version 1.0.1 or newer. If you move `rustcut.exe` to another folder, connect again.

**Using a different agent?** Settings has a message to copy. Paste it into any agent that supports MCP, and it connects itself.

**2. Start a new chat and ask:**

```text
Use RustCut to make a 30 second vertical reel from the clips in my Videos folder, with captions.
```

**Or pick a ready-made command.** Many agents list these when you type `/`, each with its playbook built in. In Claude Code, for example, type `/mcp__rustcut__reel`.

| Command | Does |
| --- | --- |
| `reel` | Turns clips into a vertical reel with captions |
| `talking` | Polishes a video of someone talking |
| `captions` | Adds word-by-word captions |
| `sounds` | Adds sound effects and levels the audio |
| `tighten` | Makes the edit shorter and faster |
| `teaser` | Makes a short teaser for the full video |
| `ideas` | Researches a topic and suggests hooks and a script |
| `check` | Finds what is wrong and fixes it |
| `direct` | Edits from start to finish towards your goal |

Keep the editor open and the agent's edits appear live. The marker glides to each change and says who made it, and Settings shows what every agent has done: steps, failures and when it was last active. For the built-in Director it also counts tokens; your own agent shows its tokens itself.

<details>
<summary><b>Any other app, or by hand</b></summary>

<br>

Open the app's MCP settings file, add this, then restart the app.

```json
{
  "mcpServers": {
    "rustcut": {
      "command": "C:/Users/you/Documents/rustcut/rustcut.exe",
      "args": ["mcp"]
    }
  }
}
```

Change the path to where your `rustcut.exe` is, and keep the forward slashes. If you built it with `cargo`, use `"rustcut"` instead. If the app can't find that, use the full path, usually `.cargo/bin/rustcut` in your home folder.

</details>

<details>
<summary>All 92 tools</summary>

Run `rustcut tools` for descriptions. Groups:

- **project**: create, open, inspect, set_settings, set_brief, write_plan, undo, redo, history, save/list/restore/diff versions, apply_ops, batch
- **assets**: import, list, providers, search, fetch, set_license
- **analyze**: transcribe, silence, scenes, beats, loudness, reframe
- **timeline**: add_clip, add_text, add_color, add_track, set_track, split, trim, move, delete, roll, slip, slide, set_speed, update_clip, close_gaps, remove_ranges, remove_silence, remove_fillers, cut_to_beats, split_screen, hide_jump_cuts, add_marker
- **fx**: list, apply, remove, apply_look, color_grade, set_keyframes, punch_in, plus transition_apply
- **text**: add_captions, style_captions, set_words
- **audio**: add_music, get_sounds, add_sfx, set_gain, duck, normalize
- **review**: render_frame, contact_sheet, render_preview, run_critic, compare_reference
- **reference**: add, list
- **export**: render, presets, credits, reveal (show the file in Explorer/Finder)
- **skills**: list, read, recommend
- **ui**: navigate, snapshot, click, type, drag, scroll, key, point, seek, say

</details>

## ⚡ Fast where you wait

Milliseconds per action for an agent working over MCP. Lower is better.

| Action | Before | Now | |
| :--- | ---: | ---: | :--- |
| Add a clip | 421 | **0.25** | 🦀🦀🦀🦀🦀 about 1,700× |
| Undo a step | 422 | **0.22** | 🦀🦀🦀🦀🦀 about 1,900× |
| Look at a frame again | 714 | **0.8** | 🦀🦀🦀🦀 about 850× |
| Look at a new frame | 905 | **131** | 🦀🦀 7× |
| Import four clips | 10,525 | **1,609** | 🦀🦀 6.5× |
| First 10-second preview | 7,245 | **5,050** | 🦀 1.4× |

<sub>Median times on a 2016 laptop (Intel Core i5-6300U, 8 GB, built-in graphics), with four 1080p clips and a 200-cut timeline. New pictures still have to be rendered, so they gain the least. Time your own machine with <code>rustcut bench</code>.</sub>

## 🦀 Powered by Rust

- **Zero lines of `unsafe`.** Every crate says `#![forbid(unsafe_code)]`, so the compiler holds us to it.
- **Time is a fraction, never a float.** A cut at 1001/30000 of a second stays exactly there, however many edits later.
- **Every edit knows its own opposite.** Undo isn't a snapshot; it's the same operation run backwards, for you and the AI alike.
- **It hears the beat by itself.** The beat finder runs on our own FFT.
- **A tiny crate list.** No async runtime and no web framework: the server is plain `std`. The Windows program is about 6 MB, editor included.

```mermaid
flowchart LR
    you(["🧑 You"]) --> server
    agent(["🤖 Claude Code or any MCP client"]) --> server
    server["cm-server<br>editor + MCP"] --> director["cm-director<br>92 tools"]
    director --> core["cm-core<br>timeline + undo"]
    director --> media["cm-media<br>FFmpeg renders"]
    director --> analysis["cm-analysis<br>beats, silence, speech"]
    director --> critic["cm-critic<br>marks the work"]
    director --> skills["cm-skills<br>27 playbooks"]
    director --> assets["cm-assets<br>free stock + licenses"]
    critic -. "fix this" .-> director
```

## 🎛️ The editor

<img src="docs/media/editor.jpg" width="100%" alt="The RustCut editor: media on the left, a breaking wave in the player, the Director chat on the right, and a surf-trip edit on the timeline.">

Media on the left, player in the middle, Director on the right, timeline along the bottom. If you've edited video before, your hands already know it. The layout also adapts to small windows. For now RustCut runs on your computer only: there's no phone app or online version yet.

| Key | Does | Key | Does |
| :---: | --- | :---: | --- |
| <kbd>Space</kbd> | Play | <kbd>S</kbd> | Split |
| <kbd>Q</kbd> <kbd>W</kbd> | Trim to the playhead | <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Undo, no matter who did it |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Find any action | <kbd>?</kbd> | Every shortcut |

## ✨ What makes it different

| | |
| --- | --- |
| **The agent is the primary user** | 92 tools with agent-facing descriptions: project, assets, analysis, timeline, effects, captions, audio, review, export, skills and screen control. One registry serves the CLI, the HTTP API, MCP and the in-app agent. |
| **It sees what it makes** | `review_render_frame` and `review_contact_sheet` return images the model looks at. The editor's `/api/frame` renders any instant of the composite. |
| **It reviews itself** | A measured critic scores pacing, the hook, caption safety, title safe areas, loudness (LUFS, true peak), black frames, licenses and platform spec. Each finding comes with the tool call that fixes it. |
| **It knows the craft** | 27 editing playbooks (`skills/`): pacing, shot language, music sync, short-form, documentary, trailer, color, captions, sound design. They are plain Markdown, so anyone can add one. |
| **Full screen control, scoped to the editor** | `ui_snapshot` reads every control by its stable `data-cm` id; click, type, drag, scroll, key, point, seek and say act with real DOM events. A visible marker outlines clicks and draws arrows on drags. |
| **It follows a reference** | Give it a link (YouTube, TikTok, Instagram, Vimeo... through yt-dlp), a picture, a page with one, or a file. For a video, `reference_add` measures its shot lengths, how the pace builds, tempo, cuts on the beat, loudness and look, and shows the model every shot. `review_compare_reference` then says where your edit differs. References are studied, never used: the critic blocks any reference footage in the edit. |
| **Every edit is undoable** | Edits are invertible operations on a rational-time model (no float drift). Undo works the same for you, the director and any MCP agent. |
| **Licenses are tracked** | Free stock search (Pexels, Pixabay, Openverse, Freesound) records every import in a license ledger, and exports ship a `credits.md`. |
| **Local first** | Std-only HTTP server, local Whisper transcription, FFmpeg rendering. No cloud needed except the optional director. |

## 🍿 Made with RustCut

**[Big Buck Bunny: a 30-second trailer](examples/big-buck-bunny-trailer/).** A real edit of the Blender
Foundation's open film, made entirely through the tool API: 125 shots detected, 20 chosen, cut on a
99.4 BPM beat grid, titled, letterboxed, reviewed and exported. Its critic reports found six engine
bugs, now fixed. The write-up shows each one.

**[We choose to go to the moon](examples/we-choose-the-moon/).** A vertical short of Kennedy's 1962 Rice
University speech: transcribed locally with Whisper, captioned word by word, then re-cut in the style of a
viral 5.6M-view motivational edit given as a YouTube reference, with public-domain NASA footage and a
96 BPM music bed whose drop lands on the line. All public domain or CC BY.

## 🚧 Honest status

This is **Version 1**, and it's young: expect rough edges, and please report them. What works today: multi-track editing with ripple, roll, slip and slide; speed;
transforms and keyframes; 17 transitions; 12 looks and LUT support; blur, sharpen, vignette, grain,
chroma key, push-ins, shake and glitch; animated titles; word-timed captions; beat-synced montage;
silence and filler removal; ducking; loudness-normalized export (H.264, H.265, AV1, VP9, ProRes, GIF) to every aspect ratio; the critic; MCP;
and the in-app director.

Not yet: GPU preview (frames render through FFmpeg: scrubbing is near-real-time, and Play streams pieces that start in a few seconds rather than instantly),
OpenTimelineIO and FCPXML interchange, tracking and stabilization, and ready-made Mac and Linux downloads.
See [`docs/capability-map.md`](docs/capability-map.md) for the full list.

## 💛 Join the crew

You don't need to know Rust to help. The easiest first contribution is a **skill pack**: a Markdown playbook in [`skills/`](skills) that teaches the Director a style. Wedding highlights, cooking reels, football recaps, anime edits: if you know how it's cut, write it down.

Rustaceans are welcome too. Start with [CONTRIBUTING.md](CONTRIBUTING.md), or [tell us what broke](https://github.com/Ashelycole1/RUSTCUT/issues). And if the crab made you smile, a ⭐ helps other people find it.

<details>
<summary><b>Coming from Cinemind?</b></summary>

<br>

RustCut is the same program under a new name. Projects saved as `*.cinemind.json`, settings and keys in
`~/.cinemind`, and `CINEMIND_*` variables all keep working. The command is now `rustcut`, so reconnect
Claude Code with the steps in [Hand it to your agent](#-hand-it-to-your-agent).

</details>

## 🙏 Credits

RustCut stands on other people's open work. Thank you.

| Who | What | License |
| --- | --- | --- |
| [FFmpeg](https://ffmpeg.org) | Every frame and every export | LGPL / GPL, installed separately |
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp) | Speech to text on your own computer | MIT |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Reading a reference video from a link, if you have it | Unlicense, installed separately |
| [Agent Reach](https://github.com/Panniantong/Agent-Reach) by Panniantong | The research tool that the `research-before-editing` playbook can use, if you have it | MIT, installed separately |
| [Freesound](https://freesound.org) recordists | The 34 sound effects; each project's `credits.md` names them | CC0 |

**Studied for inspiration:** [Vibha Ramprakash](https://github.com/Vibha-Ramprakash) ([@vibha.in.progress](https://www.instagram.com/vibha.in.progress/)) shares free guides on editing with Claude:
[video effects](https://github.com/Vibha-Ramprakash/claude-video-effects), [caption styles](https://github.com/Vibha-Ramprakash/claude-caption-styles), [cinematic Remotion](https://github.com/Vibha-Ramprakash/remotion-cinematic-skill), [reel editing](https://github.com/Vibha-Ramprakash/reel-editing-skills), [carousels](https://github.com/Vibha-Ramprakash/claude-carousel-system), [effect prompts](https://github.com/Vibha-Ramprakash/viral-video-effects-prompts), [motion graphics](https://github.com/Vibha-Ramprakash/motion-graphics-claude) and [video codes](https://github.com/Vibha-Ramprakash/claude-video-codes).
They are worth reading. Their terms don't allow putting them inside an app, or don't say, so RustCut includes none of their text, code or pictures. Our playbooks are our own.

## 📜 License

MIT or Apache-2.0, at your option. RustCut is a clean-room project. It is not affiliated with, and contains no code, assets or presets from, any commercial editor.

<div align="center"><sub>Made with 🦀 and a lot of <code>cargo test</code>.</sub></div>
