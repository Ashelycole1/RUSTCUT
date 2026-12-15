---
name: shot-language
description: Shot sizes, angles, movement and composition - what each choice says and how to sequence them.
when_to_use: Choosing which shots to use, ordering coverage, reframing for vertical.
tools: timeline_add_clip, timeline_update_clip, analyze_reframe, review_render_frame
tags: shot size, close-up, wide, angle, composition, rule of thirds, headroom, 180 degree, 30 degree, establishing, reframe
---

# Shot language

## Sizes and what they do
- **Extreme wide / establishing:** where we are. Use at the start of a scene or after a location change.
- **Wide:** who is where and how they relate. Geography.
- **Medium:** behaviour and gesture; the workhorse of dialogue.
- **Close-up:** emotion and thought. Save the tightest close-ups for the biggest moments.
- **Insert / detail:** hands, objects, text. Great cutaways and great hooks.

Sequence sizes so adjacent shots differ by at least one size step. Wide → medium → close builds intimacy; close → wide reveals context (a strong twist).

## Angles and movement
- Low angle = power, high angle = vulnerability, eye level = neutral.
- Push-in = growing importance; pull-out = isolation or reveal. Fake both with fx_apply Zoom (1.0→1.12 over the shot).
- Handheld = urgency; locked-off = calm and control.

## Composition
- Eyes on the upper third line. Headroom small in close-ups.
- Lead room: leave space in the direction a subject looks or moves.
- Vertical (9:16): one subject, centered or on the vertical thirds; keep faces out of the bottom 25% (platform UI) and top 12%.

## Continuity rules (break them on purpose only)
- **180° rule:** keep the camera on one side of the line between two subjects so screen direction stays consistent.
- **30° rule:** a cut to the same subject should change angle by 30°+ or size by a step, otherwise it reads as a jump cut.

## Reframing for other aspects
1. Run analyze_reframe on the project: it estimates the point of interest per clip and sets transform.focus.
2. For 16:9 → 9:16 with two people, prefer fit=blur_fill or split into two shots.
3. Check every cut with review_render_frame after changing aspect.

## Checklist
- [ ] Scene opens with geography when location changes.
- [ ] Adjacent shots differ in size or angle by a step / 30°.
- [ ] Faces in the safe zone for the target aspect.
- [ ] Biggest emotion gets the tightest shot.
