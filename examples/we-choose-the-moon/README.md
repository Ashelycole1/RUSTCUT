# We choose to go to the moon

A 52-second vertical short of John F. Kennedy's address at Rice University (12 September 1962),
edited entirely through Cinemind's tool API, then re-cut to follow a reference video.

![The styled cut: Kennedy at the podium, the lunar highlands, engine ignition, the Saturn V, Armstrong's first step, Kennedy, a launch, engines, Earthrise, a moonwalk and the end title, each with word-by-word captions](contact-sheet.jpg)

## 1. Captions on real speech

| Step | Tool | Result |
| --- | --- | --- |
| Import the 18-minute speech | `assets_import` | 1 s |
| Transcribe it locally | `analyze_transcribe` (Whisper base.en, FFmpeg filter) | 2,291 words |
| Re-transcribe the 80 s used, in 30 s windows | `analyze_transcribe start=520 end=600` | 32 s |
| Cut the famous minute, trim applause, blur-fill the 4:3 film | `timeline_add_clip`, `timeline_remove_ranges`, `timeline_update_clip` | |
| Word-by-word captions | `text_add_captions preset=karaoke` | 117 words |
| Fix Whisper's "dislocate" to "in this decade" | `text_set_words` | |

![The first cut: one take with captions](first-cut.jpg)

## 2. Following a viral reference

The reference was a 5.6M-view, 68-second motivational speech edit on YouTube. `reference_add` downloaded
it (yt-dlp, 720p), measured it and showed the model a contact sheet of its 16 shots. Nothing from the
reference is in this edit or in this repository.

| | Reference | First cut | Styled cut |
| --- | --- | --- | --- |
| Shots | 16 in 67.8 s | 2 | 15 in 52.5 s |
| Average shot | 4.2 s | 26.3 s | 3.5 s |
| Average shot by quarter | 8.5, 4.2, 2.8, 2.4 s | | 4.4, 2.6, 3.3, 2.2 s |
| Pace | speeds up | steady | speeds up |
| Music | 96 BPM | none | 96 BPM, drop on "We choose to go to the moon!" |
| Cuts on the beat | 13% | | 14% |
| Critic | | 94 | 99 |

How the style was matched:

- Voice over B-roll: twelve shots of public-domain NASA footage on an overlay track, each placed on the
  words it illustrates. Kennedy stays on screen for the hook, the laugh line and "not because they are
  easy, but because they are hard".
- A long opening shot, then shorter and shorter shots, as in the reference.
- A dark, muted grade (`bleach_bypass` at 70%) and a slow push-in on every B-roll shot.
- A music bed at the reference's tempo, started 12.9 s in so its first drop lands on the line, ducked
  under the voice.

## What it found in Cinemind

Editing a real speech against a real reference exposed five bugs, all fixed with tests:

1. Whisper fed 4-second windows was 2.8x slower and split sentences ("We choose to go. to the moon").
2. Cached analysis was recorded as an undo step, so undo first undid invisible bookkeeping.
3. The critic and the reference comparison counted only main-track cuts, so 12 B-roll shots over one
   take read as "one 26-second shot, cut 6x faster".
4. yt-dlp installed while the editor was open was not found, and YouTube returned 403 without a
   JavaScript runtime (Deno) passed to it.
5. Unknown tool names suggested nothing useful (`history_undo` now suggests `project_undo`).

## Sources

- Speech: *Address at Rice University on the Nation's Space Effort*, 1962. Public domain (work of the US
  federal government), via [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:President_Kennedy%27s_Speech_at_Rice_University.ogv).
- B-roll: NASA, public domain, via Wikimedia Commons: Apollo 11 lift-off (VJSC 1425D), Apollo 11 engines
  at 500 fps (camera E-8), Earthrise, Apollo 16 landing in the Lunar Highlands (SVS 4989), Apollo 16 rover
  traverse, Charles Duke on an Apollo 16 EVA, One Small Step.
- Music: "Inspiring Dramatic Beat #07" by tyops, CC BY 4.0, via Openverse.

The rendered MP4 is not committed (over 5 MB); rebuild it by repeating these tool calls.
