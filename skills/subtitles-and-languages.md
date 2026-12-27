---
name: subtitles-and-languages
description: Correct subtitles, and versions in other languages that people can follow.
when_to_use: The video needs a subtitle file, translated subtitles, or captions for people who watch without sound or speak another language.
tools: analyze_transcribe, text_add_captions, text_set_words, text_style_captions, project_save_version, review_contact_sheet
tags: subtitles, subtitle, srt, translate, translation, language, languages, localization, accessibility, swahili, french, spanish, transcript, closed captions
---

# Subtitles and languages

Captions burned into the picture are design. Subtitles are a file the viewer can turn on, and search engines can read. A talking video deserves both.

## Principles
- **Fix the words first.** Speech recognition gets names, products and accents wrong. Every translation repeats those mistakes.
- **Translate the meaning, in the way people speak.** Keep product names, commands and code as they are.
- **Timing stays, length changes.** Many languages run 20-30 % longer than English. Shorten the sentence before you shorten its time on screen.
- **Say who checked it.** A machine translation that no speaker has read is a draft.

## Procedure
1. analyze_transcribe, then read it against the sound. Correct it with text_set_words.
2. Break lines where a person would pause: two lines at most, about 42 letters each.
3. Write an .srt from the corrected words: a number, then `00:00:01,200 --> 00:00:03,900`, then the text. Save it as UTF-8 so accents survive.
4. Translate line by line, keeping the numbers and times. Read each one aloud against its time.
5. Ask a speaker of the language to read it. Fix what sounds stiff.
6. Upload the files next to the video, one for each language, together with a translated title and description.
7. For captions burned in for another language: project_save_version, text_set_words with the translation, and export again.

## Recipes
- **Speed:** at most 17 letters a second for adults, 12 for children or a difficult subject.
- **Gap:** at least 2 frames between one subtitle and the next.
- **Which languages:** look at where viewers already come from, and do those first.
- **Other scripts:** use a font that has every letter, and check a frame for empty boxes.

## Checklist
- [ ] Names, numbers and product names match the video.
- [ ] No line disappears before it can be read aloud.
- [ ] The file opens in a player and stays in step at the end, not only at the start.
- [ ] Each language was read by someone who speaks it, or is marked as machine-made.
