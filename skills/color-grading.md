---
name: color-grading
description: Correct first, then grade with intent; matching shots; choosing a look for a mood.
when_to_use: Every finished edit; whenever shots do not match or the brief names a mood.
tools: fx_color_grade, fx_apply_look, fx_apply (lut), fx_list, review_render_frame, review_contact_sheet
tags: color, grade, correction, look, lut, teal orange, skin tone, contrast, saturation, mood, match
---

# Color grading

## Order of operations
1. **Balance**: exposure, then white balance (temperature/tint), then contrast. Fix one shot at a time.
2. **Match**: make adjacent shots in a scene feel like one place and time.
3. **Look**: apply one creative look to the whole piece, at 60-100% strength.
4. **Accents** (optional): vignette 0.2-0.35, film grain 0.1-0.25 for texture.

## Mood palettes (built-in looks)
| Mood | Look | Notes |
| --- | --- | --- |
| Epic, action, travel | teal_orange | protect skin, keep saturation modest |
| Warm, nostalgic, wedding | warm_film, golden_hour | lift blacks slightly |
| Tense, night, thriller | cool_night, moody_green | lower exposure 0.1-0.3 |
| Gritty, sport | bleach_bypass | add grain |
| Timeless drama | noir | needs strong contrast in source |
| Energetic social, food, product | vibrant_pop | avoid on skin-heavy shots |
| Calm, beauty, fashion | matte_pastel | |
| Interviews, corporate | clean_doc | |
| Tech, gaming, music | neon_cyber | |

## Recipes (fx_color_grade values)
- **Underexposed phone clip:** exposure 0.4, contrast 0.1, lift 0.05.
- **Too blue / cold daylight:** temperature 0.25.
- **Flat log-ish footage:** contrast 0.35, saturation 0.2, gain 0.1.
- **Night that must stay readable:** exposure 0.2, gamma 0.15, then cool_night at 0.7.

## Matching shots
1. review_contact_sheet at the cut points of a scene.
2. Pick the hero shot; adjust others' exposure and temperature toward it in steps of 0.05.
3. Jarring jumps in brightness between neighbours (>15% luma) are the critic's continuity warning; fix them before the look.

## Skin
Skin should sit between yellow and red, never green or magenta. If a look pushes skin off, lower its strength or reduce tint.

## Checklist
- [ ] Shots balanced before any look.
- [ ] Adjacent shots in a scene match in brightness and warmth.
- [ ] One look across the piece (or one per deliberate section).
- [ ] Skin looks natural.
- [ ] Text stays readable over graded footage.
