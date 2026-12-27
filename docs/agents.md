# Driving RustCut as an agent

RustCut is built so that an AI agent can do everything a person can do in it, and so the person
can watch it happen. There are three ways in, and all of them reach the same tool registry
(`crates/cm-director/src/tools.rs`).

| Way in | Use it when |
| --- | --- |
| **MCP over stdio** (`rustcut mcp`) | You are Claude Code, Codex, Gemini CLI, Kiro, Cursor or any MCP client. `rustcut connect` adds it to their settings |
| **HTTP** (`rustcut serve`, port 7878) | You are a script, a test or another app |
| **The built-in director** (`rustcut agent`, or the Director panel) | You want RustCut's own agent loop, on Claude or any OpenAI-compatible model |

When `rustcut serve` is running, `rustcut mcp` sends every tool call through it, so an MCP agent's
edits appear live in the open editor, and its `ui_*` tools act on the person's screen.

## The working loop

The tools are ordered so that a model follows a director's process:

1. `project_create` or `project_open`, then `project_set_brief` (it returns the recommended skills).
2. `skills_read` for each recommended skill, then `project_write_plan` before assembling, so the intent of the edit can be read and reviewed. The person's own guides in `~/.rustcut/skills` are listed too.
3. `assets_import` (then `assets_set_license` for anything you didn't make) or `assets_search` + `assets_fetch`, then `analyze_*` (beats, scenes, transcript, loudness).
4. Assemble: `timeline_cut_to_beats`, `timeline_add_clip`, `timeline_add_text`, `text_add_captions`, `audio_add_music`.
5. Look: `review_contact_sheet` and `review_render_frame` return images. Look at them.
6. `review_run_critic`, then fix each finding with the tool call it names. `project_save_version` before each pass.
7. `export_render`.

## Batches

When you know the next few edits, send them in one `project_batch` call instead of one call each:

```json
{"label": "rough cut", "calls": [
  {"tool": "timeline_add_clip", "args": {"asset_id": "asset_1", "duration": 2}},
  {"tool": "timeline_add_clip", "args": {"asset_id": "asset_2", "duration": 3}},
  {"tool": "transition_apply", "args": {"clip_ids": ["$1.clip_id"], "kind": "dissolve"}},
  {"tool": "project_inspect", "args": {"fields": "brief"}}
]}
```

- The whole batch is **one undo step**, one save and one `project_changed` event.
- A string that is exactly `$<call>.<path>` is replaced by a value from an earlier result. Calls count
  from 0 and the path walks that call's `data` (`$0.assets.1.id`). Start a string with `$$` for a literal `$`.
- By default a batch is **atomic**: when a call fails, nothing is changed, and the error names the call and
  the reason. `"atomic": false` keeps the calls that worked. `"stop_on_error": false` runs the rest and
  reports every failure.
- `ui_*`, `export_*`, undo, redo and nested batches are refused before anything runs. So are
  `project_create`, `project_open` and `project_save_version`, unless `atomic` is false.
- **If someone else edits meanwhile**, their edit waits for the batch to end and then applies on top of it.
  It is never lost and never becomes part of the batch's undo step. After 10 seconds of waiting it fails
  with a message, so keep slow work (imports, transcription, renders) in its own calls when a person is
  editing too. Reads are not blocked and may see a batch half done.
- Files a call writes (`edit_plan.md`, downloaded media) and finished background work (proxies, cached
  analysis) stay when a batch rolls back.

The reply is `{ok, results: [{tool, data} or {tool, summary} or {tool, error}]}`, plus the last image a call
returned.

## Reading less

`project_inspect` leaves out fields that still have their default (speed 1, `fit` fill, 0 dB, no effects).
On a long edit, narrow it: `clips_from` and `clips_to` (timeline seconds), `track_id`, and
`"fields": "brief"` for ids, times and sources only. A track that has clips outside the filter says how many
in `clips_hidden`.

## Saving

Edits are written to the project file in the background, within about 50 ms, and always before a project
is closed, a version is saved or restored, or a command ends. If saving fails, every tool's summary says so
until a save works, and `/api/events` sends `save_failed`.

## Screen control

The `ui_*` tools act on the editor tab the person has open. Each one moves a visible marker
(the red nib), acts with real DOM events, and returns a result, or an error if no editor tab is open.

| Tool | Does |
| --- | --- |
| `ui_snapshot` | Returns the current frame, viewport, playhead, selection, and every visible control as `{id, role, label, value?, active?, disabled?, box:[x,y,w,h]}` |
| `ui_navigate {frame}` | Opens a frame: `brief`, `storyboard`, `preview`, `timeline`, `motion`, `captions`, `audio`, `assets`, `critic`, `export`, `agent`, `settings` |
| `ui_click {target}` | Clicks a control. The marker outlines it |
| `ui_type {target, text, submit?}` | Types into a field, character by character |
| `ui_drag {target, dx, dy}` | Drags with pointer events, e.g. a clip along the timeline. The marker draws an arrow |
| `ui_scroll {target?, dy}` | Scrolls a panel |
| `ui_key {key}` | A shortcut: `space`, `s`, `delete`, `ctrl+z`, `left`, `shift+right` |
| `ui_point {target, note?}` | Outlines a control and shows a note, to explain without acting |
| `ui_seek {time}` | Moves the playhead |
| `ui_say {text}` | Shows a short narration bubble |

`target` is a `data-cm` id (preferred) or a control's visible label. Ids are stable, so agents and
tests can rely on them:

- **Navigation**: `nav.<frame>` (rail), `tabbar.*` and `more.*` (phone)
- **Editing**: `edit.undo`, `edit.redo`, `timeline.split`, `timeline.delete`, `timeline.zoom`, `timeline.scroll`
- **Transport**: `transport.play`, `transport.start`, `transport.end`, `monitor.guides`
- **Timeline items**: `clip.<clip id>`, `lane.<track id>`, `track.<track id>.mute`, `track.<track id>.hide`
- **Storyboard**: `board.<shot number>`
- **Motion**: `motion.scale`, `motion.x`, `motion.y`, `motion.rotation`, `motion.fit.<mode>`, `motion.transition.<kind>`, `motion.look.<name>`, `motion.push`, `motion.punch`
- **Brief**: `brief.goal`, `brief.platform`, `brief.duration`, `brief.tone`, `brief.audience`, `brief.save`, `brief.direct`
- **Captions, audio, assets**: `captions.preset.<name>`, `audio.<track id>.gain`, `audio.lufs.<n>`, `audio.duck_on`, `assets.path`, `assets.query`, `asset.<id>.add`
- **Critic and export**: `critic.run`, `critic.render`, `critic.finding.<n>`, `export.quality`, `export.codec`, `export.all_aspects`, `export.render`
- **Director**: `agent.input`, `agent.send`, `agent.stop`, `agent.reset`

Use `ui_*` to show the person what you are doing. For the edit itself, call the editing tools
directly: they are faster and exact. Both paths go through the same undo history.

## HTTP API

Send `Connection: keep-alive` to reuse the connection; without it the server closes after each answer.

The server listens on `127.0.0.1` only. It rejects other `Host` headers, and rejects cross-origin
writes.

| Route | |
| --- | --- |
| `GET /api/health` | `{ok, version, tabs}`, where `tabs` is the number of open editor tabs |
| `GET /api/tools` | Every tool with its schema |
| `GET /api/agents` | `{usage: [{name, calls, failed, seconds, tokens_in, tokens_out, last_tool, first, last}], clients, snippet}`: what each agent has done since RustCut started, and the programs that can be connected. Tokens are known only for the built-in director |
| `POST /api/agents/connect {id}` | Add RustCut to a program's MCP settings (`codex`, `gemini`, `kiro`...) |
| `POST /api/tools/<name>?actor=user\|mcp\|agent` | Call a tool. Returns `{ok, summary, data, image_path}` |
| `POST /api/upload?name=<file>` | The raw bytes of a media file as the body, with a `Content-Length`. Stored under `<project>/media/` with a safe, unused name, then imported. Returns the same as the `assets_import` tool |
| `GET /api/summary` | Compact project, plan, and undo/redo labels |
| `GET /api/project` | Full project JSON |
| `GET /api/frame?t=<seconds>&scale=<0..1>` | A rendered JPEG of the composite at `t`, cached by project hash |
| `GET /files/<path>` | Project files (range requests supported), confined to the project folder |
| `GET /api/events?client=editor` | Server-sent events (below) |
| `GET/POST /api/settings` | Key status (never the key) and model. POST `{anthropic_api_key}` or `{model}` |
| `POST /api/upload?name=<file>&purpose=chat` | The same, for something to show the director: an image, video, audio, `.txt` or `.md` file. Kept in `<project>/.rustcut/chat/`, not added to the assets. Returns `{attachment: {id, name, kind, size, url, thumbnail?, duration?}}` |
| `POST /api/agent {message, attachments?, context?}` | Start the built-in director. `attachments` is a list of `{id}` (uploaded for chat), `{asset_id}` or `{url}`, at most 10; `context` is `{playhead?, selection?: [clip ids], range?: [a, b]}`. `/api/agent/stop`, `/api/agent/reset` (also clears the history) |
| `GET /api/agent/history` | `{messages: [{role, text, attachments, at}]}`: the project's conversation, the last 200 messages |
| `POST /api/demo` | Build the demo project in the background |

## Events

`/api/events` streams JSON objects, each with a `type`:

| `type` | Carries |
| --- | --- |
| `hello` | Key status on connect |
| `project_changed` | `info.hash`. Refetch `/api/summary` |
| `activity` | Every tool call: `{actor, tool, args, ok, summary}`. `actor` is `user`, `agent` (the built-in director) or `mcp:<name>`, with the name the agent gave when it connected (`mcp` if none) |
| `agent_joined` | `actor`: an agent connected |
| `agent` | The director's progress: `kind` is `user`, `status`, `thinking`, `text`, `tool`, `tool_result`, `usage`, `error` or `done` |
| `critic` | A critic report |
| `export_started`, `export_done` | Export progress and files |
| `save_failed` | `error`: edits are only in memory; saving is being retried |
| `ui_command` | `{id, action, args}` for the editor tab to run. It answers on `POST /api/ui/result {id, result}` |
| `agent_say` | A narration line |
| `demo` | `state`: `started`, `done` or `failed` |
