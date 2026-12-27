---
name: words-that-move
description: Kinetic words - rotating words, dropping letters, sliding digits, words that land on the voice - and when each one earns its place.
when_to_use: A hook, a list of alternatives or a punchline should be carried by the words themselves, and ordinary captions are too plain.
tools: analyze_transcribe, timeline_add_text, text_add_captions, text_set_words, text_style_captions, fx_set_keyframes, assets_import, timeline_add_clip, audio_add_sfx, review_contact_sheet
tags: kinetic, typography, rotating, words, spinning, flip, letters, text animation, word swap, slot, drum, hook, title, counter, curve
---

# Words that move

Movement tells the viewer which word matters. If all of them move, none does.

## Principles
- **The movement means something.** Rotate for alternatives, drop for weight, count for growth, shake for trouble, scatter for loss.
- **On the voice.** The word is readable by the time it has been said. Start 2-3 frames early.
- **Readable for most of its life.** Move for a third of the time at most, and hold still for the rest.
- **One trick a scene, two or three a video.**

## Procedure
1. analyze_transcribe and pick the lines that carry the story. Leave the rest to captions.
2. Try the built-in styles first: text_add_captions with flip, burst, typewriter, keyword or layered, and timeline_add_text with pop, slide_up or typewriter.
3. For a movement of one title, use fx_set_keyframes on x, y, scale or rotation.
4. For letters that move one by one, or a word turning in place, draw it with code (motion-graphics-with-code) and import it with transparency.
5. review_contact_sheet over the line: the sentence should be readable from the stills alone.

## Recipes
- **Rotating word** ("Learn AI / GitHub / Cloud"): the lead stays still. The last word is a drum, each side turned 90 degrees from the one before. Turn in 9 frames, hold 25 or more, and let the longest word set the width so nothing jumps.
- **Dropping letters:** 2 frames between letters, each falling 60-90 pixels while it fades in. No bounce for a serious subject.
- **Sliding digits:** see the counter in motion-graphics-with-code. Follow the last digit with a single quiet click.
- **Swap for a correction:** strike the wrong word through, then slide the right one up in its place.
- **Around the person:** set a short phrase on a curve beside the head and shoulders, level enough to read. Never across the face.
- **Spinning in:** fx_set_keyframes rotation from -8 to 0 over 8 frames. A full spin cannot be read, so keep it for a logo.

## Checklist
- [ ] Every word on screen matches what is said, at that moment.
- [ ] Each word holds still for at least half a second.
- [ ] One accent colour, always on the word that matters.
- [ ] It still makes sense with the sound off.
