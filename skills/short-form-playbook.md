---
name: short-form-playbook
description: Vertical short-form (TikTok, Reels, Shorts) - hooks, retention edits, captions, loops and CTAs.
when_to_use: Any 9:16 video under 3 minutes.
tools: project_set_settings, timeline_cut_to_beats, text_add_captions, timeline_add_text, fx_apply, transition_apply, export_render
tags: tiktok, reels, shorts, vertical, 9:16, hook, retention, loop, cta, viral, social
---

# Short-form playbook

## The first 2 seconds decide everything
Open with one of: the result, a bold claim as text, motion toward camera, a question, a sound hit. Never open on a logo, a greeting or a slow establishing shot.

## Retention editing
- **Pattern interrupt every 2-4s:** a cut, a punch-in (scale 1.1-1.2), a text pop, a sound effect, or a B-roll insert.
- **Remove every breath:** run timeline_remove_silence (threshold -35 dB, min 0.3s, keep 0.08s padding) and timeline_remove_fillers on speech.
- **Captions always:** karaoke or pop preset, caption_safe position.
- **Speed:** slightly faster speech (1.05-1.15x) often improves retention without sounding odd.
- **Music:** low under voice; cut visuals on beats when there is no voice.

## Structure (15-45s)
1. Hook (0-2s)
2. Context in one line (2-5s)
3. 3-5 beats of value, each 3-8s, each with its own visual change
4. Payoff
5. Loop or CTA: end on a frame that flows into frame one, or a single clear ask ("follow for part 2").

## Recipes
- **Talking-head tip video:** silence removal → captions karaoke → punch-in every 2nd cut → vibrant_pop look at 0.6 → music -16 dB ducked.
- **Montage to music:** timeline_cut_to_beats every_n_beats=2, transitions: none or zoom_in on drops, hook title pop at 0s.
- **Before/after:** hold before 1.5s, glitch or whip transition on the beat, hold after 2s, text "before"/"after" pop.

## Delivery
1080x1920, 30fps, H.264, -14 LUFS. Keep critical content out of bottom 25%, top 12% and right 12%.

## Checklist
- [ ] Hook in 2s; no logo opening.
- [ ] Visual change every 2-4s.
- [ ] Silences and fillers removed.
- [ ] Captions on, safe positioned.
- [ ] Loop or CTA ending.
