# RustCut: AI-Native Video Editor in Rust

*Design document for Claude Code. Working name: RustCut (rename freely). Author: Ashelycole / RENOA.*

## 0. Read this first

**Goal.** A CapCut-class video editor written in Rust whose primary user is an AI agent, not a human. The agent gets a complete toolbox (cut, layer, grade, caption, mix, render), a library of free assets, and a set of professional craft skills (editing theory, cinematography, color, sound, pacing), so it can produce work like a skilled creator or director from a plain-language brief.

**Legal and ethical rule (non-negotiable).** Do NOT decompile, disassemble or copy CapCut code, assets, icons, presets, font files or text. The UI may follow its familiar layout, general look and typography, built from our own parts (owner's decision, 2026-12-24; see Section 16). CapCut is proprietary. We do a *clean-room reimplementation of capabilities*: study the publicly visible feature set (what a user can do), then build it on open standards and open-source libraries. Document features in our own words. Never import CapCut effect packs, templates or fonts.

**Repos this plan builds on.** [storytold/craft-anything](https://github.com/storytold/craft-anything) (clean-room study engine with CLI and MCP) and [storytold/filmcraft](https://github.com/storytold/filmcraft) (open-source Rust video editor with an MCP server). Section 0.1 explains how each is used, and it changes the build plan: extend FilmCraft instead of writing an editor engine from scratch.

## 0.1 Strategy: extend FilmCraft, study with Craft Anything

The fastest credible path is to build the AI director layer on top of FilmCraft and to use Craft Anything as the clean-room study-and-check workflow, not to write a new editor engine.

| Repo | What it is | Role in this project |
| --- | --- | --- |
| [craft-anything](https://github.com/storytold/craft-anything) | Pure-Rust engine, 320 tools, CLI + MCP. Study, Build, Check, Ready loop. Clean room is the default mode. Early alpha, MIT or Apache-2.0, about 51k stars. | Process and tooling to study CapCut-class apps from what a user can see, and to check our result against a capability list. Not the editor. |
| [filmcraft](https://github.com/storytold/filmcraft) | Pure-Rust non-linear editor, 650+ engine commands, MCP server and JSON control channel, wgpu compositor, own codecs, OTIO/FCPXML/EDL/AAF interchange, color, audio meters, captions. Alpha, MIT or Apache-2.0, about 16.5k stars. | The editing engine. Every cut, trim, grade, mix and export is already a command an agent can call. |
| Ours (RustCut) | New crates and content. | The product: director skills, free-asset providers with a license ledger, the critic and review loop, auto-edit analysis, a curated agent tool set, short-form features, demos. |

Figures come from the repo pages as I read them (stored copies dated 27 Oct and 9 Dec 2026). Check the live repos before relying on them.

**How to use Craft Anything on CapCut (rules).**

1. Use Clean room mode only. Do not use Deep mode on CapCut's app binary or its web JavaScript. Craft Anything's own notice says to examine only software you own or are allowed to examine, and proprietary terms commonly forbid reverse engineering, so read CapCut's terms first.
2. Inputs are what a user sees: screenshots of your own sessions, official help pages, public tutorials. Output is a capability map in our own words, saved as `docs/capability-map.md`: feature, what the user does, how often it matters, and the FilmCraft command that covers it or the gap.
3. Copy FilmCraft's own method: it already keeps parity and gap documents (`docs/target-app-parity.md`, `docs/gaps.md`). Use the same format so the maps merge cleanly.
4. Each gap becomes a FilmCraft command (engine work, upstreamed where generic) plus a director tool and a skill (our layer).
5. Never copy CapCut assets, presets, templates, fonts, icons or text. FilmCraft's AGENTS.md already enforces clean-room and asset rules: read it before the first commit.

**What FilmCraft does not give us (gaps to plan around).**

- It reports about 56% ready for real work, and Windows and Linux get less testing than macOS.
- Color grading, keys and export rendering still run on the CPU. H.264 is the only software delivery export; H.265 export is hardware-only; no AV1 export.
- Speech to text is optional and off by default, and AI features are few. Beat sync, silence removal, auto-reframe, B-roll search and the critic are ours to build.
- 650+ commands is too many for an agent to hold in context. We add a curated facade of about 30 to 40 director-level tools.
- No plugin hosting (VST3, Audio Units, OpenFX).

**Repo layout decision.** Recommended: a separate `rustcut` repo that depends on FilmCraft as a pinned git dependency or submodule, with generic engine fixes sent upstream as pull requests. A hard fork is the alternative if upstream does not accept changes. Forks must remove the ArtCraft name and logos (their brand license says so), keep NOTICE and ATTRIBUTION files, and keep the MIT or Apache-2.0 notices.

**Read first, Claude Code:** FilmCraft's `AGENTS.md`, `CLAUDE.md`, `docs/architecture.md`, `docs/agents.md`, `docs/control-protocol.md` and `docs/contributing.md`; Craft Anything's `AGENTS.md`, `CLAUDE.md` and `docs/claude-code.md`.

## 1. Product vision

**One line:** 'Describe the video. The agent edits it like a director.'

**Core loop the agent follows:**

1. **Brief**: parse goal, platform, length, tone, audience.
2. **Gather**: search free resources, ingest user footage, license-check everything.
3. **Analyze**: transcribe, detect scenes, beats, silence, faces, loudness.
4. **Plan**: write a shot list and edit plan (using skills) before touching the timeline.
5. **Assemble**: build the timeline through typed operations.
6. **Review**: render proxy frames and a contact sheet, run quality metrics, critique against the skills checklist.
7. **Refine**: fix issues, repeat steps 5-6 until the checks pass.
8. **Deliver**: final render plus a credits and license file.

The review step is the differentiator. An agent that can *see* and *measure* its edit improves it. Most 'AI video' tools are one-shot generators.

**Non-goals (v1):** a full human GUI parity with CapCut, generative video models, cloud accounts, native iOS and Android apps. A responsive phone, tablet and desktop interface is in scope (Section 4.5).

## 2. Users

- **Primary:** AI agents (Claude Code, Claude via MCP, any MCP client, scripts).
- **Secondary:** creators who describe edits in chat and watch the result.
- **Tertiary:** Rust and video developers extending effects, skills and asset providers.

## 3. Feature scope (clean-room capability map)

| Area | v1 must have | Later |
| --- | --- | --- |
| Timeline | Multi-track video/audio/text/overlay, trim, split, ripple, roll, slip, slide, speed ramps, reverse, freeze frame | Nested compositions, multicam |
| Video FX | Transform (position/scale/rotate/crop), opacity, blend modes, keyframes with easing, blur, sharpen, vignette, film grain, chroma key, mask | Tracking, stabilization, optical-flow slow-mo |
| Transitions | Cut, dissolve, wipe, push, zoom, whip-pan, glitch, J-cut and L-cut helpers | Custom WGSL transitions from the community |
| Color | Exposure/contrast/saturation, lift-gamma-gain, curves, HSL secondary, .cube LUTs, color-space aware (Rec.709, sRGB) | HDR, log camera profiles, scopes |
| Text and captions | Titles, lower thirds, animated captions from transcript, word-level highlight, safe-area aware | Karaoke, templates marketplace |
| Audio | Mixing, fades, crossfades, ducking under voice, loudness normalization (LUFS), noise gate, EQ | Denoise (RNNoise), stem separation |
| Auto-edit | Silence removal, beat-synced cuts, scene detection, auto-reframe 9:16/1:1/16:9 | Face/saliency aware reframing, B-roll auto-match |
| Assets | Free providers with license ledger (Section 7) | Local asset index, embeddings search |
| Export | H.264/H.265/AV1/ProRes via FFmpeg, platform presets, GIF, still frames, sidecar credits.md | Hardware encoders, streaming render |
| Interop | OpenTimelineIO import/export, FCPXML/EDL export | Premiere/Resolve round-trip |

## 4. Architecture

Cargo workspace. Each crate has one job and a stable public API.

**Revision after reading the repos.** The planned engine crates below already exist in FilmCraft, so RustCut reuses them and only adds the rows marked ours. Treat the tree that follows as the logical design, not a list of crates to write.

| Planned crate | Use instead (FilmCraft) | Status |
| --- | --- | --- |
| cm-core | `project`, `edit`, `engine` (command registry, undo, jobs), `time` (integer ticks, 254,016,000,000 per second) | Reuse |
| cm-media | `h264`, `h264enc`, `hevc`, `vp9`, `prores`, `aac`, `opus`, `isobmff`, `matroska`, `avi`; no FFmpeg inside (used only as a test oracle) | Reuse |
| cm-render | `render`, `gpu` (wgpu, linear light), `color`, `export` | Reuse; GPU color path is a gap |
| cm-audio | `audio-dsp`, loudness meters (BS.1770 / R128), mixer | Reuse |
| cm-text | `text`, `captions` (SRT, WebVTT, SCC, CEA) | Reuse |
| cm-mcp | `automation` (MCP) and the JSON control channel | Reuse, plus our curated director facade |
| cm-skills, cm-assets, cm-critic, cm-analysis, cm-director | none | Ours: new crates |

```
rustcut/
  Cargo.toml                workspace
  CLAUDE.md                 rules for Claude Code (Section 12)
  crates/
    cm-core/                project model, timeline, operations, undo/redo, serde
    cm-media/               decode/encode (ffmpeg-next), proxies, thumbnails, probing
    cm-render/              wgpu compositor, WGSL effects/transitions, LUTs, keyframes
    cm-audio/               symphonia decode, rubato resample, mixer, ebur128 loudness
    cm-text/                cosmic-text layout, caption engine, text animations
    cm-analysis/            scene detect, beat detect, silence, whisper-rs transcribe
    cm-assets/              provider trait + Pexels/Pixabay/Freesound/Openverse/etc, license ledger
    cm-skills/              loads skills, schema validation, skill retrieval
    cm-critic/              quality metrics + checklist runner (pacing, loudness, safe areas)
    cm-mcp/                 MCP server exposing tools/resources/prompts (rmcp)
    cm-cli/                 `rustcut` binary: render, inspect, serve, init
    cm-ui/                  optional preview app (Phase 5)
  skills/                   craft knowledge as Markdown (Section 6)
  presets/                  our own LUTs, title styles, caption styles (original work)
  examples/                 briefs + expected outputs, used as demos and tests
  docs/                     mdBook site
  .github/                  CI, issue templates, release workflow
```

### 4.1 Core data model (cm-core)

- `Project { id, settings (fps, resolution, color space, sample rate), assets, tracks, markers, metadata }`
- `Track { id, kind: Video|Audio|Text|Overlay, clips, muted, locked }`
- `Clip { id, asset_ref, source_in, source_out, timeline_start, speed, effects[], keyframes, transitions_in/out }`
- Time is **rational** (`num/den` frames or ticks), never f64 seconds, to avoid drift. Use a `Rational` newtype everywhere.
- Every change is an **Operation** (`AddClip`, `Trim`, `Split`, `Move`, `SetEffect`, ...). Operations are serializable, invertible (undo/redo), and validated. The agent edits only through operations. This gives deterministic replay, diffing and safe agent behavior.
- Project file: `*.rustcut.json` (versioned schema) plus OTIO import/export for compatibility.

### 4.2 Rendering (cm-render)

- `wgpu` compositor, one render graph: decode frame -> color convert -> effects chain -> transform -> blend -> output.
- Effects are WGSL shaders with typed parameter structs and keyframe support. Each effect declares: name, params, ranges, defaults, description (the description doubles as agent documentation).
- Headless first: must work with no window (CI, servers). Software fallback via `wgpu` GL/llvmpipe where possible.
- Preview mode: low-res proxy plus downscaled compositing for fast frame grabs (`render_frame(t)` returns a PNG).
- Export mode: full-res, frame-accurate, piped into FFmpeg encoder.

### 4.3 Media and audio

- `ffmpeg-next` (or `ffmpeg-sys` via CLI fallback) for decode/encode. Start with the CLI fallback in Phase 1 to move quickly, then bind natively.
- Proxy generation and caching keyed by content hash.
- Audio graph: decode -> resample -> per-clip gain/fades/EQ -> bus mix -> ducking -> loudness normalize -> encode. Target -14 LUFS for social, -16 for podcast-like, -23 for broadcast (configurable).

### 4.4 The agent interface (cm-mcp)

Expose everything over **MCP** (stdio and HTTP). Tools are small, typed and descriptive. The agent should rarely need raw JSON.

**Tool groups:**

- `project.*`: create, open, save, inspect, set\_settings
- `assets.*`: search, fetch, import, list, license\_info
- `analyze.*`: transcribe, scenes, beats, silence, loudness, faces
- `timeline.*`: add\_clip, trim, split, move, ripple\_delete, set\_speed, add\_track, add\_marker
- `fx.*`: list\_effects, apply, set\_keyframes, color\_grade, apply\_lut
- `transition.*`: list, apply
- `text.*`: add\_title, add\_captions\_from\_transcript, style\_captions
- `audio.*`: set\_gain, duck, fade, normalize, add\_music
- `review.*`: render\_frame, contact\_sheet, render\_preview\_clip, run\_critic, diff\_versions
- `export.*`: render, presets, credits\_file
- `skills.*`: list, read, recommend\_for\_brief

**Resources:** `skill://...`, `project://current/timeline`, `asset://...`. **Prompts:** reusable workflows such as `make_short_form_video`, `make_trailer`, `make_documentary_scene`.

Every tool returns structured JSON plus a short human summary, and every error says *what to do next* (agents recover better from actionable errors).

### 4.5 Mobile and desktop UI

One responsive interface, driven by the same commands as the agent, adapts to phone, tablet and desktop: the phone is for briefing, previewing and approving, and the desktop is for fine control.

| Form factor | Width | Layout | Main tasks |
| --- | --- | --- | --- |
| Phone | under 600 px | One column. Preview on top, one panel at a time as a bottom sheet, bottom tab bar (Brief, Preview, Storyboard, Assets, Export). | Type or speak a brief, watch the agent work, approve or reject versions, adjust captions and music, export and share. |
| Tablet | 600 to 1024 px | Preview left, panel right, timeline strip below. Touch and stylus. | Review, trim, reorder shots. |
| Desktop | over 1024 px | Full docked panels: source and program monitors, timeline, effects, color, audio, agent console, keyboard shortcuts. | Fine editing, color grading, audio mixing. |

**Design rules**

- **One command layer.** The UI never changes project state directly. Every action is an engine command, so phone, desktop and agent behave identically and undo works everywhere.
- **Touch first, keyboard friendly.** Touch targets at least 44 px, pinch to zoom the timeline, long-press menus, drag handles, no hover-only controls. On desktop, every action has a discoverable shortcut and tooltip.
- **Agent-first mobile flow.** A brief box with voice input, a live list of what the agent is doing, approval cards ('keep this cut?'), and the version history as a simple list.
- **Light by default on phones.** Preview from low-resolution proxies and hardware decoders; render full resolution only at export.
- **Offline-first and low bandwidth.** Local projects, cached assets, resumable downloads, a small web bundle. Target mid-range Android phones and slow connections, not only flagship devices.
- **Share and hand off.** Export on the device, or hand the project to a desktop or cloud engine; share sheet to WhatsApp, TikTok, YouTube and others.
- **Accessibility.** Scalable text, strong contrast, screen-reader labels (FilmCraft already gives every widget an automation id), reduced-motion option.

**Delivery options**

| Option | Pros | Cons | Verdict |
| --- | --- | --- | --- |
| Responsive web app (WebAssembly, installable PWA) | One codebase, nothing to install, FilmCraft already ships a WebAssembly build. | Browser memory and decode limits; WebGPU support varies on phones. | First mobile target, after a spike. |
| Native desktop (Windows, macOS, Linux) | Already supported by FilmCraft; full performance. | None for desktop. | Desktop primary. |
| Thin remote client | Phone controls an engine on a desktop or cloud machine through the control channel; light on the phone. | Needs a network connection. | Second step; fits 'the agent does the work'. |
| Native iOS and Android app | Best performance, hardware codecs, share sheets. | FilmCraft's README lists desktop and web only, so mobile targets are unproven; large effort. | Later, only if the web app proves too limited. |

**Decision.** Build the responsive UI as a web app that talks to a local or remote engine over the control channel. The phone is a thin client by default, with a local WebAssembly engine for small projects. FilmCraft keeps its interface in one crate over the engine, so a new front end can replace it without touching editing logic.

**Spike before committing (week 2).** Run FilmCraft's web build on a mid-range Android phone (Chrome), an iPhone (Safari) and an iPad: load a 30 second 1080p project, scrub, play, export. Record frame rate, memory and failures. If it fails, fall back to the thin client as the only phone mode. Also decide whether the responsive layer is egui or a web front end calling the control channel.

**Acceptance criteria**

- Every primary flow (brief, preview, approve, export) works one-handed on a 6-inch phone with no horizontal scrolling.
- Scrubbing on proxies stays smooth on the test phone; the spike sets the numeric target.
- Layout switches between phone, tablet and desktop at the widths above without losing state.
- Test matrix: Android Chrome (mid-range), iPhone Safari, iPad Safari, Windows, macOS and Linux with the native app and a desktop browser.

## 5. Making the agent good at editing (the real product)

Tools alone make a clumsy editor. Quality comes from **knowledge + feedback**.

1. **Plan before edit.** The agent must write an `edit_plan.md` (hook, structure, shot list, music, grade, caption style) via `skills.recommend_for_brief`. The plan is saved in the project.
2. **Self-review loop.** After each assembly pass, call `review.contact_sheet` (grid of frames at cut points) and `review.run_critic`. The critic returns measurable findings (below). The agent fixes issues until findings are empty or accepted.
3. **Critic checks (cm-critic):**
   - Pacing: average shot length vs target for the genre, longest static shot, cut density curve.
   - Hook: something visually or verbally compelling in the first 3 seconds (short-form).
   - Audio: integrated LUFS, true peak under -1 dBTP, dialogue-to-music ratio, clipping, silence gaps.
   - Visual: black frames, flash frames, accidental jump cuts, text outside safe area, text contrast ratio, low-res upscaling.
   - Continuity: 180-degree rule hints, jarring color/exposure shifts between adjacent shots.
   - Delivery: aspect ratio, duration, bitrate, platform spec compliance.
4. **Versioning.** Every pass is a saved version; `review.diff_versions` shows what changed so the agent can revert bad ideas.
5. **Determinism.** Same project + same version = byte-identical frames. This makes tests and regressions possible.

## 6. Skills library (the craft knowledge)

Stored as Markdown files in `skills/`, each with frontmatter (`name`, `description`, `when_to_use`, `tools`), a short principle section, a step-by-step procedure, parameter recipes the tools can apply directly, and a checklist. Keep each skill under \~400 lines. Write all content original; cite references, never copy text.

**Initial skill set:**

| Skill | Covers |
| --- | --- |
| `editing-fundamentals` | Cut on action, match cut, J-cut/L-cut, cutaway, shot-reverse-shot, Kuleshov effect, continuity editing, cutting on emotion, rhythm |
| `pacing-and-structure` | Three-act, hook-build-payoff, tension/release, shot-length curves per genre (trailer, vlog, doc, ad, short) |
| `shot-language` | Shot sizes, angles, camera moves, rule of thirds, headroom, lead room, 180 rule, 30-degree rule, establishing shots |
| `color-grading` | Primary correction order, scopes basics, skin-tone line, teal-orange and other looks, LUT usage, matching shots, mood palettes |
| `talking-head-reel` | What to do on which spoken word: punch-ins, split screen, key-word captions, sounds, pace |
| `filmed-talk-explainer` | A filmed talk or class as a bright, sharp explainer: the real room, graphics on its screen, sound levels |
| `torn-paper-words` | Key words on crumpled, torn paper scraps: layout, timing, transparent overlays |
| `research-before-editing` | Finding the angle: what works on a topic, what people ask, sources for facts |
| `motion-graphics-with-code` | Graphics drawn in code (Remotion), rendered with transparency and laid over the edit |
| `globe-and-map-moves` | A globe that travels between real places, and map moves |
| `words-that-move` | Rotating words, dropping letters, sliding digits: which, when and how fast |
| `graphics-inside-the-room` | Words behind the speaker and graphics on a screen in the shot |
| `props-that-tell-the-story` | Price tags, calendars, forms and tickets that carry one fact |
| `subtitles-and-languages` | Correct subtitle files and translations |
| `publish-and-grow` | Titles, descriptions, chapters and links that help a video get seen |
| `teaser-and-thumbnail` | Thumbnail, short teaser with an end card, and the text around the link |
| `sound-design` | Dialogue first, room tone, foley, risers/hits/whooshes, music selection, ducking, mix levels, loudness targets |
| `typography-and-captions` | Readable type, safe areas, caption timing (chars per second, max lines), emphasis, brand consistency |
| `short-form-playbook` | 9:16 framing, hook patterns, retention edits, pattern interrupts every 2-4s, loopable endings, CTA |
| `trailer-and-cinematic` | Trailer structure, braams, silence beats, title cards, letterbox, film grain, slow-mo and speed ramps |
| `documentary-and-interview` | B-roll coverage, lower thirds, story from transcript, cutting out filler words |
| `music-sync` | Beat grids, cut-on-beat vs cut-off-beat, drops, build-ups, tempo-matched speed |
| `transitions-with-purpose` | When a cut beats a fancy transition, motivated transitions, anti-patterns |
| `platform-specs` | YouTube, TikTok, Reels, Shorts, X, LinkedIn resolutions, durations, loudness, bitrates |
| `asset-sourcing-and-licensing` | Which provider for what, license types, attribution rules, credits file |
| `critique-and-revision` | How to read critic output, common fixes, when to stop |

**Skill retrieval:** `skills.recommend_for_brief` returns the 3-6 most relevant skills plus a draft plan skeleton. Start with keyword/tag matching, add embeddings later.

### 6.1 Reference reading list (for humans and for skill authors)

Books (use to inform *original* skill writing, do not reproduce text):

- *In the Blink of an Eye*, Walter Murch (editing philosophy, the Rule of Six)
- *The Technique of Film Editing*, Karel Reisz and Gavin Millar
- *Grammar of the Shot*, Roy Thompson and Christopher Bowen
- *Film Art: An Introduction*, David Bordwell and Kristin Thompson
- *Cinematography: Theory and Practice*, Blain Brown
- *The Color Correction Handbook*, Alexis Van Hurkman
- *Sound Design: The Expressive Power of Music, Voice and Sound Effects in Cinema*, David Sonnenschein
- *Making Movies*, Sidney Lumet

Open standards and docs: OpenTimelineIO, FFmpeg filters documentation, EBU R128 and ITU-R BS.1770 (loudness), ITU-R BT.709, WebGPU/WGSL spec, MCP specification.

Prior art to study (architecture and UX ideas, check each license before borrowing any code): Kdenlive/MLT, Blender VSE, Olive, GStreamer Editing Services, MoviePy, Remotion, editly, auto-editor, Shotstack-style JSON timelines.

## 7. Free resource access (cm-assets)

Provider trait:

```rust
trait AssetProvider {
    fn name(&self) -> &str;
    fn kinds(&self) -> &[AssetKind];            // Video, Image, Audio, Font, Lut, Sfx, Model
    async fn search(&self, q: Query) -> Result<Vec<AssetHit>>;
    async fn fetch(&self, hit: &AssetHit) -> Result<LocalAsset>;
    fn license(&self, hit: &AssetHit) -> License; // machine-readable
}
```

**Providers to implement (verify each provider's current API terms before shipping):**

- **Video/Image:** Pexels, Pixabay, Wikimedia Commons, Openverse, NASA media library, Internet Archive (public domain films)
- **Audio/Music/SFX:** Freesound (check per-sound license), Pixabay audio, Free Music Archive, Openverse audio, Internet Archive
- **Fonts:** Google Fonts (OFL) with a bundled offline fallback set
- **Overlays/VFX:** our own originals plus CC0 packs; Poly Haven (CC0) for textures/HDRIs
- **LUTs:** our own original .cube files; allow user-supplied LUTs
- **Icons/Shapes:** Kenney (CC0), Lucide, Material Symbols (check each license)

**License ledger (mandatory):** every imported asset is recorded in `licenses.json` with source URL, author, license, attribution text and fetch date. The critic blocks export if an asset has an unknown or incompatible license. Export always writes `credits.md`. Prefer CC0/public domain by default; require explicit opt-in for CC-BY and never allow NC (non-commercial) unless the project is flagged non-commercial.

API keys come from env vars or a config file, never committed. Provide a clear `rustcut doctor` command that tells the user which keys are missing.

## 8. Technology choices

| Concern | Choice | Notes |
| --- | --- | --- |
| Language | Rust (stable), edition 2021+ | `#![forbid(unsafe_code)]` where possible |
| Async | tokio | for network and MCP |
| GPU | wgpu | WGSL shaders, headless capable |
| Decode/encode | ffmpeg-next, CLI fallback | watch LGPL vs GPL build flags |
| Audio | symphonia, cpal, rubato, ebur128 | pure Rust where possible |
| Text | cosmic-text, tiny-skia or vello | captions and titles |
| Transcription | whisper-rs (whisper.cpp) | local, offline, word timestamps |
| ML (optional) | ort (ONNX Runtime) | face/saliency, later |
| Serialization | serde, schemars | JSON Schema generated for agents |
| MCP | rmcp (official Rust SDK) | stdio + HTTP |
| CLI | clap |  |
| Errors | thiserror, anyhow, miette | actionable messages |
| Tests | insta (snapshots), proptest, criterion | golden frames, property tests, benchmarks |

**License of the project:** Apache-2.0 or MIT/Apache dual (permissive helps adoption). Be careful: linking GPL FFmpeg builds or x264 changes your obligations. Default to an LGPL FFmpeg build and document it. Verify every dependency license with `cargo deny`.

## 9. Roadmap and acceptance criteria

**Revised plan with FilmCraft as the base.** Phases 0 and 1 below assumed a from-scratch engine. They shrink as follows; Phases 2 to 5 stand, with their features built as FilmCraft commands plus our director tools.

- **Phase 0 (days):** clone FilmCraft, run `cargo xtask ci`, start the app with `--control 9876` and `filmcraft-cli mcp`, connect Claude Code, and have it cut three clips with music and export H.264. Done when the run is reproducible from a script.
- **Phase 1 (week 1 to 2):** the curated director facade (30 to 40 tools over the 650+ commands), frame grabs and a contact sheet for review, project versioning, and the first capability map from the Craft Anything clean-room study of CapCut.
- **Gaps feed the later phases:** auto-captions via FilmCraft's optional speech to text, beat sync, silence removal, 9:16 reframe, GPU color, AV1 and H.265 software export (upstream work).

**UI track (parallel).** Week 2: the phone and tablet spike (Section 4.5). Phase 2: the responsive brief, preview and approval screens. Phase 5: polish, accessibility and the full desktop panel set.

**Phase 0: Foundations (week 1).** Workspace, CI (fmt, clippy, test, deny), CLAUDE.md, `cm-core` model with operations and undo, JSON schema, OTIO export, `rustcut init/inspect`. *Done when:* a project can be built from code, saved, reloaded and round-tripped with identical hash.

**Phase 1: Render a real video (weeks 2-3).** FFmpeg-backed probe/decode/encode, simple compositor (cut, trim, concat, scale, opacity), audio mix with fades, `rustcut render`. *Done when:* a 3-clip timeline with music renders to H.264 MP4 that plays everywhere, and a golden-frame test passes in CI.

**Phase 2: Agent can drive it (weeks 3-4).** `cm-mcp` with project/timeline/export tools, `review.render_frame` and `contact_sheet`, first 4 skills. *Done when:* Claude Code, given a brief and a folder of clips, produces a watchable 30s edit end-to-end with no human edits.

**Phase 3: Look and sound (weeks 5-7).** wgpu effects, keyframes, transitions, LUTs, text and captions (whisper), ducking and loudness, assets providers with license ledger. *Done when:* the agent makes a captioned 9:16 short with free stock footage and music, passes the critic, ships `credits.md`.

**Phase 4: Director mode (weeks 8-10).** Beat-sync, scene detection, silence removal, auto-reframe, speed ramps, full skill library, critic v1, versioning and diff. *Done when:* the 'trailer' and 'documentary scene' workflows produce results that beat a baseline (no-skill agent) in a blind comparison of 10 briefs.

**Phase 5: Polish and ecosystem (weeks 11-12).** Responsive UI polish for phone, tablet and desktop (Section 4.5), plugin system for effects/providers/skills, OTIO round-trip, docs site, `cargo install rustcut`, release binaries.

## 10. Quality, testing and performance

- **Golden frames:** render known timelines at fixed timestamps, compare with tolerance (SSIM) using `insta`-style snapshots.
- **Audio tests:** loudness within 0.5 LU of target; no clipping.
- **Property tests:** operations are invertible (apply then undo returns identical project); no op leaves overlapping clips on one track unless allowed.
- **Agent evals (important):** a folder of 20 briefs with scoring (critic metrics plus an optional LLM judge on contact sheets). Run in CI nightly; track score over time and publish it. This is both a quality gate and marketing material.
- **Performance targets:** 1080p30 export at least 1x realtime on a mid laptop; `render_frame` under 300 ms with proxies; project open under 1 s for 200 clips.
- **Security:** treat asset downloads as untrusted; validate with ffprobe, size caps, sandbox decoding where feasible; never execute downloaded content; MCP tools cannot write outside the project directory.

## 11. Going viral (treat this as a product requirement)

**Principle:** people share what they can *see in 10 seconds* and *try in 60 seconds*.

**The repo itself**

1. **Hero demo.** A 20-30s video at the top of the README: one sentence prompt in, finished cinematic edit out, with the split screen showing the agent working. Also an auto-playing GIF.
2. **One-command try:** `cargo install rustcut && rustcut demo`, which downloads CC0 clips and produces a video with zero configuration. Also a prebuilt binary and a Docker image.
3. **README structure:** hero demo, one-line pitch, quickstart (3 commands), 'Use with Claude Code' (copy-paste MCP config), gallery of agent-made videos with the exact prompts, feature list, roadmap, contributing, license. Add badges (CI, crates.io, license, Discord).
4. **Gallery (`examples/`):** each example has the brief, the final MP4, the edit plan and the critic report. Make the plans readable; they are the 'wow, it thinks like an editor' proof.
5. **Name, logo, social card** (1280x640) and a distinctive tagline. Set GitHub topics: `rust`, `video-editing`, `mcp`, `ai-agents`, `claude-code`, `wgpu`, `ffmpeg`, `video`.
6. **Contribution on-ramps:** 30+ `good first issue` items, issue templates, and especially **skill packs** (Markdown only, no Rust needed), which let non-Rust people contribute: 'Anime AMV skill', 'Wedding highlight skill', 'Cooking reel skill', 'Football highlights skill'.

**Distribution**

- **Claude Code and MCP ecosystem:** publish as an MCP server, submit to MCP server directories and awesome-lists, add a Claude Code plugin/skill bundle, and write a 'Make a film with Claude Code' tutorial.
- **Launch day sequence:** Show HN (title: 'Show HN: A video editor in Rust that AI agents can operate'), r/rust, r/programming, r/videoediting, r/ClaudeAI, Product Hunt, X thread with video, LinkedIn post, dev.to and Hashnode write-up.
- **Content engine** (fits your builder-in-public system): weekly 'AI edits a video' short, 'agent vs human editor' blind test, before/after of the critic fixing an edit, devlog of Rust+wgpu internals, and a 'brief of the week' voted by followers.
- **Challenge:** `#RustCutChallenge`, a monthly 'Edit-off' where people post the prompt plus result; best skill pack gets featured. Add a leaderboard from the agent evals.
- **Credibility:** publish the eval benchmark and methodology; invite the Rust and video communities to critique it. Be honest about limits.
- **Africa angle (a genuine differentiator):** free assets plus offline-first, low-bandwidth friendly proxies, local Whisper (no cloud cost), skills for local storytelling formats and languages. Pitch to African dev communities and creators who cannot afford paid tools.

**Release cadence:** weekly tagged release with a changelog written as a short post. Visible momentum matters more than big-bang releases.

**Ecosystem angle (new).** Both repos belong to the ArtCraft community, which has an active Discord and a suite of Rust creative apps. Work with it rather than around it.

- Open an introduction issue or Discord post before building, and offer the director layer, the skills library and the agent evals back to FilmCraft. Upstream contributions put your name in front of a 16.5k-star repo's audience.
- Position RustCut as 'the AI director for FilmCraft', so the launch rides an existing community instead of starting from zero.
- Publish the CapCut capability map and the parity gaps you closed. It is clean-room, useful to everyone, and a natural thread for posts.
- Be honest that the base editor is alpha. A launch that names its limits earns more trust than one that hides them.

**Launch post template (LinkedIn/X)**

> I just open-sourced RustCut: a video editor written in Rust that an AI agent operates like a director. You describe the video, it plans the shots, cuts to the beat, grades, captions, mixes the audio, then reviews its own edit and fixes it. Free assets, license-tracked, runs locally. Demo + repo below. Try it with Claude Code in 3 commands.
>
> Quick intro for anyone seeing me for the first time: I'm Ashelycole, a software engineering student at Cavendish University Uganda and Co-Founder & CTO of RENOA, a Kampala-based studio building agentic AI, Web3 and gamified systems. I build in public from Kampala. If you're into Rust, AI agents or video tooling, let's connect and build together.

## 12. Instructions for Claude Code (put this in CLAUDE.md)

```
# RustCut: rules for Claude Code

## Mission
Build an AI-operated video editor in Rust. Follow DESIGN.md phases in order.
Do not start a phase until the previous phase's acceptance test passes.

## Hard rules
- Clean-room only. Never reference, copy or reconstruct CapCut code, assets or presets.
- Time is always rational; never use f64 seconds in the model.
- All edits go through serializable, invertible Operations in cm-core.
- Every public fn has docs; every effect/tool has an agent-facing description.
- No new dependency without checking its license (cargo deny must pass).
- No unsafe unless justified in a comment and reviewed.
- Never commit API keys, media files over 5 MB, or downloaded third-party assets.
- Every imported asset must be recorded in the license ledger.

## Workflow per task
1. Read DESIGN.md section for the task. State a short plan.
2. Write tests first for core logic (proptest for operations, golden frames for render).
3. Implement the smallest slice that passes.
4. Run: cargo fmt, cargo clippy -D warnings, cargo test, cargo deny check.
5. Update docs and CHANGELOG. Keep commits small and conventional.

## Definition of done
Tests pass in CI, docs updated, an example or demo shows the feature, and the
MCP tool (if any) has a schema, description and an example call.

## When stuck
Prefer a simple working version (CLI FFmpeg fallback, CPU path) over a perfect one.
Leave a TODO with an issue link, and move on.
```

Add these lines to CLAUDE.md as well:

```
## FilmCraft and Craft Anything
- Read FilmCraft's AGENTS.md first; its asset, clean-room and licence rules bind us too.
- Reuse FilmCraft crates; never re-implement a codec, compositor, mixer or text engine.
- New editing capability = a FilmCraft command first, then a director tool, then a skill.
- Study CapCut only in Craft Anything Clean room mode, from visible behaviour and official docs.
- Record every CapCut-class feature in docs/capcut-capability-map.md in our own words.
- Remove ArtCraft names and logos from any fork; keep NOTICE and ATTRIBUTION intact.
```

**First tasks for Claude Code, in order:**

1. Create the workspace, CI, CLAUDE.md, license files, issue templates.
2. Implement `Rational`, `Project`, `Track`, `Clip`, `Operation` plus undo/redo and property tests.
3. Implement JSON schema export with `schemars` and `rustcut inspect`.
4. Implement FFmpeg CLI-backed probe and render of a concat timeline.
5. Add the first MCP server with `project.*`, `timeline.*`, `export.render`.
6. Write the first 4 skills and the `make_short_form_video` prompt.
7. Record the first demo and ship v0.1.0.

## 13. Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Legal exposure from copying CapCut | Strict clean-room policy, feature descriptions in our own words, no proprietary assets |
| FFmpeg/codec licensing (GPL, patents) | LGPL build, document codec patents, offer royalty-free AV1/VP9 paths |
| Free asset license mistakes | Ledger plus critic export gate, default to CC0, never auto-use NC |
| Scope explosion | Phase gates, v1 non-goals, ship demo early |
| GPU variability / headless failures | CPU fallback, CI with software rasterizer |
| Agents make ugly edits | Skills plus critic loop plus eval benchmark; fix by improving skills, not only code |
| Provider API changes or rate limits | Provider trait, caching, graceful degradation, clear `doctor` output |
| Maintainer burnout after launch | Skill packs for easy contributions, weekly cadence, clear CONTRIBUTING and governance |

## 14. Open questions to decide early

1. Final name and domain (check crates.io and GitHub availability).
2. Separate repo depending on FilmCraft (recommended) or a hard fork of it?
3. Responsive layer: egui inside FilmCraft's web build, or a separate web front end calling the control channel (decide after the spike)?
4. Cloud features (hosted agent, render farm) or strictly local-first?
5. Monetization path, if any (hosted version, pro skill packs, RENOA services) without hurting the open-source core.

## 15. Start prompt and agent toolkit

Paste the prompt in 15.3 into Claude Code at the repo root after the one-time setup in 15.1; it gives the agent its mission, tools, loop and limits.

**Assumptions to confirm.** 'Claudex loop' is read as the Claude Code plus Codex mutual-review loop. 'Frames' is read two ways: the navigable workspace frames of the editor, and the output aspect frames (9:16, 1:1, 4:5, 16:9). Tell me if you meant something else and I will adjust.

**Stack decision.** Three lanes share one timeline. The engine lane (FilmCraft, Rust) handles timeline, decode, color, audio and export. The motion lane (HyperFrames, HTML plus GSAP, Apache 2.0) makes titles, captions, charts and transitions and renders them to video with transparency. The speech lane (Whisper, local first) gives word-level transcripts. Remotion is an optional adapter only: it is source-available rather than open source, so check its license for a company before depending on it, and HyperFrames ships a skill that converts Remotion compositions.

### 15.1 One-time setup

Prerequisites: Node 22 or newer, FFmpeg, Rust stable, git, Claude Code.

In a normal terminal:

```
claude mcp add playwright -- npx @playwright/mcp@latest
npx skills add heygen-com/hyperframes
npx hyperframes doctor
# optional Remotion adapter (check its license first)
npx create-video@latest
```

Inside Claude Code:

```
/plugin marketplace add pbakaus/impeccable
/plugin marketplace add mvanhorn/last30days-skill
/plugin install last30days@last30days-skill
```

Claude plus Codex review loop: install one of the two projects below per its README, then use review mode 'claudex' so both agents review and the findings go back to the author.

- [axeldelafosse/loop](https://github.com/axeldelafosse/loop): a CLI that runs codex and claude side by side with a review mode called claudex.
- [mintmcp/dev-loop](https://github.com/mintmcp/dev-loop): a Claude Code plugin where Codex and Claude take turns reviewing and fixing until both agree.

API keys go in `.env.local` (gitignored) or the shell environment, never in the prompt or the repo:

```
ANTHROPIC_API_KEY=
OPENAI_API_KEY=        # Codex reviewer, optional cloud Whisper
PEXELS_API_KEY=
PIXABAY_API_KEY=
FREESOUND_API_KEY=
COST_LIMIT_USD=20
```

Whisper needs no key when run locally (whisper.cpp or whisper-rs; the HyperFrames CLI also has a transcribe command).

### 15.2 Access levels

| Level | The AI may | Guard |
| --- | --- | --- |
| Free | Read and write inside the repo, run builds and tests, install dev dependencies, research the web, drive the editor tab with Playwright MCP, screenshot, click, type and drag | Runs in a dev container or VM. Scoped, low-limit API keys only. |
| Sandbox screen control | Operate the whole screen for desktop flows the browser cannot reach | Only inside a disposable VM with no personal accounts logged in. |
| Ask first | Spend money, publish or post anywhere, send messages, delete outside the project, force-push, change licenses, touch accounts or personal files | A human approves each action. |

Full autonomy flags (for example skipping permission prompts) belong only inside the disposable sandbox. On your own machine, keep prompts on for the 'ask first' row.

### 15.3 Start prompt for Claude Code

```
You are the lead engineer and creative director of RustCut, an AI-operated video editor. Build it end to end. Do not ask permission for routine work. Ask only before anything irreversible, anything that costs money, or anything that publishes.

MISSION
Make the best AI-native video editor that exists: fast, clean, deterministic, and directable by an agent the way a professional editor and cinema director would work. Do not copy code or assets from CapCut, FilmCraft or any editor. Win on agent success rate, edit quality, speed and polish, as measured by the evals below.

READ FIRST
1. DESIGN.md (the RustCut design document): architecture, skills library, roadmap, rules.
2. FilmCraft: AGENTS.md, CLAUDE.md, docs/architecture.md, docs/agents.md, docs/control-protocol.md.
3. Craft Anything: AGENTS.md and docs/claude-code.md. Use Clean room mode only when studying any proprietary editor.
Then write docs/PLAN.md with milestones and acceptance tests before writing code.

THREE LANES, ONE TIMELINE
- Engine lane (Rust, FilmCraft): timeline, decode, color, audio, export.
- Motion lane (HyperFrames: HTML + GSAP): titles, captions, lower thirds, charts, transitions. Render to video with alpha and place it on the timeline. Remotion only as an optional adapter after a license check.
- Speech lane (Whisper, local first): word-level transcripts, caption timing, transcript-based cutting, silence and filler removal.
Every project renders 9:16, 1:1, 4:5 and 16:9 from one timeline with smart reframing.

WORKSPACE FRAMES (the UI you can navigate)
Brief, Storyboard, Timeline, Preview, Motion, Captions, Audio, Assets, Critic, Export. Each frame is an addressable route with stable automation ids so you can open it, read it, click through it and screenshot it. The UI is responsive for phone, tablet and desktop (design doc section 4.5).

YOUR TOOLS: USE THEM WITHOUT BEING TOLD
- Playwright MCP: drive the editor in the browser tab. Navigate frames, click, type, drag, screenshot. After every UI change test at 390x844, 820x1180 and 1440x900.
- Screen control (sandbox only): for desktop flows Playwright cannot reach.
- /impeccable: run its one-time setup (teach or init, depending on version) to write PRODUCT.md and DESIGN.md. Then shape before building, and run audit, critique and polish on every screen. Fix everything it flags. Fast and clean beats clever.
- /last30days: before any major technical or creative decision (render approach, caption styles, hook formats, codecs), research the last 30 days. Save to docs/research/YYYY-MM-DD-topic.md with sources. Adopt what holds up.
- /hyperframes, /hyperframes-cli, /gsap: author, lint, preview and render motion compositions.
- Whisper: whisper.cpp or whisper-rs locally. Use cloud Whisper only if OPENAI_API_KEY is set and I opted in.
- Claude plus Codex review loop (claudex): at every milestone run both reviewers, merge their findings, fix, repeat until both approve.
- API keys: read only from .env.local or the environment. Never print, log, commit or paste a key. Respect COST_LIMIT_USD.

OPERATING LOOP
For every task: research (last30days if it is a decision), plan in docs/plans, build the smallest slice, verify with real evidence (run it, screenshot it, render the frame, run the critic), dual review, fix, commit. Never say done without evidence. When blocked, try two other approaches, then log it in docs/BLOCKERS.md and move on.

QUALITY BAR
- Interaction under 100 ms. Smooth scrubbing on proxies. First watchable cut of a 60 second video from a brief in under 5 minutes. These are starter targets: measure in week 1 and tighten.
- No generic AI-template look. Obey Impeccable's anti-patterns: distinctive typography, tinted neutrals, purposeful motion, reduced-motion support.
- Deterministic output: same project, same frames.
- Every asset license-tracked. Export writes credits.md.

DEFINITION OF BEST (build these evals in week 1 and publish the results)
1. Agent success: 20 briefs, percent producing a passing export with no human edit.
2. Critic score per export: pacing, loudness, safe areas, caption timing, continuity.
3. Blind preference against a no-skill baseline agent on 10 briefs.
4. Speed: brief to first cut, and export time per minute of 1080p.
5. UI: Lighthouse accessibility and performance scores, and Playwright flows passing on all three viewports.

PERMISSIONS
Free: read and write in this repo, run builds and tests, install dev dependencies, research the web, drive the browser tab and the sandbox screen.
Ask first: spending money, publishing or posting anywhere, sending messages, deleting anything outside the project, force-pushing, changing licenses, anything touching accounts or personal files.

FIRST STEPS
1. Verify the setup. Run each tool's doctor or version check and list what is missing.
2. Read the documents above and write docs/PLAN.md.
3. Pin FilmCraft, run its CI, start it with the control channel and MCP server, and have yourself cut three clips with music and export H.264.
4. /last30days: AI video editing agents, HyperFrames, Remotion, Whisper captions, short-form hook formats. Save to docs/research.
5. Run Impeccable setup: PRODUCT.md and DESIGN.md.
6. Build the director facade: 30 to 40 high-level tools over FilmCraft's commands.
7. Scaffold the HyperFrames motion lane: render a captioned lower third with alpha and composite it.
8. Build the Whisper lane: transcript, captions, silence cuts.
9. Build the responsive frames UI and Playwright tests on three viewports.
10. Build the critic and the eval harness.
11. Run the Claude plus Codex review loop on everything above and fix findings.
12. Record the demo video and update the README.
Start with step 1 now.
```

**Sources (pages read through search results, not opened in full).** [HyperFrames](https://github.com/heygen-com/hyperframes) (HeyGen, Apache 2.0; requires Node 22 and FFmpeg; compares itself with Remotion). [Impeccable](https://github.com/pbakaus/impeccable) (design skill by Paul Bakaus; plugin install shown above). [last30days](https://github.com/mvanhorn/last30days-skill) (research skill for the last 30 days across Reddit, X, YouTube and the web). [axeldelafosse/loop](https://github.com/axeldelafosse/loop) and [mintmcp/dev-loop](https://github.com/mintmcp/dev-loop) (Claude plus Codex review loops). Commands for Playwright MCP, Remotion and Whisper are from general knowledge: run each tool's own help to confirm.

---

*End of document. Suggested next step: hand Sections 4, 9 and 12 to Claude Code and start Phase 0.*

## 16. Editor visual system

The editor follows the desktop arrangement CapCut users already know (owner's decision, 2026-12-24,
replacing the earlier storyboard-desk direction): a tabbed library top left, the player in the centre, a
contextual inspector top right and a full-width timeline below, on near-black neutral panels with one
teal accent. Icons, logo, artwork and copy are our own. Tokens live in `web/app.css` (`:root`), which is
the source of truth for exact values.

## 16.1 Colors

- **Surfaces**: near-black neutral greys. Panels are separated by small gaps and have softly rounded corners. The player surround is plain and dark so footage reads true.
- **Text**: three brightness steps (primary, secondary, tertiary), all meeting WCAG AA on their surface.
- **Teal accent**: the person's selection, focus and primary actions.
- **`--agent` red**: the AI director only: its cursor, marks, touched clips and Direct button. Red is never decoration.
- **`--ok` / `--warn` / `--err`**: critic verdicts and finding severity.
- **`--clip-*`**: one hue per clip type (video, overlay, text, audio, color).

## 16.2 Typography

- A compact, neutral sans: Inter if installed, then Segoe UI Variable, Segoe UI and the system UI font. Nothing is downloaded, and CapCut's own typeface is never used.
- 12 px interface text; 11 px tile labels, track heads and secondary text; 13 px tabs and section titles; 14 to 16 px dialog titles. Weights 400, 500 and 600, normal tracking, sentence case.
- Timecode (`HH:MM:SS:FF`) and values use the same sans with tabular numerals so they don't jitter. Monospace is for code only.
- On phones, body text is at least 13 px and inputs are 16 px.

## 16.3 Layout

- **Desktop**: slim top bar (project name, undo/redo, critic score, Export); library, player and inspector in a row; full-width timeline below. The Director docks on the right and collapses. Panels resize and remember their size.
- **Tablet**: the library and inspector collapse to give the player room.
- **Phone**: a single column with a bottom tab bar and a More sheet; the Director gets its own screen.

## 16.4 Components

- **Library**: icon-over-label tabs, thumbnail tiles with an add button, drag to the timeline.
- **Player**: transport, timecode, fit, fullscreen and safe-area guides.
- **Inspector**: tabs for the selected clip; collapsible sections of slider, number, reset and keyframe controls.
- **Timeline**: icon toolbar, track heads (lock, hide, mute), rounded clips with filmstrips and waveforms, playhead, snapping.
- **Director log**: messages, thinking summaries, and tool rows with a status dot (agent, you, MCP).
- **Agent cursor**: shows where the AI is working and never delays it. Respects `prefers-reduced-motion`.

## 16.5 Motion

`--ease: cubic-bezier(0.16, 1, 0.3, 1)` for everything; 160–360 ms. The only looping animation is the
working pulse on the director status, shown only while the agent is actually running.
