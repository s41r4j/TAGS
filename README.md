# Tags

Version 0.0.2. See [CHANGELOG.md](CHANGELOG.md) for everything it does, the hashes it uses and the checksums of its models.

**Images and videos indexer.** A private, local library for the photos and videos already on your computer. Tags reads your folders where they are, recognises what's in each picture, groups faces and moments, finds duplicates, and lets you search all of it, without uploading anything and without moving a single file unless you ask.

Tags is a native app written in Rust. It opens in its own window, keeps indexing in the background when you close it, and never opens a network port.

![The Tags library](docs/screenshots/1-library.png)

More in [`docs/screenshots`](docs/screenshots): search, the photo and video viewer, people, events and settings.

**Website:** [s41r4j.github.io/TAGS](https://s41r4j.github.io/TAGS/), with a [live demo](https://s41r4j.github.io/TAGS/demo.html) you can search in the browser and a 52-second film. The site is plain HTML in [`site/`](site) and is published by `.github/workflows/pages.yml`; the film is a HyperFrames project in [`promo/`](promo).

## Download

Ready-made builds for **macOS** (Apple Silicon), **Windows** (x64) and **Linux** (x64 and arm64), each with its AI models inside, are on the [Releases](https://github.com/s41r4j/TAGS/releases/latest) page and the [website](https://s41r4j.github.io/TAGS/download.html). They aren't signed yet: on macOS right-click Tags.app and choose *Open* the first time; on Windows choose *More info*, then *Run anyway*; on Linux extract the archive and run `./install.sh`.

## Build it yourself

You need Rust (`rustup`), plus:

- **macOS** (Apple Silicon): the Xcode command line tools.
- **Windows** (x64): Git for Windows (run the scripts in Git Bash) and the Visual Studio C++ build tools. The window uses Microsoft Edge WebView2, built into Windows 10 and 11.
- **Linux** (x64 or arm64): `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libdbus-1-dev pkg-config` on Debian and Ubuntu (22.04 or later), or the same packages on your distribution.

```bash
git clone https://github.com/s41r4j/TAGS.git Tags && cd Tags
./scripts/setup.sh              # downloads and verifies the AI models, ONNX Runtime and ffmpeg (~760 MB, once)
cargo run --release             # opens Tags straight from the build
```

To make the package you'd hand to someone else:

| System | Command | Result |
| --- | --- | --- |
| macOS | `./scripts/bundle_macos.sh` | `dist/Tags.app` (`--link-assets` for a quick bundle that points at `./assets`) |
| Windows | `./scripts/bundle_windows.sh` | `dist/Tags-windows-x64/Tags.exe` and its `.zip` |
| Linux | `./scripts/bundle_linux.sh` | `dist/Tags-linux-<arch>/` with `install.sh`, and its `.tar.gz` |

`python3 scripts/smoke_test.py --exe <app> --assets <assets>` checks a build end to end: it indexes five demo photos and a short video, then checks the tags, a face, the text read and the video. The Release workflow runs it on every system.

Releases are automatic. Every push to `main` that changes the app runs `.github/workflows/release.yml`: it builds FFmpeg from source (LGPL, `scripts/build_ffmpeg.sh`), builds and checks the four packages, and publishes them as the release for the version in `Cargo.toml` (`v0.0.2` now), replacing that release's files if it already exists. Raise the version to start a new release. You can also run it by hand from the Actions tab. The download links stay the same: `https://github.com/s41r4j/TAGS/releases/latest/download/<file>`, with the files `Tags-macos-arm64.zip`, `Tags-windows-x64.zip`, `Tags-linux-x64.tar.gz` and `Tags-linux-arm64.tar.gz`.

Tags opens and asks for a folder. Choose one (your Pictures folder is a good start) and it starts at once: files are found in a second or two, appear in the library as they are read, and tags and faces follow.

On a Mac, closing the window doesn't stop Tags; click its Dock icon to bring it back, and quit with **⌘Q**. On Windows and Linux, closing the window quits; the shortcuts use **Ctrl** where a Mac uses ⌘. Turn on **Open Tags at login** in Settings to keep your library current.

`setup.sh` also supports Linux x86-64. On other platforms supply ONNX Runtime 1.22, ffmpeg and ffprobe with `scripts/prepare_assets.py`.

## What it does

| | |
|---|---|
| **Instant search** | Press **⌘T**, **⌘K** or **⌘F** (Ctrl-T or Ctrl-K elsewhere) anywhere, or click the search bar. People, tags, events and photos appear as you type, each keystroke answered in under 10 ms even on a 100,000-item library. Enter opens the top hit; Shift-Enter shows every result. The last 4 searches are offered, each removable. |
| **Text in pictures** | Tags reads the words in screenshots, signs, receipts and documents in the background (PP-OCRv6, on this computer) and search finds them, without adding them as tags. The viewer shows the text read, with *Copy text*. |
| **Library** | Justified photo wall grouped by month, infinite scroll, full-screen viewer with keyboard navigation. Videos play in place. Thumbnails are stored at index time, so a screenful appears in about 20 ms. |
| **Tags** | On-device AI tags each photo from a 540-subject vocabulary (beach, wedding, pizza, gift box, chat messages, receipt…) with broader tags implied (cat implies pet), cross-checked against the face detector and the measured colours. Colours, file types (JPEG, PNG, GIF…) and places (offline, from GPS) are tags too, and so is the scene: **indoors / outdoors**, **people / place / object / animal photo** (or **graphic**), orientation, how many people, and morning / afternoon / evening / night. People get detail too when the photo clearly shows it: what they're doing (*person riding a horse*, *performer on stage*, *audience*), who they are (*athlete*, *chef*, *musician*) and what they wear (*hard hat*, *graduation gown*). Search knows synonyms (*outside* finds outdoors). Edit tags on one picture or many: removed tags stay removed. |
| **People** | Faces are found and grouped by person across photos and videos. Name someone once and their photos become searchable by name. Drag one face onto another to merge, *Same as…*, *Unmerge…*, and suggestions for likely matches. In a group photo the person is ringed. |
| **Events** | Photos taken close together, by the same camera and in the same place, become events named from their content. Rename any event. |
| **Duplicates** | Byte-identical copies are recognised wherever they are stored; near-duplicates and look-alikes appear under *Looks similar*. |
| **Formats** | JPEG, PNG, WebP, GIF, TIFF, AVIF and common video formats everywhere; on a Mac also HEIC (iPhone), ProRAW/DNG and camera RAW (CR2, CR3, NEF, ARW, RAF, ORF, RW2…) through macOS's own decoder. |
| **Organize** | Copy or move selected items into one folder, or People and Non-people folders, with a preview first. Nothing is overwritten; moves are verified byte for byte. |
| **Viewer** | Smooth, map-like zoom: the mouse wheel zooms in eased steps and the trackpad pinch follows your fingers, around the pointer over the picture; the page scrolls everywhere else. Right-click to copy the picture, edit, show in Finder, copy its path or move it to the Trash. The original loads in the background for full sharpness. Quality badges (8K / 4K / Full HD / HD / SD), camera and file details, place and photos taken nearby. Click a colour to copy it as Hex, RGB, HSL or a name. Faces can be merged (*Same as…* or drag one onto another), moved, or removed with **Not a face** (posters, statues). |
| **Photo editor** | **E** or *Edit*: exposure, contrast, highlights, shadows, warmth, tint, sharpness, grain, vignette, blur; 11 filters; crop, rotate, flip and straighten; pen, boxes, arrows and pixelating *Hide area*; AI **Enhance** at same size, ×2 or ×4 for any picture (Real-ESRGAN, 4.8 MB) with a time estimate, progress, **Stop** and a Strength slider, and **Remove background** (BiRefNet-lite), on this Mac. Smooth zoom with a sharp preview. Right-click for everything: **Copy picture** (⌘C), **Save copy** (⌘S), **Save as…** (⇧⌘S), undo, compare, zoom, rotate, flip, Auto, Enhance and Remove background. Saves a new full-resolution copy beside the original (or where you choose), keeping its EXIF. The original is never written to. |
| **Hidden-content check** | Experimental, off by default (Settings). Checks one photo or video on request for data after the picture, embedded archives, documents or programs, unusual chunks and evened-out pixel bits, gives a likelihood and lets you extract what it finds. |
| **Move to Trash** | ⌘⌫ in the viewer or on a selection, or one copy under *Stored at*. Always asks first, then uses the system Trash on macOS, Windows and Linux, so everything can be put back. Files inside a Photos library are never touched. |
| **Undo** | ⌘Z takes back tag edits, merges and moved faces, newest first. |
| **Appearance** | Graphite (default), Ink, Forest and Paper themes in Settings. Each sidebar section can be shown, shown on hover, or hidden behind *More*. |
| **Indexing queue** | Click the status card in the sidebar (or press **⌘J**) to see the pipeline live: files found, files waiting to be read and tagged, what is being worked on right now, what is next, what just finished, the pace and the time left. Pause and resume from there. |
| **Gentle on your computer** | One background worker that pauses when other programs keep the CPU busy or memory is under pressure, and watches your folders for changes. |

## How it works

Indexing runs in three stages, each finishing its queue before the next starts, so the library fills quickly and the order is always the same:

1. **Find.** Walk the folders in name order and look only at names, sizes and dates. Unchanged files are skipped; new and changed ones join a queue kept in the database (so it survives a restart). This is cheap, so it starts the moment a folder is added or a change is seen, and is never held back for CPU.
2. **Read.** Several files at once (half your cores, up to 6): content hash, metadata, thumbnail. Each item appears in the library as soon as it is read.
3. **Tag.** On-device AI, one item at a time with several threads.

```mermaid
flowchart TD
    A[Your folders] --> B[Find: names and sizes, sorted]
    B -->|unchanged| X[Marked seen]
    B -->|new or edited| Q[(Queue)]
    Q --> C[Read in parallel: BLAKE3 hash]
    C -->|already known| D[Link the new path to the existing item]
    C -->|new| E[EXIF and video metadata, frames, thumbnail]
    E --> F[Perceptual hash, colour palette, fingerprint]
    F --> G[SQLite index, searchable at once]
    G --> H[Tag: SigLIP 2 tags, YuNet faces, SFace identities]
    H --> I[People, events, implied tags]
```

**Models, all running locally on the CPU through ONNX Runtime**

| Model | Job |
|---|---|
| [SigLIP 2 base/16-224](https://huggingface.co/google/siglip2-base-patch16-224) | Image embeddings for tags and visual similarity. Label vectors are precomputed (`assets/models/labels.json`), so the 1.1 GB text model never ships. Labels are ranked against their average score on everyday photos, so specific labels beat ones that match everything. |
| [YuNet](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet) | Face boxes and landmarks |
| [SFace](https://github.com/opencv/opencv_zoo/tree/main/models/face_recognition_sface) | Face identity embeddings for grouping people |
| SigLIP 2 scene vectors (`assets/models/scene.json`) | Indoors/outdoors, people/place/object/animal photo and photo-vs-graphic, from the same image embedding (no extra model) |
| [PP-OCRv6 small](https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx) detection and recognition | Reads the text in pictures for search (18,708-character dictionary in `assets/models/ocr_dict.json`) |
| [Real-ESRGAN General x4v3](https://github.com/xinntao/Real-ESRGAN) | Editor: Enhance, only when clicked |
| [BiRefNet-lite](https://github.com/ZhengPeng7/BiRefNet) | Editor: Remove background, only when clicked |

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

**Faces** match OpenCV's reference YuNet + SFace pipeline: box overlap 0.98 and identity agreement 0.99 at the same resolution. Each face is re-detected in a close crop before recognition, which raised identity agreement with the full-resolution reference from 0.86 to 0.95 on large photos. On LFW's 6,000 standard pairs SFace reaches 99.43%; AuraFace (ArcFace ResNet-100) was tested and scored 99.35%, and lower on a hand-labelled personal library, so SFace stays. Faces under 40 px aren't used for identity.

**Indexing**: about 0.6 s per photo for tags and faces together on a laptop-class CPU core.

**Scene tags**: indoors/outdoors 97.2% right on 285 SUN397 scene photos (the closest 1.8% are left untagged); people/place/object/animal photo 93.7% on 1,216 benchmark photos; 0.25% of photos mistaken for graphics.

**Editor AI**: Enhance works at up to 3 MP and resizes to the chosen size: about 43 s for a 12 MP photo at same size or ×2. It sharpens edges and lettering clearly but smooths fine texture, hence the Strength slider (PSNR on 4× shrunk photos 22.70 dB vs 22.97 dB bicubic, which penalises invented detail). Remove background takes 7.5 to 10 s at 1024 px on the CPU. Both can be stopped mid-run. Core ML was measured slower than the CPU for Enhance (186–220 ms vs 159 ms per tile).

## Privacy

- Everything runs on your computer. Tags makes no network requests while it runs.
- There is no server: the window talks to the Rust process over a private in-process `tags://` scheme, so nothing listens on a network port. Pages are served with a restrictive content security policy.
- The index, thumbnails and names live in `~/.tags` (override with `--data` or `TAGS_DATA`). A library from an earlier version is moved there automatically on first launch. Back it up to keep your tags and names. Delete it to start over.
- Face groups are for organizing your own photos. They are not identity verification.

## Commands

```bash
tags                          # open the app (a second launch brings the running one forward)
tags --hidden                 # start indexing with the window hidden (used at login)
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
src/main.rs         CLI, single instance, startup
src/app.rs          Native window (tao + wry), menus, tags:// scheme, folder picker
src/api.rs          The app's API and video streaming, independent of transport
src/worker.rs       Find, read and tag stages, queue progress, resource governor, change watching
src/media.rs        EXIF, ffprobe/ffmpeg, frame sampling, previews
src/ai.rs           ONNX models, calibrated tag selection, face detection and refinement, captions
src/db.rs           SQLite schema, full-text search, stats, people and events
src/events.rs       Time, device and location event grouping
src/fingerprint.rs  BLAKE3, perceptual hash, palette, colour names, compact vectors
src/edits.rs        Tag edits, merges and unmerges, removed faces, undo history
src/tools.rs        Editor AI (Enhance, Remove background), saving copies, hidden-content check
src/places.rs       Offline place names (GeoNames)
src/vocab.rs        The tag vocabulary and broader tags
src/scene.rs        Scene tags: indoors/outdoors, photo subject, people details, orientation, people count, time of day
src/ocr.rs          Reading the text in pictures (PP-OCRv6 detection and recognition) for search
src/organize.rs     Previewed, verified copy and move; Move to Trash
ui/                 The interface (HTML, CSS, JS, Geist font), compiled into the binary
packaging/macos/    App icon source
scripts/setup.sh    Fetch and verify runtime assets (pinned URLs and SHA-256)
scripts/bundle_macos.sh  Build dist/Tags.app
scripts/            Asset preparation, label precompute, packaging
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

Update the `labels.json` checksum in `scripts/setup.sh` afterwards. The scene vectors are made the same way, with `python3 scripts/precompute_scene.py --models <folder with the text model>` (prompts and measurements are in the script); update the `scene.json` checksum too, and bump `VERSION` in `src/scene.rs` so existing libraries are re-tagged.

## Known limits

- Video analysis samples 5 frames (3 to 9 in Settings), so brief moments can be missed. Full scene detection is a later step.
- Natural-language search by meaning ("dog on a beach at sunset") isn't exposed yet; search uses tags, names and metadata.
- *Looks similar* scans vectors (about 200 ms at 100,000 items). It loads beside the viewer, but very large libraries will want a vector index.
- Windows and Linux builds pass the same end-to-end check as the Mac on GitHub's machines (indexing, AI tags, faces, text, video), but have had less everyday use. HEIC and camera RAW need macOS; elsewhere Tags reads what ffmpeg can.
- Builds aren't signed yet, so macOS and Windows warn the first time you open Tags.
- Stored thumbnails take about 40 KB per item (4 GB per 100,000) in the data folder.
- Face grouping can merge look-alikes or split one person across very different photos. Use *Move to…*, *Same as…* or *Not a face* in the viewer to correct it.
- Scene tags judge the whole picture: a place that is mostly one thing (an aquarium, a cockpit) can be called a people, object or animal photo.
- Remove background treats things in front of the subject (bars, fences) as background. The editor draws on a canvas, so pictures past about 60 MP may be slow; animated GIFs are saved as one frame.
- Text reading is reliable on screenshots and documents (98% of words) and receipts (95%), weaker on curved or stylised street text (about half) and handwriting.
- The hidden-content check can't see hiding inside JPEG compression (steghide, F5, OutGuess) or inside video frames.
- Moving files is verified but isn't a multi-file transaction. Prefer copying until you trust the result.

## Licences

See `THIRD_PARTY.md`. Tags' own source has no licence chosen yet.
