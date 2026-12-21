# App API overview

The interface runs in the app's own window and reaches the Rust process over a private `tags://` scheme (`http://tags.localhost` on Windows, where WebView2 needs an http address) handled in-process by `src/api.rs`. Nothing listens on a network port, so no session token or Host check is needed: only the app's own web view can make these requests. Responses carry a restrictive content security policy. JSON bodies are capped at 1 MiB; the editor routes under `/api/edit/` take raw picture bytes instead.

Window actions that need the operating system (the folder picker, dragging and zooming the window, quitting) go through the web view's IPC channel instead: `window.ipc.postMessage(JSON.stringify({id, cmd}))`, answered with `window.__native(id, value)`.

| Method | Route | Purpose |
|---|---|---|
| GET | `/api/status` | Worker phase (`discovering`, `indexing`, `AI tagging`, `reading text`, `listening to videos`, `describing photos`, `learning your tags`, `waiting for resources`, `restarting`, `idle`…), CPU/RAM, `away`, counters (live assets, images, videos, duplicates, bytes, people, events, errors, queued files), AI and video tool presence, `text` (`read`, `total`, `available`), `left` (what's left of the stage running now, or null), `drive_offer` (a plugged-in drive not yet answered: `id`, `name`, `total` bytes, `found` photos and videos, `complete`), `meaning`, data folder, version. Counts are cached for 20 times as long as they took to compute (1.2 to 10 s) |
| GET | `/api/queue` | Live pipeline: discovery progress, files waiting to be read (next 40, with kinds and total size), items waiting for AI, what is being worked on, recently finished items with timings and errors, pace per stage |
| GET / POST | `/api/config` | Read/update recognized configuration keys |
| POST | `/api/scan`, `/api/pause` | Request scan; pause/resume with `{"paused":true}` |
| POST | `/api/search` | Filter JSON including q, kind, color, device, dates, size/duration bounds, min dimensions, person/event ID, codec, tag, `near` (a hash: items within about 1 km of it), sort, offset, limit, duplicate/missing flags. With a person, each item also has `focus` (that person's face box, 0–1) and `faces` (faces in the picture) |
| GET | `/api/detail?hash=...` | Asset metadata, current/missing paths (a path on a known drive has `drive` and `connected`), `quality`, `speech`, tags (with source: `ai`, `user`, `color`, `format`, `place`, `metadata`, `event-inferred`, `scene`, `detail`), face assignments, history, `text` (the text read from the picture, one line per line, empty if none) |
| GET | `/api/metadata?hash=...` | Read from the file now: path, name, format, dates and camera details (lens, aperture, shutter, ISO…) |
| GET | `/api/preview?hash=...` | JPEG preview (480 px; `size=large` for 1600 px); optional `frame` or `face` id for a square face crop. Falls back to the saved thumbnail when the original can't be read. Browser-cacheable. |
| GET | `/api/file?hash=...` | Streams an indexed video (HTTP Range) or image (up to 256 MB, for full-resolution zoom) |
| GET | `/api/suggest?q=...` | Instant search: matching named people, tags, events and up to 24 items in one response |
| GET | `/api/tags` | Most used tags (AI, user, event, file type and place) across files still on disk; file types last |
| GET | `/api/tags/common?hashes=h1,h2` | Tags on the given items, each with how many carry it and its source |
| GET | `/api/tags/vocabulary` | Every label the AI knows plus tags already in use, for autocomplete |
| POST | `/api/tags/edit` | `{"hashes":[...],"add":[...],"remove":[...]}`: removing takes any tag off and remembers it, adding makes a user tag. Returns `undo` (the label ⌘Z would undo) |
| GET | `/api/colors` | Measured colours with how many items show each |
| GET | `/api/similar?hash=...` | Approximate media candidates using pHash and/or vector cosine, each with `quality` (0–1) |
| POST | `/api/meaning` | `{"q":"kids playing in the snow","kind":"","offset":0,"limit":60}`: items ranked by meaning, each with `score` and, for videos, `moment` (seconds); `total`, `near` |
| GET | `/api/models` | Optional model packs (`meaning`, `describe`, `speech`, `readplus`, `cutout`): size, installed, download progress |
| POST | `/api/models/download`, `/api/models/stop`, `/api/models/remove` | `{"id":"meaning"}` (stop takes nothing); each returns the list again |
| GET | `/api/albums` | Saved albums: `id`, `name`, `filter` (the search they keep) |
| POST | `/api/albums/save`, `/api/albums/remove` | `{"name":"Beach","filter":{...}}` (with `id` to update); `{"id":1}` returns what was removed, for Undo |
| GET | `/api/memories?today=YYYY-MM-DD` | On this day: earlier years with photos within three days of the date, best first |
| GET | `/api/drives` | Drives Tags has seen: `id`, `name`, `mount`, `decision` (`ask`, `yes`, `no`), `total`, `items` in the library, `connected`, `last_seen` |
| POST | `/api/drives/decide` | `{"id":"...","decision":"yes"}`: `yes`, `no`, `ask`, or `later` (not again while it stays plugged in) |
| POST | `/api/drives/remove` | `{"id":"..."}`: takes the drive's files out of the library (the drive is untouched) and stops indexing it |
| GET | `/api/people`, `/api/events` | People with their clearest face crop, photo count and `merged` (people merged into them); events with cover, time range and top tags |
| GET | `/api/people/similar?id=1` | Other people, most alike first, with `similarity` |
| GET | `/api/people/suggestions` | Pairs that might be the same person |
| POST | `/api/people/merge` | `{"into":1,"from":[2,3]}`; recorded for unmerge and undo |
| POST | `/api/people/not-same` | `{"a":1,"b":2}`: keep apart from now on |
| GET | `/api/people/merges?id=1` | People merged into this one that can be taken out again |
| POST | `/api/people/unmerge` | `{"merge":5}`: separate them again (and keep them apart) |
| POST | `/api/person`, `/api/event` | `{"id":1,"name":"Name"}` |
| POST | `/api/face-reassign` | `{"face_id":1,"person_id":0,"name":"Name"}`; 0 creates cluster |
| POST | `/api/tag` | `{"hash":"...","name":"...","remove":false}`: add or remove one tag on one item (same rules as `/api/tags/edit`) |
| GET / POST | `/api/undo` | GET: the label of the latest edit; POST: take it back. Returns `label` and `next` |
| POST | `/api/face/remove` | `{"face_id":7}`: *Not a face*. The face leaves its person and is remembered by picture and box (IoU > 0.5) so re-analysis skips it. Undoable |
| GET | `/api/edit/tools` | `{"enhance":bool,"cutout":bool}`: which editor AI models are installed |
| POST | `/api/edit/enhance?scale=1\|2\|4` | Body: the picture's bytes (PNG or JPEG). Real-ESRGAN at any input size: worked on at up to 3 MP, then resized to `scale` × the input (1 = same size); refused if the result would pass 64 MP. Returns a PNG, or `{"error":"Stopped"}` (400) when stopped |
| GET | `/api/edit/estimate?w=4032&h=3024&scale=2` | `{"ok","tiles","seconds"}` for that Enhance, or `ok:false` when too large |
| GET | `/api/edit/progress` | `{"running","kind","done","total","seconds","stopping"}` of the AI tool running now |
| POST | `/api/edit/stop` | Stop the running Enhance or Remove background within about a second. `{"stopping":bool}` |
| POST | `/api/edit/cutout` | Body: picture bytes. BiRefNet-lite background removal. Returns an RGBA PNG; stoppable. One AI tool runs at a time |
| POST | `/api/edit/save?hash=...&ext=jpg\|png&suffix=edited` | Body: the finished JPEG or PNG (up to 400 MB, not JSON). Written as a new file beside the original (`name (edited).ext`, never replacing a file), with the original's EXIF and orientation 1; in a Photos/Photo Booth library or unwritable folder, under *Pictures/Tags edits*. With `to=chosen`, writes instead to the path the user just picked in the app's Save dialog (taken once; the page never names a path). Returns `path`, `name`, `indexed` |
| POST | `/api/edit/copy[?hash=...]` | Puts a picture on the system clipboard as an image. Body: PNG bytes (the edited picture); or an empty body with `hash`, which copies that item's original file. Returns `width`, `height` |
| POST | `/api/hidden/scan` | `{"hashes":[...]}`, or `{"filter":{...}}` for everything a search finds: check them for hidden content in the background |
| GET | `/api/hidden/progress`, `/api/hidden/summary` | The running scan; `checked`, `flagged` and `left` |
| GET | `/api/hidden/result?hash=...` | The stored verdict: `likelihood`, `verdict`, `methods`, `checked`; `null` if not checked |
| POST | `/api/hidden/stop` | Stop the running scan |
| GET | `/api/video/tools`, `/api/video/progress` | Whether the video editor can run and with which encoder; the running export |
| POST | `/api/video/info`, `/api/video/proxy` | `{"hash":...}`: size, frame rate, sound, duration and whether the window can play it; make a playable copy for the preview |
| GET | `/api/video/strip?hash=...&n=8&h=72` | Filmstrip of `n` frames, `h` pixels high (JPEG) |
| POST | `/api/video/export`, `/api/video/stop` | `{"recipe":{...}}`: save the edit as a new video; stop it |
| GET | `/api/update` | Update state, versions and download progress |
| POST | `/api/update/check`, `/api/update/restart` | Check now; restart into a downloaded update |
| POST | `/api/inspect` | `{"hash":...}`: hidden-content check of one file, read only. Returns `kind`, `size`, `verdict`, `likelihood` (0–1), `lsb`, `findings` (`level`, `title`, `detail`, `offset`, `length`, `ext`), `scanned`, `limits` |
| POST | `/api/inspect/extract` | `{"hash","offset","length","ext","dir"}`: copy that byte range into a new file in `dir` and show it in Finder |
| POST | `/api/trash` | `{"hashes":[...],"paths":[...],"execute":false}`: every present copy of the items (or just the given paths). Without `execute`, the plan: `files` (`path`, `hash`, `size`), `bytes`, `protected` (inside a Photos library, never touched). With `execute:true`, moves them to the system Trash and forgets them: `trashed`, `failed` |
| POST | `/api/verify` | Rehash indexed path and compare expected hash |
| POST | `/api/retry-ai` | Requeue failed AI tasks or specified hash |
| POST | `/api/organize` | Selected hashes, existing absolute destination, unified/categorized, copy/move, device_marker, execute flag |
| GET | `/api/dirs?path=...` | List accessible child directories (fallback folder browser) |
| POST | `/api/reveal` | `{"path":"..."}`: show an indexed file in Finder |
| GET | `/api/errors` | `{files:[{path,protected,message,updated}], analysis:[{hash,path,message}], ignored}` |
| POST | `/api/errors/retry` | `{"path":...}`, `{"hash":...}`, `{"files":true}` or `{"analysis":true}`, then scans |
| POST | `/api/errors/ignore` | `{"path":...}` (add `"undo":true` to stop ignoring) |
| POST | `/api/privacy` | Open macOS Privacy & Security → Full Disk Access |
| GET | `/api/autostart` | `{"on": bool}`: whether Tags opens at login |
| POST | `/api/autostart` | `{"action":"install"}` or remove |
| POST | `/api/stop` | Quit the app |

Example search JSON:

```json
{"q":"wedding","kind":"image","from":"2025-01-01","to":"2026-12-31","min_mb":1,"sort":"newest","offset":0,"limit":80}
```

Example organization preview (replace hash and destination with actual values):

```json
{"hashes":["64-character-blake3-hash"],"destination":"/absolute/target","mode":"unified","operation":"copy","device_marker":false,"execute":false}
```

Do not execute an organization request until the user has reviewed the plan. Errors are returned as JSON with an `error` property. The API is unversioned at this preview stage; schema and endpoints can change.
