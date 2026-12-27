---
name: graphics-inside-the-room
description: Words and graphics that seem to have been in the shot - behind the speaker, on the wall, on a screen in the room.
when_to_use: Real footage of a person or a place should look filmed and finished, not covered in stickers.
tools: assets_import, timeline_add_clip, timeline_add_text, timeline_update_clip, fx_set_keyframes, fx_apply, fx_color_grade, review_render_frame, review_contact_sheet
tags: composite, behind, depth, tracking, tracked, projector, screen, wall, realistic, cinematic, vfx, masking, matte, 3d text, environment
---

# Graphics inside the room

What separates "edited" from "filmed" is whether the graphic obeys the room: its light, its angle and what stands in front of it.

## Principles
- **Keep the real background, bright and sharp.** Don't cut the person out onto a plain one, and don't blur the room to hide a join.
- **Use a surface that is already there.** A projector screen, a whiteboard, a laptop or a blank wall.
- **The person passes in front.** A head covering a corner of the word sells the depth more than any shadow.
- **Match the light.** Pure white on a dim wall floats. Bring the graphic to the brightness of white things in that shot.

## Procedure
1. Choose a shot where the camera is still or moves slowly, and the surface is clear.
2. review_render_frame, and note the four corners of the surface.
3. Draw the graphic already in that shape. RustCut places, scales and rotates; it does not bend a picture to four corners, so do that in the tool that draws it.
4. If the camera moves, note the corners every 10-15 frames and follow them when drawing, or fx_set_keyframes when it only slides or zooms.
5. For words behind the person, make three layers: the shot, the words, then the person alone with a transparent background, made with any background remover. All three start on the same frame.
6. Match the graphic with fx_color_grade, and add a trace of blur or grain with fx_apply if the footage has it.
7. Check hair, hands and glasses at full size, on five frames across the shot.

## Recipes
- **Big word behind the head:** 40-60 % of the frame's height, two thirds of every letter still visible.
- **Screen in the shot too small to read:** show the graphic there for a second, then cut to it full frame.
- **Shadow:** soft, 10-20 % dark, falling the same way as the room's other shadows.
- **A shaky shot:** don't track it. Cut to a still photo of the place, or use captions.

## Checklist
- [ ] The face is the clearest and best lit thing in the shot.
- [ ] The graphic does not slide against the wall. Watch one corner for the whole shot.
- [ ] No halo round the hair, and no missing fingers.
- [ ] Footage stays at the size it was filmed.
