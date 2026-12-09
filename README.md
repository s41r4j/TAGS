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
| **Library** | A justified photo wall grouped by month, infinite scroll, and a full-screen viewer with keyboard navigation. Videos play in place. |
| **Search** | One box for tags, people's names, events, cameras, dates, colours and file names. Filters for type, colour, orientation, dates, size, duration, resolution and codec. |
| **Tags** | On-device AI suggests tags from a vocabulary of 146 everyday subjects (beach, wedding, pizza, milky way, airplane window…), calibrated with the model's own probabilities. Broader tags are implied automatically (cat implies pet). Add your own tags in the viewer. |
| **People** | Faces are detected and grouped by person across photos and videos. Name someone once and every photo of them becomes searchable by name. Fix a wrong match from the viewer. |
| **Events** | Photos taken close together, by the same camera and in the same place, are grouped into events and named from their content (Wedding, Food, Lake…). Rename any event. |
| **Duplicates** | Byte-identical copies are recognised wherever they are stored. Near-duplicates (resized or re-saved) and look-alikes appear under *Looks similar* in the viewer. |
| **File history** | Moved or deleted files keep their tags and history. |
| **Organize** | Copy or move selected items into one folder, or into People and Non-people folders. You always see the plan first, nothing is overwritten, and moves are verified byte-for-byte before the original is removed. |
| **Gentle on your computer** | One background worker that pauses when the CPU is busy or memory is low, releases the AI models when idle, and watches your folders for changes. |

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
| [SigLIP 2 base/16-224](https://huggingface.co/google/siglip2-base-patch16-224) | Image embeddings for tags and visual similarity. Label vectors are precomputed (`assets/models/labels.json`), so the 1.1 GB text model never ships. Scores are turned into probabilities with SigLIP 2's own learned scale and bias. |
| [YuNet](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet) | Face boxes and landmarks |
| [SFace](https://github.com/opencv/opencv_zoo/tree/main/models/face_recognition_sface) | Face identity embeddings for grouping people |

Optional captions can come from a bundled SmolVLM (llama.cpp), a local Florence-2 service, or an OpenAI-compatible endpoint you choose. Captions are off by default, and remote endpoints need explicit consent and HTTPS.

**Measured on the test library** (67 files, Linux x86-64 CPU): about 0.6 s per photo for tags and faces together; 63 unique items fully analysed in about 35 s.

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
src/ai.rs           ONNX models, calibrated tag selection, face alignment, captions
src/db.rs           SQLite schema, full-text search, stats, people and events
src/events.rs       Time, device and location event grouping
src/fingerprint.rs  BLAKE3, perceptual hash, palette, compact vectors
src/organize.rs     Previewed, verified copy and move
ui/                 The interface (HTML, CSS, JS, fonts), compiled into the binary
scripts/setup.sh    Fetch and verify runtime assets (pinned URLs and SHA-256)
scripts/            Asset preparation, label precompute, packaging, schema test
docs/               API reference and validation plan
```

## Checks

```bash
cargo test --release           # 7 unit tests: tag selection, calibration, EXIF quirks, hashes, events
python3 scripts/check_schema.py
node --check ui/app.js
```

Verified for this version: release build with AI and core-only build, all tests, schema check, and an end-to-end run with the real models on 67 photos and videos (EXIF dates, events, duplicates, a corrupt file, video playback, face grouping across a photo and a video of the same person).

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
- Similarity search scans vectors in SQLite, which is fine for tens of thousands of items. Very large libraries will want a vector index.
- Face grouping can merge look-alikes or split one person across very different photos. Use *Change* in the viewer to correct it.
- Moving files is verified but isn't a multi-file transaction. Prefer copying until you trust the result.

## Licences

See `THIRD_PARTY.md`. Tags' own source has no licence chosen yet.
