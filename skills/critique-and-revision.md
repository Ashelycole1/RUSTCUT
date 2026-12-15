---
name: critique-and-revision
description: How to read critic output, look at your own edit, fix issues in the right order, and know when to stop.
when_to_use: After every assembly pass, before export.
tools: review_run_critic, review_contact_sheet, review_render_frame, review_render_preview, project_save_version, project_diff_versions, project_undo
tags: review, critic, revision, quality, feedback, iterate, contact sheet, polish
---

# Critique and revision

## The loop
1. project_save_version label="pass N" before every revision pass.
2. review_run_critic (fast) after each pass; with render=true before export (measures loudness and black frames on a real render).
3. review_contact_sheet to SEE the edit: one frame per cut. Look for: repeated framing, same colors side by side, text over faces, unreadable text.
4. Fix in this order: errors (structure, delivery, legal) → story (hook, order) → pacing → visual (continuity, color) → text → audio polish.
5. Repeat until no errors and warnings are either fixed or consciously accepted (write why into the plan).

## Reading your contact sheet like an editor
- Does frame one make you want frame two?
- Can you tell the story from the frames alone?
- Do neighbours differ in size, angle or color? Three similar frames in a row = boredom.
- Is the best frame where the music or story peaks?

## When to stop
Stop when: critic passes, the hook is strong, and a further pass changes taste, not quality. Two passes that do not raise the score mean stop and export.

## If a change made it worse
project_diff_versions shows what changed; project_restore_version or project_undo reverts it.

## Checklist
- [ ] Version saved before each pass.
- [ ] Critic has no errors.
- [ ] Contact sheet reviewed.
- [ ] Remaining warnings justified in the plan.
