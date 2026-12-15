---
name: asset-sourcing-and-licensing
description: Finding free footage, music and sound with clean licenses, and crediting them.
when_to_use: Whenever the edit needs stock video, images, music or sound effects.
tools: assets_search, assets_fetch, assets_list, export_credits
tags: stock, footage, music, sfx, license, cc0, creative commons, attribution, pexels, pixabay, openverse, freesound, credits
---

# Asset sourcing and licensing

## Providers
| Need | Provider | License notes |
| --- | --- | --- |
| Stock video | Pexels, Pixabay | Free to use incl. commercial; attribution appreciated, not required; do not resell unaltered. |
| Images | Openverse, Pexels, Pixabay | Openverse: filter to CC0/PDM/CC-BY for commercial use. |
| Music | Pixabay audio, Openverse audio | Check each track's license; prefer CC0. |
| Sound effects | Freesound | Per-sound license: CC0 or CC-BY; never use CC-BY-NC in commercial work. |

## Rules
1. Prefer CC0 / public domain. CC-BY is fine with attribution (the ledger records it, export_credits writes it).
2. Never use NC (non-commercial) assets unless the project is explicitly non-commercial.
3. Never use assets without a license record; the critic blocks them.
4. Search with concrete visual nouns + mood + orientation: "aerial city night portrait", not "success".
5. Download the smallest version that is at least the project resolution.

## Procedure
1. assets_search kind=video query="..." orientation matching the project.
2. Look at thumbnails / previews; pick shots with motion and clear subjects.
3. assets_fetch the chosen hits (records license in licenses.json and the asset).
4. Before export: export_credits writes credits.md.

## Checklist
- [ ] Every stock asset has a license record.
- [ ] No NC licenses in commercial work.
- [ ] credits.md exported.
