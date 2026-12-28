---
name: talking-head-reel
description: Short vertical videos of one person talking - what happens on which spoken word, layouts, sounds and pace.
when_to_use: A person talks to the camera (or a podcast clip) and it should become a reel, short or TikTok.
tools: analyze_transcribe, analyze_reframe, timeline_remove_silence, timeline_hide_jump_cuts, text_add_captions, fx_punch_in, timeline_split_screen, audio_get_sounds, audio_add_sfx, review_contact_sheet, review_run_critic
tags: talking head, reel, short, tiktok, podcast, creator, punch in, split screen, b-roll, jump cut, hook, captions, sound effects
---

# Talking-head reel

The words lead. Every zoom, card, caption and sound is there because of a word that is being said, and lands on it. If you can't name the word, leave the effect out.

## Order of work
1. **Listen:** analyze_transcribe, and read all of it. Write down the hook, the claims, the numbers, the things that can be shown, and the ask at the end.
2. **Cut:** open on the strongest line, not on a greeting. timeline_remove_silence, then timeline_remove_fillers.
3. **Frame:** analyze_reframe, so every zoom goes towards the face.
4. **Hide the cuts:** timeline_hide_jump_cuts, with B-roll in cover_asset_ids if there is any, without if not.
5. **Mark the words:** go through the table below, line by line.
6. **Caption:** text_add_captions preset=keyword. Put `*stars*` round the key word with text_set_words where the automatic choice is wrong.
7. **Sound last:** audio_get_sounds once, then audio_add_sfx auto=true. Listen, and take out what doesn't help.
8. **Look:** review_contact_sheet, then review_run_critic.

A zoom needs a reason too: at most one punch-in every 6-10 seconds, on a word that matters. Zooms at even steps (every 4 seconds) look like a machine made them.

## What to do when they say...
| They say | Do | Sound |
| --- | --- | --- |
| The hook, the big claim | fx_punch_in zoom 1.2-1.25, a short title | impact |
| A product, site, app, document, person | timeline_split_screen with a picture of it, 3-5 s | whoosh |
| A number or a price | It is the key word of the caption; a title if it is the point | pop, or cash for money |
| "First", "second", "third" | A numbered title for each, same place, same style | pop |
| "But", "here's the problem" | Punch-in with rise 0 (instant), music down | swish |
| "Watch this", "the result" | Half a second of quiet, then the reveal | riser ending on it |
| A photo or screenshot | Overlay with a quick entrance | shutter |
| Something typed or searched | typewriter title or captions | typing |
| "Follow", "comment", "link" | A call-to-action title in the last 3 s | ding |

## Layouts
- **Full frame:** the speaker alone. For the hook, for feeling, for the ask. Go back to it between other things.
- **Split:** what is being talked about on top, the speaker below. Never longer than the thing needs to be read.
- **Statement:** a colour card with 2-5 words. One or two in a video, for the line people should remember.

Change the layout when the subject changes, not on a timer.

## Room for the app's own buttons
TikTok, Reels and Shorts draw over the video. In a 9:16 frame keep words, cards and faces:
- below the top 13 % (tabs and search),
- above the bottom 21 % (name, description, sound); captions sit at y 0.70-0.75,
- left of x 0.86 from the middle of the frame down (like, comment, share).

A background may fill the frame. Turn on the safe area guides, and look at every card at its largest.

## Loudness
The talking is the level. A recording made apart from it (a hook, an outro) is brought to the same loudness, and a sound effect sits 10-15 dB under the words. Check the first three seconds and the last three: that is where effects pile up.

## Pace
- Something changes every 2-5 seconds: a cut, a zoom, a layout, a title. Quicker in the first 5.
- 3-5 punch-ins a minute. More and none of them mean anything.
- One effect at a time. A zoom, a new card and a title on the same word is noise.
- Two or three kinds of sound in the whole video, used the same way each time.
- After a busy part, one quiet full-frame line.

## Caption presets
- **keyword:** the default here. Calm, and the coloured word carries the sentence.
- **layered:** a small lead-in, then the key word big in serif italic. For statements, a few lines at most.
- **flip**, **burst:** loud, for a hook or a punchline.
- **typewriter:** for tech, prompts, quotes.

## Never
- Anything over the eyes or mouth.
- An effect during the last word of a sentence: let it land.
- A second highlight colour.
- Someone else's reel as B-roll. Study it with following-a-reference; show your own pictures.

## Check
- [ ] With the sound off, the first 2 seconds still say what it is about.
- [ ] Every punch-in is on a stressed word.
- [ ] No cut jumps.
- [ ] The voice is louder than every effect.
- [ ] -14 LUFS (audio_normalize).
