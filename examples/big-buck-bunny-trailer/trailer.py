"""Cut a 30-second trailer from Big Buck Bunny through Cinemind's tool API.

This is the edit described in README.md, made the way an agent makes it: every
step is a tool call to a running editor, so you can watch it happen live.

    cinemind serve            # in another terminal; open http://127.0.0.1:7878
    python trailer.py         # downloads the film (300 MB, CC BY 3.0) on first run

Options: --dir <folder> (default ./bunny), --no-export.
"""
import json, os, sys, urllib.request

API = "http://127.0.0.1:7878/api/tools/"
FILM_URL = ("https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c0/"
            "Big_Buck_Bunny_4K.webm/Big_Buck_Bunny_4K.webm.1080p.vp9.webm")
MUSIC = "openverse:c666607b-6a31-4c1e-8f6e-956b83532a82"   # Epic Heroic Orchestral Dramatic, CC BY 4.0
HIT = "openverse:6c55ddd8-d020-4d82-8b2c-92f10745b55c"     # Hard Cinematic Hit, CC0


def tool(name, args=None):
    req = urllib.request.Request(API + name + "?actor=mcp", data=json.dumps(args or {}).encode(),
                                 headers={"content-type": "application/json"})
    d = json.load(urllib.request.urlopen(req, timeout=1800))
    print(f"  {name:22} {d['summary'][:90]}")
    if not d["ok"]:
        sys.exit(d)
    return d["data"]


