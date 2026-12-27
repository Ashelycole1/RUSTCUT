# Contributing to RustCut

Thanks for helping. There are three ways in, from no code to deep Rust.

## 1. Write a skill pack (no Rust)

Skills are the director's craft knowledge: Markdown playbooks in `skills/` that the agent reads
before it plans an edit. A good skill pack teaches a format: wedding highlights, cooking reels,
football recaps, podcast clips, anime edits, real-estate tours, local storytelling forms.

Copy the shape of an existing one (`skills/short-form-playbook.md` is a good model):

```markdown
---
name: cooking-reel
description: One line the agent uses to decide whether this skill applies.
when_to_use: Any vertical recipe or food video under 90 seconds.
tools: analyze_beats, timeline_cut_to_beats, text_add_captions, export_render
tags: food, recipe, cooking, vertical, 9:16, reels
---

# Cooking reel

## Principles
Why the format works and what the viewer wants.

## Procedure
Numbered steps, phrased as tool calls where possible
(`analyze_beats`, `timeline_cut_to_beats`, `text_add_captions`...).

## Recipes
Concrete numbers: shot lengths, transition choices, caption presets, loudness targets.

## Checklist
What the critic or a human should verify before export.
```

Test it: `rustcut call skills_recommend '{"brief":"a 30s cooking reel"}'` should pick it up.
Write the guidance yourself. Never paste text from courses, books or another product's help pages.

To keep a guide to yourself, put it in `~/.rustcut/skills` instead: a `.md` file, or a folder with a
`SKILL.md` as Claude Code uses. RustCut reads that folder each time, and nothing in it is published.
Use it for guides whose licence lets you use them but not pass them on.

## 2. Improve the editor UI (HTML/CSS/JS)

`web/` is plain HTML, CSS and JavaScript with no build step. Run it with live reload of files:

```sh
RUSTCUT_WEB_DIR=web rustcut serve --project rustcut-demo/project
```

Rules:

- Every interactive element gets a stable `data-cm` id. Agents target those ids, so don't rename one without a reason.
- Marker red (`--agent`) means "the AI did this". Never use it for anything else. The human's selection is teal.
- Check phone (390 px), tablet (900 px) and desktop (1440 px) before opening a PR.
- Edits go through `POST /api/tools/<name>`, never around it. That keeps undo, the activity log and the critic consistent.

## 3. Engine work (Rust)

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The order for a new capability is: an engine function, then a director tool in
`crates/cm-director/src/tools.rs` (schema plus an agent-facing description), then a skill if it
carries craft knowledge, then UI. Edits are invertible `Operation`s in `cm-core`, and time is always
`Rational`, never `f64` seconds in the model. Render changes come with a test that renders real
frames (`crates/cm-media/tests`).

FFmpeg must be on your PATH (a full build with libass, loudnorm and xfade). `rustcut doctor` tells
you what's missing.

## Ground rules

- **Clean room.** Don't reference, copy or reconstruct code, assets, presets, UI, fonts or text from
  any other editor. Describe features in your own words from what they do.
- **No new dependency** without checking its license (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 are fine).
- **No media over 5 MB** and no downloaded third-party assets in the repo. Generated test media is fine.
- **Keys never touch git.** They come from env, `.env.local` or `~/.rustcut/config.json` only.
- **Commits**: small and conventional, e.g. `feat(critic): flag captions under 0.6 s`.

## Good first issues

Look for the `good first issue` and `skill pack` labels. If you want to build something bigger,
open an issue first so we can agree on the shape.
