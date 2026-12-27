---
name: filmed-talk-explainer
description: Turn a filmed talk, class or stage session into a clear, professional explainer that still feels like the real room.
when_to_use: Footage of someone presenting in a real place (a stage, a classroom, a meetup), for YouTube or for sharing afterwards.
tools: analyze_transcribe, analyze_loudness, timeline_remove_ranges, timeline_add_clip, timeline_update_clip, timeline_hide_jump_cuts, fx_color_grade, fx_set_keyframes, audio_add_music, audio_add_sfx, audio_normalize, review_render_frame, review_contact_sheet, review_run_critic
tags: talk, lecture, class, workshop, presentation, presenter, stage, session, event, explainer, projector, conference, meetup
---

# Filmed talk explainer

The room is the proof that it happened. Keep it, make it bright and sharp, and put the graphics inside it.

## Principles
- **Start from the camera files.** Never edit on top of a finished export: its captions, stickers and compression come along.
- **Keep the real background.** Cutting the speaker out onto a plain backdrop looks cheap, and the edges give it away.
- **The face is the clearest, best lit thing in every shot.** A moody grade that hides it is a mistake, however cinematic.
- **Stay at the size it was filmed.** Enlarging soft footage, or smoothing skin, reads as blur.
- **Explain with the screen.** A wall, a whiteboard or a projector screen in the shot is the natural place for a number, a list or a form.
- **Calm beats clever.** One accent colour, one typeface for graphics, movement that eases in and stops. No bouncing props.

## Procedure
1. analyze_transcribe and read it all. Mark the one promise, the numbers, the steps and the ask. Aim for 60-120 seconds.
2. Cut it down to those lines with timeline_remove_ranges. Start on the promise, not on the greeting.
3. fx_color_grade the room first: exposure up until the face is clear, white balance neutral, contrast gentle. Judge it on the face with review_render_frame.
4. Plan one graphic for each idea. Show a number while it is being said, and a list one line at a time.
5. Put graphics on the screen in the shot: a picture or a clip with a transparent background on a track above, placed with transform, and moved with fx_set_keyframes if the camera moves. When the detail is small, cut to the graphic full frame for a few seconds.
6. Cover joins with timeline_hide_jump_cuts, using photos or clips of the same event.
7. Add music, then a few quiet sounds. audio_normalize last.
8. Show a 10-15 second sample before building the rest. Taste is cheaper to fix there.

## Recipes
- **Shot rhythm:** speaker 4-6 s, speaker with a graphic 4-8 s, full graphic 3-5 s, back to the speaker for the point.
- **Depth:** slow push-in of 3-5 % over a shot. More looks like a mistake.
- **Music:** 15-20 dB under the voice, no sung words, 1 s fade at the end.
- **A line recorded elsewhere:** measure both with analyze_loudness and match them before mixing. A jump in level is heard before anything else.
- **Money and claims:** say what the number is ("$100 in credits", not "$100"). Say "how do you get it free?" if it has to be earned.

## Checklist
- [ ] The face is clear in every row of review_contact_sheet.
- [ ] The real room is visible, bright and not blurred.
- [ ] Every number on screen matches what is said, at the moment it is said.
- [ ] Nothing covers the speaker's face, and small text can be read on a phone.
- [ ] The first and last three seconds are no louder than the rest.
- [ ] The person in the video has watched it before it goes anywhere.
