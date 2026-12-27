---
name: motion-graphics-with-code
description: Animated graphics written as code (Remotion or any web animation), rendered with a transparent background and laid over the edit.
when_to_use: The idea needs a graphic RustCut has no preset for - a counter, a map, a form filling in, a page turning - and Node.js is available.
tools: analyze_transcribe, assets_import, assets_set_license, timeline_add_clip, timeline_update_clip, fx_set_keyframes, audio_add_sfx, review_render_frame, review_contact_sheet
tags: remotion, react, motion graphics, code, animation, overlay, transparent, alpha, after effects, svg, html, infographic, counter, diagram
---

# Motion graphics with code

RustCut cuts, grades, captions and mixes. Code draws what no preset can. Make the graphic as a clip with a transparent background, then edit it like any other clip.

## Principles
- **Raw footage in RustCut, graphics in code.** Don't push the footage through the graphics tool: every extra render softens it.
- **Time comes from the voice.** Take word times from analyze_transcribe and start each movement 2-3 frames before its word.
- **Every frame is worked out from its number.** No timers and no unseeded random numbers, or frames flicker when they render out of order.
- **One idea on screen.** One accent colour, one typeface, and one thing moving while the viewer reads.
- **Fast in, still, fast out.** Arrive in 8-14 frames, hold long enough to read twice, leave in 6-8.

## Procedure
1. Write a list first: time, spoken word, what appears, where. Agree on it before coding.
2. Set the composition to the project's exact size and frame rate.
3. Build one graphic and render single frames of it: start, middle, end. Look at them.
4. Render with transparency. In Remotion:
   `npx remotion render src/index.ts Name out/name.mov --codec=prores --prores-profile=4444 --pixel-format=yuva444p10le --image-format=png`
5. assets_import the .mov, assets_set_license as your own work, then timeline_add_clip with track_kind overlay at the time from your list.
6. review_render_frame on each graphic's middle, on top of the picture.
7. Add a quiet sound with audio_add_sfx where something lands, not on every movement.

## Recipes
- **Professional movement:** ease in and out with no overshoot. In a Remotion spring, damping 22-26 with stiffness 110-150. Damping under 15 bounces, which reads as a cartoon.
- **Counter:** each digit is a tall strip of 0-9 behind a window one digit high. Slide the strips and stop them left to right, 3 frames apart.
- **Calendar or book page:** turn it on its top edge with perspective, darken the back a little, and show the new page from halfway.
- **List:** 10 frames between lines, each one timed to its word.
- **Form or screen:** build it from boxes and real text, so it stays sharp at any size. Fill it in as the voice explains.
- **Short of disk space:** render in parts, use JPEG frames for anything without transparency, and delete the parts afterwards.

## Checklist
- [ ] No black box around the graphic: it was not exported as H.264.
- [ ] The overlay runs to the end of the last movement.
- [ ] Text can be read on a phone, and nothing covers a face.
- [ ] Fonts, icons and map data are free to use, and written down.

Remotion is separate software with its own license: free for individuals and small companies, paid for larger ones. Check https://www.remotion.dev/license before using it at work.
