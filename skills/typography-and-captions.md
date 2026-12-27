---
name: typography-and-captions
description: Readable titles and captions - size, timing, safe areas, emphasis and caption styles.
when_to_use: Adding any on-screen text or captions; when the critic flags text or caption issues.
tools: timeline_add_text, text_add_captions, text_style_captions, review_render_frame
tags: text, title, captions, subtitles, font, safe area, karaoke, typography, readability, lower third
---

# Typography and captions

## Readability rules
- **Size:** titles 5-9% of frame height; captions 4.5-6%; lower-thirds 3.5-4.5%. Under 3% is unreadable on a phone.
- **Contrast:** white with a 2-4 px dark outline, or a solid box behind text on busy footage.
- **Reading time:** 0.6s + 0.3s per word minimum. Captions under ~20 characters per second.
- **Lines:** max 2 lines, max ~22 characters per line in vertical video, ~42 in landscape.
- **Safe areas:** vertical feeds cover the bottom ~25% and right edge with buttons; use position=caption_safe (placed for you). Keep titles inside 8% margins.

## Caption presets
| Preset | Use |
| --- | --- |
| karaoke | Default for social talking heads: page of words, active word highlighted. |
| pop | One word at a time with a pop. High energy, fast speech, hooks. |
| phrase | Calm, documentary, accessibility-first. |
| bold_box | Text in a solid box; best over busy or bright footage. |
| keyword | Words appear as they are said, one key word per line coloured. The calm creator look. |
| layered | Small lead-in, key word big in serif italic. Statements only. |
| typewriter | Typed in time with the voice. Tech, prompts, quotes. |
| flip | Each word flips in. Hooks. |
| burst | The line flies apart as it ends. Punchlines. |

The key word is picked for you (a number, else the longest word that says something). To choose it, write it as `*word*` with text_set_words; the stars are not shown.

## Emphasis
- Uppercase + highlight color on the key word. One highlight color per video.
- Do not animate everything: animation is emphasis, and emphasis on every word is noise.

## Title animations
- **pop**: hooks, numbers, punchlines. **slide_up**: lists and lower thirds. **fade**: elegant, cinematic. **typewriter**: tech, quotes. **blur**: dreamy.

## Procedure
1. Transcribe (analyze_transcribe), then text_add_captions preset=karaoke.
2. Add a hook title at 0s if the first spoken words are not the hook.
3. Render frames at 3 caption moments (review_render_frame) and check overlap with faces.
4. If captions cover a face, set position custom y=0.75 (vertical) or switch to bold_box.

## Checklist
- [ ] Every text element >= 4% frame height.
- [ ] All text inside safe areas.
- [ ] Reading time respected.
- [ ] One highlight color, consistent font.
