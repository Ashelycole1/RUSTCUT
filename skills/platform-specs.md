---
name: platform-specs
description: Delivery specs per platform - aspect, resolution, duration, loudness, safe zones.
when_to_use: Setting up a project for a platform and before export.
tools: project_set_settings, export_render, export_presets, review_run_critic
tags: platform, tiktok, reels, shorts, youtube, linkedin, x, instagram, export, resolution, aspect, loudness, spec
---

# Platform specs

Our working summary of public platform guidance. Platforms change; verify before a big launch.

| Platform | Aspect | Resolution | Sweet spot | Loudness | UI safe zones |
| --- | --- | --- | --- | --- | --- |
| TikTok | 9:16 | 1080x1920 | 15-60s | -14 LUFS | bottom 25%, right 12%, top 12% |
| Instagram Reels | 9:16 | 1080x1920 | 15-45s | -14 LUFS | bottom 25%, right 12% |
| YouTube Shorts | 9:16 | 1080x1920 | 20-58s | -14 LUFS | bottom 20%, right 12% |
| YouTube | 16:9 | 1920x1080 / 3840x2160 | 3-15 min | -14 LUFS | end screen last 20s |
| Instagram feed | 4:5 | 1080x1350 | 15-30s | -14 LUFS | |
| LinkedIn | 1:1 or 4:5 | 1080x1080 | 30-90s | -14 LUFS | captions essential |
| X | 16:9 or 1:1 | 1920x1080 | 15-45s | -14 LUFS | |
| Broadcast | 16:9 | 1920x1080 | - | -23 LUFS | title safe 90% |

## Procedure
1. project_set_brief with platform; project_set_settings aspect from the table.
2. Before export, review_run_critic: it checks duration, aspect and loudness against the platform.
3. export_render all_aspects=true to deliver 9:16, 1:1, 4:5 and 16:9 from one timeline; check reframing at cut points first.

## Checklist
- [ ] Aspect and resolution match.
- [ ] Duration within limits and ideally in the sweet spot.
- [ ] Loudness target set.
- [ ] Nothing important under platform UI.
