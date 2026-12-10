# Tags

**Images and videos indexer.** A private, local library for the photos and videos already on your computer. Tags reads your folders where they are, recognises what's in each picture, groups faces and moments, finds duplicates, and lets you search all of it, without uploading anything and without moving a single file unless you ask.

Tags is a single Rust program. It runs quietly in the background and shows its interface in your browser at a private local address.

![The Tags library](docs/screenshots/1-library.png)

More in [`docs/screenshots`](docs/screenshots): search, the photo and video viewer, people, events and settings.

## Quick start (macOS on Apple Silicon)

You need Rust (`rustup`) and the Xcode command line tools. Nothing else is installed on your system.

```bash
cd Tags
./scripts/setup.sh          # downloads and verifies the AI models, ONNX Runtime and ffmpeg (~470 MB, once)
cargo run --release         # builds Tags and opens it in your browser
```

The first build takes a few minutes. Tags then opens in your browser and asks for a folder. Choose one (your Pictures folder is a good start) and it starts indexing straight away. Photos appear as they are read, and tags and faces follow within seconds per photo.

Closing the tab doesn't stop Tags. Use **Settings, Quit Tags** to stop it, or **Open Tags at login** to keep it running.

`setup.sh` also supports Linux x86-64. On other platforms supply ONNX Runtime 1.22, ffmpeg and ffprobe with `scripts/prepare_assets.py`.

## What it does

| | |
|---|---|
| **Instant search** | Press **Control-T** (Mac) or **Ctrl/⌘-K** anywhere, or click the search bar. People, tags, events and photos appear as you type, each keystroke answered in under 10 ms even on a 100,000-item library. Enter opens the top hit; Shift-Enter shows every result. |
| **Library** | Justified photo wall grouped by month, infinite scroll, full-screen viewer with keyboard navigation. Videos play in place. Thumbnails are stored at index time, so a screenful appears in about 20 ms. |
| **Tags** | On-device AI tags each photo from a 166-subject vocabulary (beach, wedding, pizza, milky way, chat messages, receipt…) with broader tags implied (cat implies pet). Add your own tags in the viewer. |
| **People** | Faces are found and grouped by person across photos and videos. Name someone once and their photos become searchable by name. Fix a wrong match from the viewer. |
| **Events** | Photos taken close together, by the same camera and in the same place, become events named from their content. Rename any event. |
| **Duplicates** | Byte-identical copies are recognised wherever they are stored; near-duplicates and look-alikes appear under *Looks similar*. |
| **Formats** | JPEG, PNG, WebP, GIF, TIFF, AVIF and common video formats everywhere; on a Mac also HEIC (iPhone), ProRAW/DNG and camera RAW (CR2, CR3, NEF, ARW, RAF, ORF, RW2…) through macOS's own decoder. |
| **Organize** | Copy or move selected items into one folder, or People and Non-people folders, with a preview first. Nothing is overwritten; moves are verified byte for byte. |
| **Appearance** | Graphite (default), Ink, Forest and Paper themes in Settings. |
| **Gentle on your computer** | One background worker that pauses when the CPU is busy or memory is low and watches your folders for changes. |

## How it works

```mermaid
flowchart TD
    A[Your folders] --> B[Discover files and changes]
    B -->|new or edited| C[BLAKE3 content hash]
    C -->|already known| D[Link the new path to the existing item]
    C -->|new| E[Read EXIF and video metadata, sample frames]
    E --> F[Perceptual hash, colour palette, fingerprint]
    F --> G[SQLite index, searchable at once]
    G --> H[Background AI: SigLIP 2 tags, YuNet faces, SFace identities]
    H --> I[People, events, implied tags]
```

**Models, all running locally on the CPU through ONNX Runtime**

