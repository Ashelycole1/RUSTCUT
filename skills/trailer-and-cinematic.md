---
name: trailer-and-cinematic
description: Trailer structure and cinematic finishing - title cards, silence beats, speed ramps, letterbox, grain.
when_to_use: Trailers, teasers, cinematic travel films, brand films, anything that should feel like a movie.
tools: timeline_cut_to_beats, timeline_add_text, timeline_add_color, fx_apply (letterbox, film_grain, zoom), fx_apply_look, timeline_set_speed, audio_add_music
tags: trailer, cinematic, teaser, title card, letterbox, film grain, slow motion, speed ramp, epic, braam
---

# Trailer and cinematic

## Three-movement trailer
1. **World (25%)**: slow, wide, quiet. 2-4s shots. Establish place and character. Sparse music.
2. **Conflict (45%)**: the problem arrives. Shots shorten to 1-2s. Title cards punctuate ("THIS SUMMER", "ONE CHOICE").
3. **Climax (25%)**: rapid montage on the beat (0.3-0.8s shots), then **silence** for 0.5-1.5s, then one final shot or line.
4. **Title + button (5%)**: title card on black, then a last surprising shot.

## Cinematic finishing
- Letterbox: fx_apply letterbox ratio=2.39 on every picture clip (or work in a 2.39:1 project).
- Grain: film_grain 0.15-0.25. Vignette 0.25.
- Grade: teal_orange, cool_night or bleach_bypass at 0.7-0.9.
- Motion: slow push-ins (zoom 1.0→1.08) on held shots; speed 0.5x on hero moments (source must be high frame rate for smooth slow motion).
- Title cards: timeline_add_color #000000 1.5-2.5s with timeline_add_text animation=fade or blur, uppercase, tracking 4-8, size 0.05-0.07.

## Sound
Music with a build; hits on title cards; the silence beat before the end. Dialogue lines as story spine.

## Checklist
- [ ] Three movements with accelerating pace.
- [ ] At least one silence beat.
- [ ] Title cards readable (1.5s+).
- [ ] Consistent letterbox and grade.
- [ ] Final button after the title.
