# Product

<!-- impeccable:product-schema 1 -->

> Written from DESIGN.md (the product design document) without an interview: the owner asked for an autonomous build. Facts marked *(inferred)* come from that brief, not a confirmed answer.

## Platform

web

## Stack

delegated: plain HTML, CSS and JavaScript with no build step, embedded in and served by the Rust `cm-server` binary (no Node toolchain, offline-friendly, a small bundle for slow phones).

## Users

- **Primary: AI agents** (the in-app Claude director, Claude Code over MCP, any MCP client). They operate the editor through tools and through `ui_*` commands that move a visible cursor, switch frames, click, type and drag.
- **Secondary: creators** who describe an edit in words, watch the agent work live, approve or reject its choices, and make fine adjustments. On a phone they brief, preview and approve; on a desktop they fine-edit.
- **Tertiary: developers** extending effects, skills and asset providers.

## Product Purpose

"Describe the video. The agent edits it like a director." Cinemind turns a brief into a finished, licensed, loudness-correct video through a loop of brief, gather, analyze, plan, assemble, review, refine and deliver. Success is a cut that passes the critic and that the creator would publish.

## Positioning

The agent *sees and measures* its own edit (frames, contact sheets, a critic with numeric findings) and fixes it before delivery, where other AI video tools generate once. The human watches the same screen the agent drives, so AI work is visible, interruptible and undoable rather than a black box.

## Operating Context

- A local server (`cinemind serve`) with the editor open in a browser tab; the agent may be the in-app director or an external agent over MCP.
- Projects are folders on disk: a `*.cinemind.json` timeline, media, proxies, renders and a license ledger.
- Work is organized into frames: Brief, Storyboard, Timeline, Preview, Motion, Captions, Audio, Assets, Critic, Export, Agent.
- Output targets are social platforms (TikTok, Reels, Shorts, YouTube, LinkedIn, X) and trailers, in 9:16, 1:1, 4:5, 16:9 and 2.39:1.

## Capabilities and Constraints

- Every UI action is an engine command (one command layer); undo and redo work everywhere.
- Every interactive element carries a stable `data-cm` automation id so agents can target it.
- Phone under 600 px, tablet 600 to 1024 px, desktop over 1024 px; touch targets of at least 44 px; no hover-only controls *(from DESIGN.md 4.5)*.
- Clean-room: no CapCut code, assets, icons, logo, presets, font files or text. The layout, general look and typography may follow CapCut's familiar desktop editor (owner's decision, 2026-12-24).
- Preview comes from server-rendered frames and proxies; full resolution renders only at export.

## Brand Commitments

- Name: RustCut (formerly Cinemind). Tagline: "Describe the video. The agent edits it like a director."
- Familiar editor layout modeled on CapCut's desktop arrangement; original name, logo, icons and copy.

## Evidence on Hand

- A zero-config demo (`cinemind demo`) that generates footage and music, edits, critiques and exports a 16 s vertical video. Its media is synthetic and labeled as such.
- No customers, testimonials, benchmarks or pricing exist. Do not invent any.

## Product Principles

1. The agent's work is always visible: what it is doing, where, and why.
2. Measured quality over claimed quality: the critic's numbers are shown, not hidden.
3. One command layer: the human and the agent press the same buttons.
4. Reversible by default: every change can be undone or reverted to a saved version.

## Accessibility & Inclusion

Scalable text, strong contrast, screen-reader labels (the `data-cm` ids double as stable hooks), a reduced-motion option *(from DESIGN.md 4.5)*.
