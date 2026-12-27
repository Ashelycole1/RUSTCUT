# Capability map

What a modern short-form video editor is expected to do, described in our own words by the job it
does, and where RustCut stands. This is a clean-room document: it lists capabilities, not any
product's menus, names, presets or assets.

**Legend:** ✅ works today · 🟡 partial · ⏳ planned

## Timeline

| Capability | Status | How |
| --- | --- | --- |
| Video, overlay, text and audio tracks | ✅ | `timeline_add_track`, `timeline_add_clip` |
| Split, trim, move, delete with ripple | ✅ | `timeline_split`, `timeline_trim`, `timeline_move`, `timeline_delete` |
| Roll, slip and slide edits | ✅ | `timeline_roll`, `timeline_slip`, `timeline_slide` |
| Constant speed change, reverse | ✅ | `timeline_set_speed`, `timeline_update_clip {reverse}` |
| Speed ramps (curves) | ⏳ | |
| Freeze frame | ⏳ | |
| Close gaps, cut ranges across all tracks | ✅ | `timeline_close_gaps`, `timeline_remove_ranges` |
| Markers | ✅ | `timeline_add_marker` |
| Versions and diffs of an edit | ✅ | `project_save_version`, `project_diff_versions` |
| Undo and redo for every edit | ✅ | Invertible operations in `cm-core` |
| Nested sequences, multicam | ⏳ | |

## Picture

| Capability | Status | How |
| --- | --- | --- |
| Position, scale, rotation, crop, flip, opacity | ✅ | `timeline_update_clip {transform}` |
| Fill, fit, blurred-background fit for other aspects | ✅ | `fit: fill / fit / blur_fill / stretch` |
| Keyframed properties with easing | ✅ | `fx_set_keyframes` |
| Slow push-in and punch-out | ✅ | `fx_apply {type: zoom}` |
| Blur, sharpen, vignette, film grain, letterbox | ✅ | `fx_apply` |
| Camera shake, glitch | ✅ | `fx_apply` |
| Green-screen keying | ✅ | `fx_apply {type: chroma_key}` |
| Masks, blend modes | ⏳ | |
| Motion tracking, stabilization | ⏳ | |
| Auto-reframe to keep the subject in frame | 🟡 | `analyze_reframe` sets a focus point per clip |

## Transitions

| Capability | Status | How |
| --- | --- | --- |
| Dissolve, dips to black and white | ✅ | `transition_apply` |
| Wipes, slides, zoom, circle, radial | ✅ | 17 kinds; `fx_list` explains when to use each |
| Whip pans, glitch, pixelate, squeeze, blur | ✅ | |
| J and L cuts | ⏳ | Audio offset helpers |
| Punch-in on a spoken word | ✅ | `fx_punch_in` |
| Split screen with the speaker | ✅ | `timeline_split_screen` |
| Hiding jump cuts (B-roll or tighter framing) | ✅ | `timeline_hide_jump_cuts` |

## Color

| Capability | Status | How |
| --- | --- | --- |
| Exposure, contrast, saturation, temperature, tint | ✅ | `fx_color_grade` |
| Built-in looks | ✅ | 12 original looks, `fx_apply_look` |
| `.cube` LUTs | ✅ | `fx_apply {type: lut}` |
| Curves, HSL secondaries, scopes | ⏳ | |
| HDR and log camera profiles | ⏳ | |

## Text and captions

| Capability | Status | How |
| --- | --- | --- |
| Titles with entrance animations | ✅ | `timeline_add_text` (fade, pop, slide up, typewriter, blur) |
| Speech-to-text with word timings | ✅ | `analyze_transcribe` (local Whisper) |
| Word-timed animated captions | ✅ | `text_add_captions` (karaoke, pop, phrase, boxed, keyword, layered, typewriter, flip, burst) |
| Caption editing | ✅ | `text_set_words`, Captions frame |
| Safe-area aware placement | ✅ | Critic flags text outside platform safe zones |
| Editing by transcript (delete words to cut) | 🟡 | `timeline_remove_fillers`, `timeline_remove_ranges` |
| Template library | ⏳ | |

## Audio

| Capability | Status | How |
| --- | --- | --- |
| Track and clip gain, mute, fades | ✅ | `audio_set_gain`, `timeline_set_track`, `timeline_update_clip` |
| Music bed with fades | ✅ | `audio_add_music` |
| Sound effects on a word or over the whole edit | ✅ | `audio_get_sounds` (34 CC0 recordings), `audio_add_sfx` |
| Automatic ducking under speech | ✅ | `audio_duck` (sidechain compression) |
| Loudness normalization to a delivery target | ✅ | `audio_normalize`; export runs two-pass loudnorm |
| Silence removal | ✅ | `timeline_remove_silence` |
| Beat detection and cutting to the beat | ✅ | `analyze_beats` (own FFT), `timeline_cut_to_beats` |
| Noise reduction, EQ, voice effects | ⏳ | |
| Stem separation | ⏳ | |

## Media and assets

| Capability | Status | How |
| --- | --- | --- |
| Import files and folders, probe, thumbnails | ✅ | `assets_import` |
| Scene detection in long clips | ✅ | `analyze_scenes` |
| Free stock video, images, music and sound effects | ✅ | `assets_search` / `assets_fetch` (Pexels, Pixabay, Openverse, Freesound) |
| License ledger and credits file | ✅ | Every import recorded; `export_credits` |
| Generated media (AI images or video) | ⏳ | |

## Review and export

| Capability | Status | How |
| --- | --- | --- |
| Look at any frame, contact sheet, draft preview | ✅ | `review_render_frame`, `review_contact_sheet`, `review_render_preview` |
| Automated critique with fixes | ✅ | `review_run_critic` |
| H.264, H.265, AV1, VP9, ProRes and GIF export | ✅ | `export_render {codec, quality}` |
| Every aspect ratio in one pass | ✅ | `export_render {all_aspects: true}` (9:16, 1:1, 4:5, 16:9) |
| Platform presets | ✅ | `export_presets` |
| Hardware encoders | ⏳ | |
| OpenTimelineIO, FCPXML, EDL interchange | ⏳ | |

## Where RustCut goes further

These are things a person-first editor doesn't need, but an agent-first one does:

- **One tool surface** for the CLI, HTTP, MCP and the in-app agent, with every tool described for a model.
- **Screen control scoped to the editor**: `ui_snapshot` returns every control with a stable id and box; `ui_click`, `ui_type`, `ui_drag`, `ui_seek`, `ui_point` and `ui_say` act visibly, with a marker the person can follow.
- **A critic that measures** (LUFS, true peak, black frames, shot lengths, caption timing, safe areas, licenses) and phrases each fix as a tool call.
- **Craft skills** the agent reads before planning, which anyone can extend in Markdown.
- **A written plan** before assembly (`project_write_plan`), so the edit's intent can be read and reviewed.