def main():
    argv = sys.argv[1:]
    root = os.path.abspath(argv[argv.index("--dir") + 1] if "--dir" in argv else "bunny")
    film = os.path.join(root, "media", "big-buck-bunny-1080p.webm")
    if not os.path.exists(film):
        os.makedirs(os.path.dirname(film), exist_ok=True)
        print("Downloading Big Buck Bunny (Blender Foundation, CC BY 3.0), 300 MB...")
        req = urllib.request.Request(FILM_URL, headers={"User-Agent": "cinemind-example/0.1"})
        with urllib.request.urlopen(req) as r, open(film, "wb") as f:
            while chunk := r.read(1 << 20):
                f.write(chunk)

    print("Brief and plan")
    tool("project_create", {"name": "Bunny Trailer", "aspect": "16:9", "fps": 30, "dir": os.path.join(root, "project")})
    tool("project_set_brief", {"goal": "A 30-second trailer for the open film Big Buck Bunny: a gentle giant pushed too far by three bullies. Hook in 2 seconds, build, a turn, then the payoff and the title.",
                               "platform": "youtube", "target_duration": 30, "tone": "cinematic, playful, rising energy"})
    tool("skills_read", {"name": "trailer-and-cinematic"})
    tool("project_write_plan", {"markdown": open(os.path.join(os.path.dirname(__file__), "plan.md"), encoding="utf8").read()})

    print("Media (the import builds a proxy; scene detection reads the whole film: allow ~10 minutes)")
    fid = tool("assets_import", {"paths": [film]})["assets"][0]["id"]
    tool("assets_set_license", {"asset_id": fid, "license": "CC-BY-3.0", "author": "Blender Foundation", "title": "Big Buck Bunny",
                                "source_url": "https://peach.blender.org",
                                "attribution": "Big Buck Bunny, (c) copyright 2008, Blender Foundation, www.bigbuckbunny.org. Licensed under CC BY 3.0."})
    cuts = [0.0] + tool("analyze_scenes", {"asset_id": fid, "threshold": 0.3})["cuts"] + [634.5]
    fetched = tool("assets_fetch", {"refs": [MUSIC, HIT]})["assets"]
    music, hit = fetched[0]["id"], fetched[1]["id"]
    beats = tool("analyze_beats", {"asset_id": music})
    beat = 60 / beats["bpm"]
    g = lambda k: round(0.0464 + k * beat, 4)  # this track's first beat is at 46 ms

    print("Assembly on the beat grid")
    # (shot number from scene detection, length in beats, note)
    seq = [(1, 4, "meadow"), (5, 3, "he wakes"), (7, 4, "his smile"),
           (19, 4, "three bullies"), (33, 3, "fruit to the head"), (35, 2, "butterfly in danger"), (39, 2, "the bully"),
           (40, 3, "shock"), (42, 4, "sorrow"),
           (62, 3, "face hardens"), (69, 3, "the eye"), (64, 2, "stakes"),
           (71, 1, "bow"), (76, 1, "string"), (78, 1, "draw"), (90, 1, "bully on the branch"), (102, 1, "fruit on spikes"),
           (104, 1, "glide"), (110, 1, "falling"), (120, 1, "eyes")]
    k, ids = 0, []
    for shot, n, note in seq:
        a, b = cuts[shot], cuts[shot + 1]
        start, end = (0.0 if k == 0 else g(k)), g(k + n)
        dur = end - start
        # Stay inside the detected shot: from its middle, else from its first frame.
        src = max(a, min((a + b) / 2 - dur / 2, b - dur))
        ids.append(tool("timeline_add_clip", {"asset_id": fid, "source_in": round(src, 3), "duration": round(dur, 4),
                                              "start": start, "label": f"{shot}: {note}"})["clip_id"])
        k += n
    for cid in ids:
        tool("timeline_update_clip", {"clip_id": cid, "patch": {"mute": True}})
    title_at, button = g(k + 1), g(k + 6)
    tool("timeline_add_color", {"color": "#000000", "start": g(k), "duration": button - g(k)})   # silence beat + title card
    a = cuts[118]
    tool("timeline_add_clip", {"asset_id": fid, "source_in": a + 0.6, "duration": g(k + 9) - button, "start": button, "label": "118: the grin"})

    print("Sound, titles, finishing")
    tool("audio_add_music", {"asset_id": music, "start": 0, "duration": g(k), "fade_in": 0.4, "fade_out": 0.5, "gain_db": -4})
    tool("timeline_add_clip", {"asset_id": hit, "track_kind": "audio", "start": title_at, "duration": 3.5})
    for text, at, d, preset, anim, size in [("ONE GENTLE GIANT", 2.6, 3.6, "title", "fade", 0.06), ("THREE BULLIES", 9.2, 2.6, "title", "fade", 0.06),
                                            ("BAD IDEA.", 19.45, 1.6, "hook", "pop", 0.08), ("BIG BUCK BUNNY", title_at, button - title_at, "title", "blur", 0.085)]:
        tool("timeline_add_text", {"text": text, "start": at, "duration": round(d, 3), "preset": preset, "animation": anim, "position": "center", "size": size, "uppercase": True})
    tool("timeline_add_text", {"text": "an open movie by the Blender Foundation", "start": round(title_at + 0.3, 3), "duration": round(button - title_at - 0.3, 3),
                               "preset": "subtitle", "animation": "fade", "position": {"custom": {"x": 0.5, "y": 0.6}}, "size": 0.035})
    tool("transition_apply", {"clip_ids": ids[1:3], "kind": "dissolve", "duration": 0.5})
    tool("transition_apply", {"clip_ids": [ids[3]], "kind": "whip_left", "duration": 0.25})
    tool("fx_apply", {"clip_ids": ids[0:3] + [ids[8]], "effect": {"type": "zoom", "from": 1.0, "to": 1.08}})
    for effect in [{"type": "letterbox", "ratio": 2.39}, {"type": "film_grain", "amount": 0.12}, {"type": "vignette", "strength": 0.2}]:
        tool("fx_apply", {"clip_ids": ["all"], "effect": effect})
    tool("audio_normalize", {"target_lufs": -14})

    print("Review")
    report = tool("review_run_critic", {"render": True})
    for f in report["findings"]:
        print(f"    {f['severity']:5} {f['code']}: {f['message']}")
    tool("project_save_version", {"label": "trailer"})
    if "--no-export" not in argv:
        print("Export")
        tool("export_render", {"quality": "high", "codec": "h264", "name": "big-buck-bunny-trailer"})


if __name__ == "__main__":
    main()
