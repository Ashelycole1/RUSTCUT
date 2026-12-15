---
name: editing-fundamentals
description: Core cutting craft - where to cut, why, and how cuts create meaning.
when_to_use: Every edit. Read before assembling any timeline.
tools: timeline_add_clip, timeline_split, timeline_trim, timeline_roll, timeline_slip, review_contact_sheet
tags: cut, editing, continuity, rhythm, j-cut, l-cut, match cut, emotion, story
---

# Editing fundamentals

## Principles
1. **A cut must earn its place.** Every cut either moves the story, reveals information, changes energy, or hides a problem. If you cannot name which, do not cut.
2. **Priority when rules collide:** emotion first, then story, then rhythm, then eye-trace, then screen geography, then spatial continuity. A cut that feels right but breaks continuity beats a "correct" cut that feels dead.
3. **Cut on action.** Movement hides the edit. Cut while a hand reaches, a head turns, a door swings; finish the motion in the next shot.
4. **Enter late, leave early.** Start a shot after the setup, end before it settles. Dead air at the head and tail of clips is the most common amateur flaw.
5. **Let sound lead.** Bring the next scene's audio in before the picture (J-cut) or let a voice continue over the next image (L-cut). It makes cuts feel invisible.
6. **Meaning lives between shots.** A face followed by food reads as hunger; the same face followed by a grave reads as grief. Order is authorship.
7. **Match cuts connect ideas:** shape to shape (a wheel to a clock), motion to motion (a throw to a catch), sound to sound.

## Procedure
1. Watch or skim all source (use analyze_scenes for long clips) and mark the strongest moments with timeline_add_marker.
2. Build a rough "radio edit": lay the spine (voice, interview or music) first.
3. Cover the spine with pictures; pick the best take, not the first one.
4. Tighten: trim 4-12 frames off most heads and tails (timeline_trim edge=start delta=0.2 ripple=true).
5. Add J/L cuts where scenes change: extend audio with timeline_roll on the audio track only.
6. Check rhythm on a contact sheet (review_contact_sheet): adjacent frames should differ in size, angle or subject.

## Recipes
- **Tighten a talking clip:** trim_start 0.15-0.3s, trim_end 0.1-0.25s, ripple=true.
- **Punch-in to hide a jump cut:** second clip transform.scale = 1.12-1.2, transform.focus at the face.
- **Reaction beat:** hold 0.6-1.2s on the listener before cutting back.
- **Cutaway length:** 1.5-3s; long enough to read, short enough not to lose the speaker.

## Checklist
- [ ] Each cut has a reason (story, reveal, energy, fix).
- [ ] No clip starts or ends on dead air or a settling camera.
- [ ] Adjacent shots differ in size or angle (avoid same-size jump cuts unless styled).
- [ ] Scene changes use sound to lead at least once.
- [ ] The ending lands on an image, word or beat, not a fade into nothing.
