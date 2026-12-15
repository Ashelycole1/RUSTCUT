---
name: music-sync
description: Cutting to music - beat grids, downbeats, drops, cut density and when to cut off the beat.
when_to_use: Montages, music videos, hype edits, any edit with a music bed and no dialogue.
tools: analyze_beats, timeline_cut_to_beats, audio_add_music, transition_apply, fx_apply
tags: music, beat, bpm, sync, drop, downbeat, montage, rhythm, hype
---

# Music sync

## Principles
- **Cut on downbeats for structure, on beats for energy, off-beat for tension.** Cutting on every beat at 120+ BPM is exhausting; use every 2 or 4 beats and save every-beat cuts for the drop.
- **Phrases are 4 or 8 bars.** Change scene or energy on phrase boundaries (downbeats that start a phrase).
- **The drop is the payoff.** Hold back your best shots until the drop; precede it with a build (faster cuts, zoom in) and a tiny gap of silence or a flash.
- **Motion matches tempo.** Slow BPM wants slow camera moves; fast BPM wants fast moves or static punchy shots.

## Procedure
1. audio_add_music, then analyze_beats on the music asset: read bpm, downbeats, drops, energy.
2. Choose cut density per section: intro every 4 beats, verse every 2, drop every 1.
3. timeline_cut_to_beats with the shot list, every_n_beats per section (call once per section with start/end).
4. Put a transition (zoom_in, glitch or whip) only on the drop or section changes.
5. End on the last downbeat of a phrase with the music fading 1-2s.

## Recipes
- **Hype reel 128 BPM:** every_n_beats=2, drops every_n_beats=1, glitch transition at drop, vibrant_pop look.
- **Emotional montage 70-90 BPM:** every_n_beats=4 (≈3s), dissolve 0.4s only at phrase changes, warm_film look.

## Checklist
- [ ] Cuts land within a frame of the beat grid.
- [ ] Best shots at the drop.
- [ ] Ending on a phrase boundary with a fade.
