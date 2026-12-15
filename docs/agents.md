# Driving Cinemind as an agent

Cinemind is built so that an AI agent can do everything a person can do in it, and so the person
can watch it happen. There are three ways in, and all of them reach the same tool registry
(`crates/cm-director/src/tools.rs`).

| Way in | Use it when |
| --- | --- |
| **MCP over stdio** (`cinemind mcp`) | You are Claude Code, Codex or any MCP client |
| **HTTP** (`cinemind serve`, port 7878) | You are a script, a test or another app |
| **The built-in director** (`cinemind agent`, or the Director panel) | You want Cinemind's own agent loop, on Claude or any OpenAI-compatible model |

When `cinemind serve` is running, `cinemind mcp` sends every tool call through it, so an MCP agent's
edits appear live in the open editor, and its `ui_*` tools act on the person's screen.

## The working loop

The tools are ordered so that a model follows a director's process:

1. `project_create` or `project_open`, then `project_set_brief` (it returns the recommended skills).
2. `skills_read` for each recommended skill, then `project_write_plan` before assembling, so the intent of the edit can be read and reviewed.
3. `assets_import` (then `assets_set_license` for anything you didn't make) or `assets_search` + `assets_fetch`, then `analyze_*` (beats, scenes, transcript, loudness).
4. Assemble: `timeline_cut_to_beats`, `timeline_add_clip`, `timeline_add_text`, `text_add_captions`, `audio_add_music`.
5. Look: `review_contact_sheet` and `review_render_frame` return images. Look at them.
6. `review_run_critic`, then fix each finding with the tool call it names. `project_save_version` before each pass.
7. `export_render`.

## Screen control

The `ui_*` tools act on the editor tab the person has open. Each one moves a visible marker
(the red nib), acts with real DOM events, and returns a result, or an error if no editor tab is open.

| Tool | Does |
| --- | --- |
| `ui_snapshot` | Returns the current frame, viewport, playhead, selection, and every visible control as `{id, role, label, value?, active?, disabled?, box:[x,y,w,h]}` |
| `ui_navigate {frame}` | Opens a frame: `brief`, `storyboard`, `preview`, `timeline`, `motion`, `captions`, `audio`, `assets`, `critic`, `export`, `agent`, `settings` |
| `ui_click {target}` | Clicks a control. The marker circles it |
| `ui_type {target, text, submit?}` | Types into a field, character by character |
| `ui_drag {target, dx, dy}` | Drags with pointer events, e.g. a clip along the timeline. The marker draws an arrow |
| `ui_scroll {target?, dy}` | Scrolls a panel |
| `ui_key {key}` | A shortcut: `space`, `s`, `delete`, `ctrl+z`, `left`, `shift+right` |
| `ui_point {target, note?}` | Circles a control and shows a note, to explain without acting |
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

The server listens on `127.0.0.1` only. It rejects other `Host` headers, and rejects cross-origin
writes.

| Route | |
| --- | --- |
| `GET /api/health` | `{ok, version, tabs}`, where `tabs` is the number of open editor tabs |
| `GET /api/tools` | Every tool with its schema |
| `POST /api/tools/<name>?actor=user\|mcp\|agent` | Call a tool. Returns `{ok, summary, data, image_path}` |
| `GET /api/summary` | Compact project, plan, and undo/redo labels |
| `GET /api/project` | Full project JSON |
| `GET /api/frame?t=<seconds>&scale=<0..1>` | A rendered JPEG of the composite at `t`, cached by project hash |
| `GET /files/<path>` | Project files (range requests supported), confined to the project folder |
| `GET /api/events?client=editor` | Server-sent events (below) |
| `GET/POST /api/settings` | Key status (never the key) and model. POST `{anthropic_api_key}` or `{model}` |
| `POST /api/agent {message}` | Start the built-in director. `/api/agent/stop`, `/api/agent/reset` |
| `POST /api/demo` | Build the demo project in the background |

## Events

`/api/events` streams JSON objects, each with a `type`:

| `type` | Carries |
| --- | --- |
| `hello` | Key status on connect |
| `project_changed` | `info.hash`. Refetch `/api/summary` |
| `activity` | Every tool call: `{actor, tool, args, ok, summary}` |
| `agent` | The director's progress: `kind` is `user`, `status`, `thinking`, `text`, `tool`, `tool_result`, `usage`, `error` or `done` |
| `critic` | A critic report |
| `export_started`, `export_done` | Export progress and files |
| `ui_command` | `{id, action, args}` for the editor tab to run. It answers on `POST /api/ui/result {id, result}` |
| `agent_say` | A narration line |
| `demo` | `state`: `started`, `done` or `failed` |
