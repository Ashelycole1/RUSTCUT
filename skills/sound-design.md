---
name: sound-design
description: Dialogue first, then music, then effects - levels, ducking, loudness targets and clean edits.
when_to_use: Any piece with sound; when the critic flags loudness, peaks, or no audio bed.
tools: audio_add_music, audio_get_sounds, audio_add_sfx, audio_set_gain, audio_duck, audio_normalize, fx_apply (audio_eq, denoise), analyze_loudness, review_run_critic
tags: audio, mix, dialogue, music, ducking, loudness, lufs, sfx, foley, riser, whoosh, room tone
---

# Sound design

## Hierarchy
1. **Dialogue** is king: intelligible at all times. Clean it with fx_apply audio_eq preset=voice_clarity and denoise 0.3-0.5 when there is hiss.
2. **Music** carries emotion and pace. It sits under speech: about -18 to -22 dB below dialogue while someone talks. audio_duck does this automatically (sidechain).
3. **Effects** sell edits: whooshes on fast transitions, hits on title slams, risers into drops, room tone to hide audio cuts.

## Levels
- Mix target (export): -14 LUFS integrated for social, -16 for podcasts/trailers online, -23 for broadcast. True peak under -1 dBTP.
- Music bed alone (no speech): -16 to -20 LUFS feel; lower if there is voice.
- Every audio edit gets a short fade (the engine adds 8 ms automatically); use 0.5-2s fades for music in and out.

## Procedure
1. Place dialogue/voice first; set track role=dialogue.
2. Add music (audio_add_music), role=music, gain -8 to -12 dB as a starting point.
3. Keep ducking on (default) so music dips under speech.
4. Cut music on phrase boundaries: end with a downbeat or a ringing out, never mid-note. Use analyze_beats downbeats.
5. Effects: audio_get_sounds once (real recordings, free to use), then audio_add_sfx with on_word or at. auto=true does a first pass over the whole edit.
6. Render, then analyze_loudness / review_run_critic; adjust.

## Which sound
| Moment | Sound |
| --- | --- |
| Hook, title slam, big claim | impact |
| Just before a reveal | riser (it ends on the cue) |
| Scene change, card sliding in | whoosh |
| Punch-in, quick swipe | swish |
| Word, label or sticker appearing | pop |
| Cursor pressing something | click |
| Text being typed | typing |
| Photo, screenshot, freeze frame | shutter |
| Call to action, a tick | ding |
| A win | sparkle |
| Message or comment | notification |
| Price, sale | cash |

Choose two or three kinds and keep to them. A sound for every movement tires people; the auto pass leaves at least 0.6 s between sounds, 8 s between two swishes or two pops, and keeps to one recording of each kind. The loudest moment lands on the cue by itself, so give the time of the event, not an earlier one.

## Recipes
- **Music-only montage:** music gain -3 dB, no ducking needed, fade_in 0.3, fade_out 1.5.
- **Talking head + music:** music gain -14 dB, ducking on, voice_clarity EQ on speech.
- **Silence as an effect:** drop all audio for 0.5-1s before a reveal. Silence is the loudest sound.

## Checklist
- [ ] Speech always intelligible.
- [ ] Music ducks under speech.
- [ ] No hard music stops (fade or end on phrase).
- [ ] Loudness within 1 LU of target; true peak below -1 dBTP.
- [ ] No clicks at audio cuts.
