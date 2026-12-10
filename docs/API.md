# Local API overview

The Rust process binds to `127.0.0.1` on an ephemeral port, stores a session URL with a random fragment token and serves the embedded UI. The URL fragment is removed by the browser app after storing the token in per-tab session storage. Protected requests require `X-Indexer-Token: <token>`; preview GET uses a token query parameter for browser image loads. The server enforces an exact Host value. This is a private local API, not a public web service. No CORS. JSON bodies capped at 1 MiB.

| Method | Route | Purpose |
|---|---|---|
| GET | `/api/status` | Worker phase, CPU/RAM, counters (live assets, images, videos, duplicates, bytes, people, events, errors), AI and video tool presence |
| GET / POST | `/api/config` | Read/update recognized configuration keys |
| POST | `/api/scan`, `/api/pause` | Request scan; pause/resume with `{"paused":true}` |
| POST | `/api/search` | Filter JSON including q, kind, color, device, dates, size/duration bounds, min dimensions, person/event ID, codec, tags, sort, offset, limit, duplicate/missing flags |
| GET | `/api/detail?hash=...` | Asset metadata, current/missing paths, tags, face assignments, history |
| GET | `/api/preview?hash=...&token=...` | JPEG preview (480 px; `size=large` for 1600 px); optional `frame` or `face` id for a square face crop. Browser-cacheable. |
| GET | `/api/file?hash=...&token=...` | Streams an indexed video with HTTP Range support, for playback in the viewer. Videos only. |
| GET | `/api/suggest?q=...` | Instant search: matching named people, tags, events and up to 24 items in one response |
| GET | `/api/tags` | Most used descriptive tags (AI, user and event tags) across files still on disk |
| GET | `/api/similar?hash=...` | Approximate media candidates using pHash and/or vector cosine |
| GET | `/api/people`, `/api/events` | People with their clearest face crop and photo count; events with cover, time range and top tags |
| POST | `/api/person`, `/api/event` | `{"id":1,"name":"Name"}` |
| POST | `/api/face-reassign` | `{"face_id":1,"person_id":0,"name":"Name"}`; 0 creates cluster |
| POST | `/api/tag` | `{"hash":"...","name":"...","remove":false}`; only user tags removed |
| POST | `/api/verify` | Rehash indexed path and compare expected hash |
| POST | `/api/retry-ai` | Requeue failed AI tasks or specified hash |
| POST | `/api/organize` | Selected hashes, existing absolute destination, unified/categorized, copy/move, device_marker, execute flag |
| GET | `/api/dirs?path=...` | List accessible child directories |
| GET | `/api/errors` | Recent scan/setup errors |
| POST | `/api/autostart` | `{"action":"install"}` or remove |
| POST | `/api/stop` | Stop loopback service and background process |

Example search JSON:

```json
{"q":"wedding","kind":"image","from":"2025-01-01","to":"2026-12-31","min_mb":1,"sort":"newest","offset":0,"limit":80}
```

Example organization preview (replace hash and destination with actual values):

```json
{"hashes":["64-character-blake3-hash"],"destination":"/absolute/target","mode":"unified","operation":"copy","device_marker":false,"execute":false}
```

Do not execute an organization request until the user has reviewed the plan. Errors are returned as JSON with an `error` property. The API is unversioned at this preview stage; schema and endpoints can change.
