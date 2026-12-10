# App API overview

The interface runs in the app's own window and reaches the Rust process over a private `tags://` scheme (`http://tags.localhost` on Windows and Linux) handled in-process by `src/api.rs`. Nothing listens on a network port, so no session token or Host check is needed: only the app's own web view can make these requests. Responses carry a restrictive content security policy. JSON bodies are capped at 1 MiB; the editor routes under `/api/edit/` take raw picture bytes instead.

Window actions that need the operating system (the folder picker, dragging and zooming the window, quitting) go through the web view's IPC channel instead: `window.ipc.postMessage(JSON.stringify({id, cmd}))`, answered with `window.__native(id, value)`.

| Method | Route | Purpose |
|---|---|---|
| GET | `/api/status` | Worker phase, CPU/RAM, counters (live assets, images, videos, duplicates, bytes, people, events, errors, queued files), AI and video tool presence, data folder, version |
| GET | `/api/queue` | Live pipeline: discovery progress, files waiting to be read (next 40, with kinds and total size), items waiting for AI, what is being worked on, recently finished items with timings and errors, pace per stage |
| GET / POST | `/api/config` | Read/update recognized configuration keys |
| POST | `/api/scan`, `/api/pause` | Request scan; pause/resume with `{"paused":true}` |
| POST | `/api/search` | Filter JSON including q, kind, color, device, dates, size/duration bounds, min dimensions, person/event ID, codec, tag, `near` (a hash: items within about 1 km of it), sort, offset, limit, duplicate/missing flags. With a person, each item also has `focus` (that person's face box, 0–1) and `faces` (faces in the picture) |
| GET | `/api/detail?hash=...` | Asset metadata, current/missing paths, tags (with source: `ai`, `user`, `color`, `format`, `place`, `metadata`, `event-inferred`), face assignments, history |
| GET | `/api/metadata?hash=...` | Read from the file now: path, name, format, dates and camera details (lens, aperture, shutter, ISO…) |
| GET | `/api/preview?hash=...` | JPEG preview (480 px; `size=large` for 1600 px); optional `frame` or `face` id for a square face crop. Falls back to the saved thumbnail when the original can't be read. Browser-cacheable. |
| GET | `/api/file?hash=...` | Streams an indexed video (HTTP Range) or image (up to 256 MB, for full-resolution zoom) |
| GET | `/api/suggest?q=...` | Instant search: matching named people, tags, events and up to 24 items in one response |
| GET | `/api/tags` | Most used tags (AI, user, event, file type and place) across files still on disk; file types last |
| GET | `/api/tags/common?hashes=h1,h2` | Tags on the given items, each with how many carry it and its source |
| GET | `/api/tags/vocabulary` | Every label the AI knows plus tags already in use, for autocomplete |
| POST | `/api/tags/edit` | `{"hashes":[...],"add":[...],"remove":[...]}`: removing takes any tag off and remembers it, adding makes a user tag. Returns `undo` (the label ⌘Z would undo) |
| GET | `/api/colors` | Measured colours with how many items show each |
| GET | `/api/similar?hash=...` | Approximate media candidates using pHash and/or vector cosine |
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
| POST | `/api/edit/enhance?scale=2` | Body: the picture's bytes (PNG or JPEG). Real-ESRGAN ×2 or ×4 (inputs up to 2.1 MP or 1 MP). Returns a PNG |
| POST | `/api/edit/cutout` | Body: picture bytes. BiRefNet-lite background removal. Returns an RGBA PNG |
| POST | `/api/edit/save?hash=...&ext=jpg\|png&suffix=edited` | Body: the finished JPEG or PNG (up to 400 MB, not JSON). Written as a new file beside the original (`name (edited).ext`, never replacing a file), with the original's EXIF and orientation 1; in a Photos/Photo Booth library or unwritable folder, under *Pictures/Tags edits*. Returns `path`, `name`, `indexed` |
| POST | `/api/inspect` | `{"hash":...}`: experimental hidden-content check of one file, read only. Returns `kind`, `size`, `verdict`, `likelihood` (0–1), `lsb`, `findings` (`level`, `title`, `detail`, `offset`, `length`, `ext`), `scanned`, `limits` |
| POST | `/api/inspect/extract` | `{"hash","offset","length","ext","dir"}`: copy that byte range into a new file in `dir` and show it in Finder |
| POST | `/api/verify` | Rehash indexed path and compare expected hash |
| POST | `/api/retry-ai` | Requeue failed AI tasks or specified hash |
| POST | `/api/organize` | Selected hashes, existing absolute destination, unified/categorized, copy/move, device_marker, execute flag |
| GET | `/api/dirs?path=...` | List accessible child directories (fallback folder browser) |
| POST | `/api/reveal` | `{"path":"..."}`: show an indexed file in Finder |
| GET | `/api/errors` | `{files:[{path,protected,message,updated}], analysis:[{hash,path,message}], ignored}` |
| POST | `/api/errors/retry` | `{"path":...}`, `{"hash":...}`, `{"files":true}` or `{"analysis":true}`, then scans |
| POST | `/api/errors/ignore` | `{"path":...}` (add `"undo":true` to stop ignoring) |
| POST | `/api/privacy` | Open macOS Privacy & Security → Full Disk Access |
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