| Model | Job |
|---|---|
| [SigLIP 2 base/16-224](https://huggingface.co/google/siglip2-base-patch16-224) | Image embeddings for tags and visual similarity. Label vectors are precomputed (`assets/models/labels.json`), so the 1.1 GB text model never ships. Scores become probabilities with SigLIP 2's own learned scale and bias; the selection rule was tuned on the benchmark below. |
| [YuNet](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet) | Face boxes and landmarks |
| [SFace](https://github.com/opencv/opencv_zoo/tree/main/models/face_recognition_sface) | Face identity embeddings for grouping people |

Optional captions can come from a bundled SmolVLM (llama.cpp), a local Florence-2 service, or an OpenAI-compatible endpoint you choose. Captions are off by default, and remote endpoints need explicit consent and HTTPS.

## Measured

**Search speed** on a synthetic 100,000-item library (1 million tags, 39,000 faces), over HTTP on one CPU core:

| Request | Time |
|---|---|
| Library page, any sort | 3 ms |
| Text search ("beach", "wedding", "iphone 2019") | 4 to 9 ms |
| Tag, person, event, colour and date filters | 1 to 23 ms |
| Instant-search suggestions | 4 to 9 ms |
| A page of 30 thumbnails | 23 ms (1.5 s when decoded from originals) |

**Tag accuracy** on 522 labelled photos from public benchmarks (SUN397 scenes, Food-101, Oxford pets, WebSight screenshots, CORD receipts): the best tag is correct 90.4% of the time, a correct tag is shown for 95.4%, and no photo is left untagged (about 2 tags each).

**Faces** match OpenCV's reference YuNet + SFace pipeline: box overlap 0.98 and identity agreement 0.99 at the same resolution. Each face is re-detected in a close crop before recognition, which raised identity agreement with the full-resolution reference from 0.86 to 0.95 on large photos. Faces in the same picture are never merged, and faces under 40 px aren't used for identity.

**Indexing**: about 0.6 s per photo for tags and faces together on a laptop-class CPU core.

## Privacy

- Everything runs on your computer. Tags makes no network requests while it runs.
- The interface listens on `127.0.0.1` only, behind a random session token, with strict Host checks, no CORS and a restrictive content security policy.
- The index lives in your user data folder (`tags doctor` prints the path; on macOS it's under `~/Library/Application Support/`). Back it up to keep your tags and names. Delete it to start over.
- Face groups are for organizing your own photos. They are not identity verification.

## Commands

```bash
tags                          # same as `tags serve`
tags serve --headless         # run in the background without opening a browser
tags scan /path/to/photos     # set the folders for the next launch (or use Settings)
tags doctor                   # show data folder, assets and AI status
tags status                   # library counters as JSON
tags verify <hash>            # re-hash a file and compare with its fingerprint
tags autostart install|remove # open at login
tags --data DIR --assets DIR serve
```

Environment overrides: `TAGS_DATA`, `TAGS_ASSETS`, and `TAGS_API_KEY` for an optional caption endpoint. Without `--assets`, Tags looks for an `assets/` folder beside the program and in its parent folders, so `cargo run` inside this folder finds `./assets` on its own.

## Project layout

```text
src/main.rs         CLI, single-instance local server, API, video streaming
src/worker.rs       Folder discovery, change watching, scheduling
src/media.rs        EXIF, ffprobe/ffmpeg, frame sampling, previews
src/ai.rs           ONNX models, calibrated tag selection, face detection and refinement, captions
src/db.rs           SQLite schema, full-text search, stats, people and events
src/events.rs       Time, device and location event grouping
src/fingerprint.rs  BLAKE3, perceptual hash, palette, compact vectors
src/organize.rs     Previewed, verified copy and move
ui/                 The interface (HTML, CSS, JS, Geist font), compiled into the binary
scripts/setup.sh    Fetch and verify runtime assets (pinned URLs and SHA-256)
scripts/            Asset preparation, label precompute, packaging, schema test
docs/               API reference and validation plan
```

## Checks

```bash
cargo test --release           # search and triggers, tag selection, calibration, EXIF quirks, hashes, events
node --check ui/app.js
```

Verified for this version: release build with AI and core-only build, all tests, the 100,000-item speed benchmark, the 522-image tag benchmark, the OpenCV face comparison, and an end-to-end run with the real models on 67 photos and videos. Not yet run on macOS itself: the HEIC/RAW path is type-checked but untested on a Mac.

## Changing the tag vocabulary

Edit `LABELS` (and the `IMPLIED` pairs) in `src/ai.rs`, then regenerate the label vectors once with the text model:

```bash
python3 -m pip install onnxruntime numpy tokenizers
# download text_model.onnx, text_model.onnx_data and tokenizer.json into assets/models (see scripts/prepare_assets.py --models)
python3 scripts/precompute_labels.py --omit-text-tower
```

Update the `labels.json` checksum in `scripts/setup.sh` afterwards.

## Known limits

- Video analysis samples 5 frames (3 to 9 in Settings), so brief moments can be missed. Full scene detection is a later step.
- Natural-language search by meaning ("dog on a beach at sunset") isn't exposed yet; search uses tags, names and metadata.
- *Looks similar* scans vectors (about 200 ms at 100,000 items). It loads beside the viewer, but very large libraries will want a vector index.
- Control-T works on a Mac. On Windows and Linux browsers reserve Ctrl-T for a new tab, so use Ctrl-K there.
- Stored thumbnails take about 40 KB per item (4 GB per 100,000) in the data folder.
- Face grouping can merge look-alikes or split one person across very different photos. Use *Change* in the viewer to correct it.
- Moving files is verified but isn't a multi-file transaction. Prefer copying until you trust the result.

## Licences

See `THIRD_PARTY.md`. Tags' own source has no licence chosen yet.
