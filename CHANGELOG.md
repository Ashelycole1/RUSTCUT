# Changelog

## Unreleased: 0.1.0

### New

- The in-app director runs on any provider: Anthropic, OpenAI, OpenRouter, Gemini, Groq, DeepSeek, Mistral, xAI, local Ollama or any OpenAI-compatible server.
- `cinemind app`: the editor as a desktop app window; `--install` adds shortcuts.
- Timeline clips show their own first frame.

### Fixed

- The preview no longer grows over the timeline for landscape projects.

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
- **Director**: 82 tools shared by the CLI, HTTP, MCP and the built-in Claude agent; 14 craft skills.
- **Editor**: eleven frames for phone, tablet and desktop; timeline drag, trim and split; frame-accurate monitor; screen control for agents with a visible marker.
- **CLI**: `serve`, `mcp`, `agent`, `demo`, `init`, `inspect`, `frame`, `render`, `tools`, `call`, `key`, `doctor`, `setup whisper`.
