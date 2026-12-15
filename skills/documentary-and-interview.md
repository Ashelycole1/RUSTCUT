---
name: documentary-and-interview
description: Building story from transcripts - selects, radio edit, B-roll coverage, lower thirds, filler removal.
when_to_use: Interviews, podcasts to video, testimonials, documentaries, explainers with a speaker.
tools: analyze_transcribe, timeline_remove_fillers, timeline_remove_silence, timeline_add_clip (overlay), timeline_add_text (lower_third), text_add_captions
tags: documentary, interview, transcript, b-roll, lower third, podcast, testimonial, story, selects
---

# Documentary and interview

## Workflow
1. **Transcribe** every interview (analyze_transcribe). Read the text, not the timeline.
2. **Selects:** mark the strongest sentences: concrete, emotional, surprising. Discard throat-clearing and setup.
3. **Radio edit:** order selects into a story (problem → turning point → change) as audio only. It must work with eyes closed.
4. **Clean:** timeline_remove_fillers, then timeline_remove_silence (min 0.4s, padding 0.12s) - keep natural breaths in emotional moments.
5. **Cover:** put B-roll on an overlay track over cuts in the interview to hide jump cuts and illustrate what is said. Cover at least every other cut.
6. **Identify:** lower third (name, role) the first time a person appears, 3-4s, slide_up.
7. **Captions:** phrase or karaoke preset.

## B-roll rules
- Literal first (they say "ocean", show ocean), then metaphorical.
- B-roll shots 2-5s; start and end on motion.
- Keep the speaker's face on screen for emotional lines; B-roll for information.

## Checklist
- [ ] Story works as audio alone.
- [ ] Fillers and dead air removed, breaths kept where emotional.
- [ ] Jump cuts covered or styled.
- [ ] Lower third on first appearance.
- [ ] Captions present.
