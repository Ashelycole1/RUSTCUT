# Cinemind: rules for agents working on this repo

## Mission

An AI-native video editor in Rust. The agent is the primary user: it edits through
director-level tools and can see and drive the editor screen. Product truth lives in
`PRODUCT.md`; the full design document is `DESIGN.md`.

## Map

| Crate | What it owns |
| --- | --- |
| `cm-core` | Rational time, the project model, invertible `Operation`s, history, edit algorithms |
| `cm-media` | FFmpeg discovery, probe, the timeline-to-filtergraph renderer, ASS text, looks |
| `cm-analysis` | Silence, scenes, loudness, beats (own FFT), transcription (whisper) |
| `cm-critic` | Measured review of a project or render, with fixes phrased as tool calls |
| `cm-skills` | Editing playbooks in `skills/*.md`, embedded and recommendable |
| `cm-assets` | Free stock providers and the license ledger |
| `cm-director` | The tool registry (one surface for every client), studio state, event bus, UI bridge, the in-app agent |
| `cm-server` | Std-only HTTP + SSE for the editor, `/api/frame`, settings, agent control, MCP over stdio |
| `cm-cli` | The `cinemind` binary |
| `web/` | The editor UI: plain HTML/CSS/JS, embedded into the server, no build step |

## Hard rules

- Clean-room only. Never copy or reconstruct CapCut's (or any other editor's) code, assets, icons, logo, presets, font files or text.
- The UI deliberately follows CapCut's familiar desktop layout, general look and compact typography (owner's decision, 2026-12-24). Build it with our own icons, artwork, copy and a locally available font stack.
- Time is always `Rational` in the model; never f64 seconds in `cm-core`.
- Every edit goes through an invertible `Operation` (undo must work for humans and agents alike).
- New capability = engine function, then a director tool in `cm-director/src/tools.rs` (agent-facing description and schema), then a skill if it carries craft knowledge, then UI.
- Every interactive element in `web/` carries a stable `data-cm` id; agents target those ids.
- Marker red (`--agent`) belongs to the agent only. The human's selection and primary actions use the teal accent.
- API keys: read from env, `.env.local` or `~/.cinemind/config.json` only. Never print, log or commit them.
- Never commit media over 5 MB or downloaded third-party assets. Every import is recorded in the license ledger.
- No new dependency without checking its license. Builds must work `--offline` from the lockfile.
- Commits: small, conventional (`feat(scope): …`), authored by the repo owner only. No co-author trailers.

## Workflow

1. Read the relevant part of `DESIGN.md` and the crate you are changing.
2. Write the test first for core logic (proptest for operations, rendered frames for media).
3. Implement the smallest slice that passes.
4. `cargo fmt`, `cargo clippy --offline -- -D warnings`, `cargo test --offline`.
5. For UI changes, run `cinemind serve` and look at phone (390 px), tablet (900 px) and desktop (1440 px).

## Definition of done

Tests pass, the tool (if any) has a schema, an agent-facing description and an example, the
critic can see the effect, and a person can find it in the editor.
