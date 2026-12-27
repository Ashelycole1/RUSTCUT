---
name: torn-paper-words
description: Key words as crumpled, torn scraps of vintage paper that unfold on the word and drop away.
when_to_use: The user wants captions with character (collage, vintage, handmade) and a subtitle bar would be too plain.
tools: analyze_transcribe, assets_import, timeline_add_clip, timeline_update_clip, audio_add_sfx, audio_set_gain, assets_set_license, review_render_frame, review_contact_sheet
tags: paper, torn, collage, vintage, scrapbook, handmade, crumpled, newspaper, kinetic
---

# Torn paper words

Each phrase is a small collage: three to five scraps, each one arriving as its word is said. RustCut has no paper preset, so the scraps are made as an overlay with a transparent background and laid on the timeline like any other clip.

## Principles
- **Scattered, never a strip.** Different sizes, tilts and heights. If the scraps line up, it is a subtitle bar again.
- **Real paper.** Creases, shading, torn fibres at the edge, a soft shadow. Flat cut-outs look like stickers.
- **One loud scrap.** The key word is the biggest and the only one in the accent colour. The others stay cream, grey and brown.
- **It crumples, it doesn't fade.** In: a ball that opens into the word. Out: it scrunches up and falls out of the frame.

## Procedure
1. analyze_transcribe. Choose 3-5 words a phrase, and check them against what is really said.
2. Lay out each phrase on a canvas of the final size, clear of the face and of the app's own buttons.
3. Time each scrap to open 2-3 frames before its word, over 6-9 frames.
4. Render with transparency: ProRes 4444 in a .mov, or a PNG sequence. H.264 has no transparency and gives a black box.
5. assets_import it, then timeline_add_clip on a track above the picture, at 0.
6. Add a paper sound to the big scraps only, about 15 dB under the voice. Record where it came from with assets_set_license.
7. review_render_frame on the middle of a phrase, and on the frames where one phrase replaces the next.

## Recipes
- **Tilt:** 3-8 degrees, alternating but not regular.
- **Size:** small words at 40-50 % of the key word's height.
- **Letters:** mix a typewriter face with a heavy slab, using fonts you may use.
- **Overlap:** scraps may touch and cover a corner, never a letter.
- **Vertical video:** the words get the lower third of their own, between the picture and the app's buttons.

## Checklist
- [ ] The phrase reads in the right order at a glance.
- [ ] Old scraps fall all the way out: no straight cut where the overlay's canvas ends.
- [ ] The overlay is at least as long as the last phrase.
- [ ] With the sound off, the key words alone tell the story.
