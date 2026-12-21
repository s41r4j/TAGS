<p align="center">
  <img src="site/assets/img/og.png" alt="Tags: every photo you own, found in a keystroke" width="100%" />
</p>

<h1 align="center">Tags</h1>

<p align="center">
  <b>A private photo and video library for your computer, and now your Android phone.</b><br />
  It recognises what's in every picture, reads the words in them, groups faces and finds duplicates.<br />
  All on your own device. Nothing is uploaded, ever.
</p>

<p align="center">
  <a href="https://github.com/s41r4j/TAGS/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/s41r4j/TAGS?label=release&color=e8d2a0" /></a>
  <a href="https://github.com/s41r4j/TAGS/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/s41r4j/TAGS/actions/workflows/ci.yml/badge.svg" /></a>
  <img alt="macOS, Windows, Linux, Android" src="https://img.shields.io/badge/runs%20on-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux%20%C2%B7%20Android-2b2b2e" />
  <a href="https://github.com/sponsors/s41r4j"><img alt="Sponsor" src="https://img.shields.io/badge/sponsor-%E2%99%A5-e5839f" /></a>
</p>

<p align="center">
  <a href="https://tags.s41r4j.in/download.html"><b>Download</b></a> ·
  <a href="https://tags.s41r4j.in/">Website</a> ·
  <a href="https://tags.s41r4j.in/demo.html">Live demo</a> ·
  <a href="https://tags.s41r4j.in/film.html">The film</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

![The Tags library](site/assets/img/app/library.jpg)

<table>
  <tr>
    <td width="33%"><img src="site/assets/img/app/search.jpg" alt="Instant search" /></td>
    <td width="33%"><img src="site/assets/img/app/viewer.jpg" alt="The viewer, with the tags Tags found" /></td>
    <td width="33%"><img src="site/assets/img/app/editor.jpg" alt="The photo editor" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Search as you type</sub></td>
    <td align="center"><sub>Tags found on the computer</sub></td>
    <td align="center"><sub>A real photo editor</sub></td>
  </tr>
</table>

<sub>Screenshots of Tags on macOS, indexing the free demo photos from the website (Unsplash).</sub>

## Download

| System | Download | Install |
| --- | --- | --- |
| **macOS** 11 or later, Apple Silicon | [Tags-macos-arm64.dmg](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-macos-arm64.dmg) | Open it and drag Tags to Applications. The first time, right-click Tags and choose **Open** |
| **Windows** 10 or 11, 64-bit | [Tags-Setup-windows-x64.exe](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-Setup-windows-x64.exe) | Run the installer (no administrator needed); if SmartScreen stops it, **More info** → **Run anyway** |
| **Linux** x64 | [Tags-linux-x64.AppImage](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-linux-x64.AppImage) or [.deb](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-linux-x64.deb) | AppImage: `chmod +x` it and run it. Debian or Ubuntu: `sudo apt install ./Tags-linux-x64.deb`. Needs WebKitGTK 4.1 (Ubuntu 22.04, Debian 12, Fedora 39 or later) |
| **Linux** arm64 | [Tags-linux-arm64.AppImage](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-linux-arm64.AppImage) or [.deb](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-linux-arm64.deb) | As above |
| **Android** 10 or later, 64-bit (from 0.0.5) | [Tags-android-arm64.apk](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-android-arm64.apk) (about 680 MB) or [the lite APK](https://github.com/s41r4j/TAGS/releases/latest/download/Tags-android-arm64-lite.apk) (about 250 MB, without search by meaning) | Open the APK on the phone and allow your browser to install apps when Android asks. Install a newer APK over it to update; your tags and names stay |

Tags installed from the disk image or the Windows installer updates itself. The AppImage and the `.deb` say when a new version is out, and you download it again. The release also has `Tags-macos-arm64.zip`, `Tags-windows-x64.zip` and `Tags-linux-<arch>.tar.gz`: the packages installed copies update from, which also work as portable copies (on Linux, extract and run `./install.sh` for a self-updating install). Versions up to 0.0.3 came only as these.

Full desktop downloads are about 430 MB with the AI models inside. Desktop builds lack a publisher signature, hence the first-launch step. Checksums are in `SHA256SUMS.txt` on the [release page](https://github.com/s41r4j/TAGS/releases/latest).

Tags opens and asks for a folder. Choose one (your Pictures folder is a good start) and it starts at once: files appear in the library as they are read, and tags, text and faces follow. On a Mac, closing the window keeps Tags indexing (click its Dock icon to bring it back, **⌘Q** quits); on Windows and Linux, closing the window quits. Turn on **Open Tags at login** in Settings to keep your library current.

**Desktop updates install themselves** (from 0.0.3). Twice a day Tags asks GitHub whether a new version is out, downloads it in the background, checks it against the release's SHA-256 list, test-runs it, and swaps it in when Tags restarts, putting the old version back if anything goes wrong. A sidebar notice offers **Restart** as soon as it's ready; when Tags is running without a window (closed on a Mac, or opened at login), it restarts quietly on its own. Turn it off in **Settings › About**. Builds you compile yourself never update.

**Smaller updates** (from 0.0.6). Install 0.0.6 once with the regular package. On supported desktop installs, later updates try a compact package from the project website or GitHub Releases. Tags checks each reused model against the new manifest and falls back to the complete package if needed. Large downloads use up to four resumable connections. Settings shows speed and estimated time remaining. A failed automatic check retries after five minutes.

On Android, from 0.0.6, use the [download page](https://tags.s41r4j.in/download.html) in your browser. Choose the compact file for your edition, then **Settings › Prepare compact update** in Tags and select the file. Open the resulting APK in Downloads. If the option is missing or the models differ, install the regular APK. See [Android update details](android/README.md#compact-updates).

## What it does

| | |
|---|---|
| **Instant search** | Press **⌘K**, **⌘T** or **⌘F** (**Ctrl** on Windows and Linux) anywhere, or click the search bar. People, tags, events and photos appear as you type, each keystroke answered in under 10 ms even on a 100,000-item library. Enter opens the top hit; Shift-Enter shows every result. The last 4 searches are offered, each removable. |
| **Search by meaning** | Describe what you're looking for ("kids playing in the snow") and Tags finds the photos that show it, whatever their tags say, best first; a video opens at the matching moment. When no item has every word you typed, Tags switches to meaning by itself. One-time 599 MB download in Settings › More AI. |
| **More AI, if you want it** | Optional, downloaded once in Settings › More AI and run on your computer: **photo descriptions** (Florence-2) that search finds and screen readers read; **speech in videos** (Whisper), so "happy birthday" finds the video; **sharper text reading** (PP-OCRv6 medium) for signs and posters. |
| **Learns your tags** | Tag five or more photos yourself ("our dogs") and Tags finds the others that look the same, marked as learned until you confirm (✓) or remove (×) them. Both answers teach it. |
| **Best shots** | Each photo has a quality score (sharpness, exposure, how it looks), fitted to human ratings. Sort by **Best shots first**; in a burst, the better shot is marked **Best**. |
| **Drives** | Plug in a USB stick, card or external disk and Tags offers to index it. Its photos stay in your library while it's unplugged, and a drive that comes back under another name is recognised by its volume ID, not read again. Tags never writes to a drive. |
| **Albums and memories** | **Save as album** keeps any search in the sidebar, and new matching photos join it by themselves. **On this day** shows photos from this date in earlier years. |
| **Text in pictures** | Tags reads the words in screenshots, signs, receipts and documents in the background (PP-OCRv6, on this computer) and search finds them, without adding them as tags. The viewer shows the text read, with *Copy text*. |
| **Library** | Justified photo wall grouped by month, infinite scroll, full-screen viewer with keyboard navigation. Videos play in place. Thumbnails are stored at index time, so a screenful appears in about 20 ms. |
| **Tags** | On-device AI tags each photo from a 567-label vocabulary (beach, wedding, pizza, gift box, chat messages, receipt…) with broader tags implied (cat implies pet), cross-checked against the face detector and the measured colours. Colours, file types (JPEG, PNG, GIF…) and places (offline, from GPS) are tags too, and so is the scene: **indoors / outdoors**, **people / place / object / animal photo** (or **graphic**), orientation, how many people, and morning / afternoon / evening / night. People get detail too when the photo clearly shows it: what they're doing (*person riding a horse*, *performer on stage*, *audience*), who they are (*athlete*, *chef*, *musician*) and what they wear (*hard hat*, *graduation gown*). Search knows synonyms (*outside* finds outdoors). Edit tags on one picture or many: removed tags stay removed. |
| **People** | Faces are found and grouped by person across photos and videos. Name someone once and their photos become searchable by name. Drag one face onto another to merge, *Same as…*, *Unmerge…*, and suggestions for likely matches. In a group photo the person is ringed. |
| **Events** | Photos taken close together, by the same camera and in the same place, become events named from their content. Rename any event. |
| **Duplicates** | Byte-identical copies are recognised wherever they are stored; near-duplicates and look-alikes appear under *Looks similar*. |
| **Formats** | JPEG, PNG, WebP, GIF, TIFF, AVIF and common video formats everywhere; on a Mac also HEIC (iPhone), ProRAW/DNG and camera RAW (CR2, CR3, NEF, ARW, RAF, ORF, RW2…) through macOS's own decoder. |
| **Organize** | Copy or move selected items into one folder, or People and Non-people folders, with a preview first. Nothing is overwritten; moves are verified byte for byte. |
| **Viewer** | Smooth, map-like zoom: the mouse wheel zooms in eased steps and the trackpad pinch follows your fingers, around the pointer over the picture; the page scrolls everywhere else. Right-click to copy the picture, edit, show it in its folder, copy its path or move it to the Trash. The original loads in the background for full sharpness. Quality badges (8K / 4K / Full HD / HD / SD), camera and file details, place and photos taken nearby. Click a colour to copy it as Hex, RGB, HSL or a name. Faces can be merged (*Same as…* or drag one onto another), moved, or removed with **Not a face** (posters, statues). |
| **Photo editor** | **E** or *Edit*: exposure, contrast, highlights, shadows, warmth, tint, sharpness, grain, vignette, blur; 11 filters; crop, rotate, flip and straighten; pen, boxes, arrows and pixelating *Hide area*; AI **Enhance** at same size, ×2 or ×4 for any picture (Real-ESRGAN, 4.8 MB) with a time estimate, progress, **Stop** and a Strength slider, and **Remove background** (BiRefNet-lite), on your computer. Smooth zoom with a sharp preview. Right-click for everything: **Copy picture** (⌘C), **Save copy** (⌘S), **Save as…** (⇧⌘S; Ctrl on Windows and Linux), undo, compare, zoom, rotate, flip, Auto, Enhance and Remove background. Saves a new full-resolution copy beside the original (or where you choose), keeping its EXIF. The original is never written to. |
| **Video editor** | *Edit* (**E**) on a video, *Edit a copy…*, or **Make a video** from a selection of photos and videos. Trim with handles on a filmstrip, split at the playhead, duplicate, reorder and remove clips, add more from the library (a photo becomes a still of 1 to 15 s). Per clip: speed (0.25× to 4×, the sound keeping its pitch) and volume (to 200%). The photo editor's filters and adjustments with the same colour arithmetic, a crossfade between any two clips, the frame (original, 9:16, 1:1, 4:5, 16:9; fill or fit), rotation, size (720p, 1080p, 4K), mute and a cover frame. Undo and redo. Saving shows progress and **Stop**, and writes "name (edited).mp4" beside the original (or **Save as…**) with its date and place; the originals are only read. Encoded with your system's H.264 encoder (VideoToolbox on a Mac, Media Foundation on Windows, OpenH264 on Linux). |
| **Hidden content** | Every photo and video is checked once, automatically, while nothing else is waiting (Settings › Hidden content); *Check for hidden content* in the viewer checks one item and shows why, and **Scan for hidden content** rechecks a selection or the library; `hidden:yes` finds what was flagged. It looks for data after the picture or video, embedded files, oddities in the file's structure and metadata, files that are two formats at once, LSB hiding in lossless pictures, sound and lossless video frames (chi-square, RS, SPA and Weighted Stego, with a payload estimate), messages it can read straight out of the pixels, and JSteg in JPEGs (F5 as a hint). Each finding names its method, evidence and size, and **Extract** saves what it found as a new file. No false alarms on 337 test files, and 2 of 946 everyday images (wallpapers, app artwork, icons, screenshots) flagged; see [photos/README.md](photos/README.md#hidden-content). |
| **Move to Trash** | ⌘⌫ (Delete on Windows and Linux) in the viewer or on a selection, or one copy under *Stored at*. Always asks first, then uses the system Trash (the Recycle Bin on Windows), so everything can be put back. Files inside a Photos library are never touched. |
| **Undo** | ⌘Z (Ctrl+Z) takes back tag edits, merges and moved faces, newest first. |
| **Appearance** | Graphite (default), Ink, Forest and Paper themes in Settings. Each sidebar section can be shown, shown on hover, or hidden behind *More*. |
| **Indexing queue** | Click the status card in the sidebar (or press **⌘J** / **Ctrl+J**) to see the pipeline live: files found, files waiting to be read and tagged, what is being worked on right now, what is next, what just finished, the pace and the time left. Pause and resume from there. |
| **Gentle on your computer** | One background worker that pauses when other programs keep the CPU busy or memory is under pressure, and watches your folders for changes. |

## Tags for Android

<table>
  <tr>
    <td width="20%"><img src="site/assets/img/app/android-library.jpg" alt="The library on Android" /></td>
    <td width="20%"><img src="site/assets/img/app/android-search.jpg" alt="Search by meaning on Android" /></td>
    <td width="20%"><img src="site/assets/img/app/android-info.jpg" alt="A photo's tags and the text in it, on Android" /></td>
    <td width="20%"><img src="site/assets/img/app/android-people.jpg" alt="People on Android" /></td>
    <td width="20%"><img src="site/assets/img/app/android-edit.jpg" alt="The photo editor on Android" /></td>
  </tr>
</table>

A native Android app (Kotlin, Jetpack Compose) that runs the desktop's models on the phone, with the analysis ported from the Rust code, so a photo gets the same tags on both. It indexes every photo and video on the phone in the background and searches the things in them, the words in them (PP-OCRv6), people by name (faces grouped, then named), places (offline, from GPS) and dates (from the EXIF). The full APK also searches by meaning ("dog wrapped in a blanket"); the lite one leaves that out to be about 250 MB instead of 680. When no photo has every word you typed, it shows the ones with most of them.

It has the desktop's **photo editor**: Auto and 12 adjustments, 11 filters, crop, rotate, flip and straighten, markup with a pixelating *Hide*, undo, and touch-and-hold for the original, with the same colour arithmetic as the desktop (checked against the desktop's own code). **Enhance** runs the desktop's Real-ESRGAN on the phone, with progress, Stop and Strength; the full APK can also **Remove background**, with Silueta, a smaller model than the desktop's that fits in a phone's memory. An edit is saved as a new copy beside the original, keeping its date and place, and is indexed like any other photo.

The **video editor** is the desktop's, built on AndroidX Media3: trim, split, duplicate, reorder and remove clips, add photos and videos from the library, speed and volume per clip, the photo editor's filters and colour adjustments, the frame (9:16, 1:1, 4:5, 16:9; fill or fit), rotation, size and mute, with undo, a live preview and **Stop**. It uses the same edit recipe as the desktop and saves "name (edited).mp4" beside the original with its date and place, encoded by the phone's own H.264 encoder. Crossfades, a cover frame, and blur, sharpening, grain and vignette on video are desktop-only for now. **Make a video** in a photo's info starts one from a picture.

**Hidden content** is checked as on the desktop, by the same Rust code built for the phone: every item once, after tagging (Settings › Hidden content shows the count and what was flagged, also found by searching `hidden:yes`), or one item with **Check for hidden content** in its info. **Save what's hidden** puts what it finds in Download/Tags.

It has **no internet permission**: Android itself keeps it from connecting anywhere. It never changes, moves or deletes a photo (edits are new copies), works with "Select photos" access, and keeps its index in private storage, left out of backups. It needs Android 10 or later on a 64-bit ARM phone, and isn't on Google Play: install the APK.

It was checked against known answers on Android 14 and Android 10 emulators: 100 of 101 picture checks and 55 of 55 searches on both, and the same tags as the desktop on 30 of 30 photos. The results, screenshots of every feature and the test pictures are in [`photos/`](photos/); building and checking it is in [`android/README.md`](android/README.md).

## Private by design

- Everything runs on your computer. Your photos, tags and names never leave it.
- Tags connects to the internet for two things, neither carrying anything about your library: checking GitHub twice a day for a new version (turn it off in Settings › About), and downloading an optional model when you turn on a feature that needs it (Settings › More AI, or the editor's Remove background), each from a pinned source and checksum verified.
- There is no server: the window talks to the app over a private in-process scheme, so nothing listens on a network port. Pages are served with a restrictive content security policy.
- Your files stay where they are. Tags moves, renames or changes nothing unless you ask; the editor always saves a new copy.
- The index, thumbnails and names live in `~/.tags` (override with `--data` or `TAGS_DATA`). Back it up to keep your tags and names; delete it to start over.
- Face groups are for organizing your own photos. They are not identity verification.
- Photo descriptions and speech are written on your computer. Captions from another engine (off by default) can come from a bundled SmolVLM or an OpenAI-compatible endpoint you choose; a remote endpoint needs your explicit consent and HTTPS.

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
| [BiRefNet-lite](https://github.com/ZhengPeng7/BiRefNet) | Editor: Remove background, only when clicked (downloaded the first time) |
| SigLIP 2 text model (16-bit) | Search by meaning (optional download) |
| [Florence-2 base](https://huggingface.co/microsoft/Florence-2-base-ft) | Photo descriptions (optional download) |
| [Whisper base](https://github.com/openai/whisper) | Speech in videos (optional download) |
| [PP-OCRv6 medium](https://huggingface.co/PaddlePaddle/PP-OCRv6_medium_rec_onnx) | Sharper text reading (optional download) |
| Quality weights (`src/quality.bin`) | Best shots: 775 numbers fitted to KonIQ-10k's human ratings, on the SigLIP vector plus sharpness and exposure |

Captions from another engine can come from a bundled SmolVLM (llama.cpp) or an OpenAI-compatible endpoint you choose. They are off by default, and remote endpoints need explicit consent and HTTPS.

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

**Indexing**: about 0.2 s per 12 MP photo for tags, faces and colours on 4 cores of an Apple M-series laptop, with the next photo decoded meanwhile.

**Search by meaning**: on Flickr30k's 1,000 test photos and 5,000 captions, the right photo is first for 79% of captions and in the top 10 for 97%; 35 to 50 ms a search. *Looks similar*: 5 ms on 100,000 items.

**Best shots**: the quality score ranks 800 KonIQ-10k photos like their human ratings at 0.83 (Spearman, 5-fold cross-validation).

**Scene tags**: indoors/outdoors 97.2% right on 285 SUN397 scene photos (the closest 1.8% are left untagged); people/place/object/animal photo 93.7% on 1,216 benchmark photos; 0.25% of photos mistaken for graphics.

**Editor AI**: Enhance works at up to 3 MP and resizes to the chosen size: about 43 s for a 12 MP photo at same size or ×2. It sharpens edges and lettering clearly but smooths fine texture, hence the Strength slider (PSNR on 4× shrunk photos 22.70 dB vs 22.97 dB bicubic, which penalises invented detail). Remove background takes 7.5 to 10 s at 1024 px on the CPU. Both can be stopped mid-run. Core ML was measured slower than the CPU for Enhance (186–220 ms vs 159 ms per tile).

## Indexing and recovery

Recent changes go first in the desktop file queue. Tagging, face detection and quality scoring share one working copy. OCR can reuse the decoded photo, with older pending OCR jobs selected in batches of 64. Failed OCR, transcription and description jobs retain any prior result and retry after 30 minutes, doubling the delay to at most a day. Successful empty outputs are complete. Older versions recorded some failures as empty outputs, so upgrading alone cannot identify those historical failures.

The search index appends new vectors between queries when it has exclusive access. It rebuilds on removals and replacements. Event labels are reconciled as queues drain and when supporting tags change. Face comparisons use cached vectors with exact cosine scoring and favour a name only to break a tie. For the shared regression set, see [Android test instructions](android/README.md#comparing-the-same-library-on-both-platforms).

## Build from source

You need Rust (`rustup`) and:

- **macOS** (Apple Silicon): the Xcode command line tools.
- **Windows** (x64): Git for Windows (run the scripts in Git Bash) and the Visual Studio C++ build tools. The window uses Microsoft Edge WebView2, built into Windows 10 and 11.
- **Linux** (x64 or arm64): `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libdbus-1-dev pkg-config` on Debian and Ubuntu 22.04 or later, or the same packages on your distribution.

```bash
git clone https://github.com/s41r4j/TAGS.git Tags && cd Tags
./scripts/setup.sh        # downloads and verifies the AI models, ONNX Runtime and ffmpeg (~760 MB, once)
cargo run --release       # opens Tags straight from the build
```

`setup.sh` takes only pinned files and checks every SHA-256. On another system, supply ONNX Runtime 1.22, ffmpeg and ffprobe with `scripts/prepare_assets.py`.

**Packages.** `./scripts/bundle_macos.sh` makes `dist/Tags.app` (`--link-assets` for a quick one that points at `./assets`), `./scripts/bundle_windows.sh` makes `dist/Tags-windows-x64/` and its `.zip`, and `./scripts/bundle_linux.sh` makes `dist/Tags-linux-<arch>/` with `install.sh`, and its `.tar.gz`. Each carries `packaging/licenses/` as `licenses/`. From those, `./scripts/dmg_macos.sh` makes the Mac disk image, `iscc /DAppVersion=<version> packaging\windows\tags.iss` (Inno Setup 6) the Windows installer, and `./scripts/linux_packages.sh` the AppImage and `.deb`. The Packages workflow (`.github/workflows/package.yml`) builds and checks all of them: it installs and uninstalls the Windows installer and the `.deb`, opens the disk image and runs the AppImage.

**Checks.** `cargo test --release` covers search, tag selection and calibration, EXIF quirks, hashes and events. `python3 scripts/smoke_test.py --exe <app> --assets <assets>` checks a whole build: it indexes five demo photos and a short video, then checks the tags, a face, the text read and the video. CI (`.github/workflows/ci.yml`) builds, tests, runs Clippy and the smoke test on macOS, Windows and Linux on every push.

**Releases** are made by hand: *Actions → Release → Run workflow* on `main`. It builds FFmpeg with dav1d from source under the LGPL (`scripts/build_ffmpeg.sh`, also checked by its own workflow whenever the script changes), regenerates the crate licence list, builds and smoke-tests the four packages, and publishes them as `v<version in Cargo.toml>`, with the FFmpeg and dav1d sources attached. Installed copies pick the new release up on their own; the download links above always point at it.

From 0.0.6, the release job runs `python3 scripts/compact_updates.py out` before generating checksums. It generates model-free desktop archives and Android reconstruction files from finished packages. The website job mirrors the latest compact files after checking the release hashes. Full packages remain available for first installs and older versions.

**Trying an update locally.** A debug build (`cargo build`) packaged by hand reads `TAGS_UPDATE_URL` instead of GitHub, and checks after 3 seconds, so the whole download-verify-install path can be tried against a local test release without publishing anything. Release builds ignore it.

<details>
<summary><b>Command line</b></summary>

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

Environment overrides: `TAGS_DATA`, `TAGS_ASSETS`, and `TAGS_API_KEY` for an optional caption endpoint. Without `--assets`, Tags looks for an `assets/` folder beside the program and in its parent folders, so `cargo run` finds `./assets` on its own. The app's internal API is described in [docs/API.md](docs/API.md).

</details>

<details>
<summary><b>Project layout</b></summary>

```text
src/main.rs          CLI, single instance, startup
src/app.rs           Native window (tao + wry), menus, the tags:// scheme, folder picker
src/api.rs           The app's API and video streaming, independent of transport
src/worker.rs        Find, read and tag stages, queue progress, resource governor, change watching
src/media.rs         EXIF, ffprobe/ffmpeg, frame sampling, previews
src/ai.rs            ONNX models, calibrated tag selection, face detection and refinement, captions
src/scene.rs         Scene tags: indoors/outdoors, photo subject, people details, time of day
src/vocab.rs         The tag vocabulary and broader tags
src/ocr.rs           Reading the text in pictures (PP-OCRv6) for search
src/meaning.rs       Search by meaning (SigLIP 2 text model)
src/vindex.rs        In-memory 8-bit vector index: Looks similar, meaning, video moments
src/learn.rs         Tags learned from your own examples
src/quality.rs       Photo quality score (Best shots)
src/albums.rs        Smart albums and On this day
src/describe.rs      Photo descriptions (Florence-2)
src/speech.rs        Speech in videos (Whisper): log-mel and decoding
src/seq2seq.rs       Step-by-step decoding shared by Florence-2 and Whisper
src/models.rs        Optional model packs: download, verify, remove
src/idle.rs          Away detection for faster indexing
src/drives.rs        External drives: detection, volume IDs, offers, paths moved on reconnect
src/db.rs            SQLite schema, full-text search, stats, people and events
src/events.rs        Time, device and location event grouping
src/fingerprint.rs   BLAKE3, perceptual hash, palette, colour names, compact vectors
src/edits.rs         Tag edits, merges and unmerges, removed faces, undo history
src/tools.rs         Editor AI (Enhance, Remove background), saving copies, hidden-content check
src/organize.rs      Previewed, verified copy and move; Move to Trash
src/places.rs        Offline place names (GeoNames)
src/config.rs        Paths, settings, helper programs
src/update.rs        Updates from GitHub Releases: check, download, verify, install on restart
src/net.rs           The few downloads Tags makes (resumable, SHA-256 checked)
ui/                  The interface (HTML, CSS, JS, Geist font), compiled into the binary
assets/              Runtime files: models and helper programs (fetched by setup.sh), place names
scripts/             setup.sh, bundle_*.sh, build_ffmpeg.sh, smoke_test.py, vector and data builders
packaging/           Icons, licence texts and notices shipped in every package
site/                The website (plain HTML), published by .github/workflows/pages.yml
promo/               The film (a HyperFrames project); see promo/YOUTUBE.md
docs/API.md          The app's internal API
```

</details>

<details>
<summary><b>Changing the tag vocabulary</b></summary>

Edit `LABELS` (and the broader tags) in `src/vocab.rs`, then regenerate the label vectors once with the text model:

```bash
python3 -m pip install onnxruntime numpy tokenizers
# put text_model.onnx, text_model.onnx_data and tokenizer.json in assets/models (see scripts/prepare_assets.py --models)
python3 scripts/precompute_labels.py --omit-text-tower
```

Update the `labels.json` checksum in `scripts/setup.sh` afterwards. Scene vectors are made the same way with `python3 scripts/precompute_scene.py --models <folder with the text model>`; update the `scene.json` checksum and bump `VERSION` in `src/scene.rs` so existing libraries are re-tagged.

</details>

## Known limits

- Video analysis looks at one frame per shot, up to 5 (3 to 9 in Settings), so brief moments can be missed.
- Search by meaning works on the photo as a whole: it finds "a red car" reliably, small details less so, and it can't count ("three dogs").
- Photo descriptions take about 2.6 s a photo and speech about 1 s per 30 s of sound, so a large library takes hours to finish in the background. Speech covers the first ten minutes of each video.
- Windows counts a USB hard disk as a fixed drive, so Tags offers one only when it's plugged in while Tags runs; one already plugged in at start-up can be added with *Add folder*.
- *Index the whole computer* leaves out images under 16 KB and anything inside code projects, apps and ~/Library; add such a folder yourself to have it read in full.
- Learned tags need at least five of your own examples and work best for things that look alike (a pet, a car, a place); ideas that look different each time ("my favourites") are hard to learn.
- Windows and Linux builds pass the same end-to-end check as the Mac on GitHub's machines (indexing, AI tags, faces, text, video), but have had less everyday use. Camera RAW files need macOS; on Windows and Linux, HEIC and AVIF photos and every common video format (AV1 included) are read with the bundled ffmpeg.
- Builds aren't signed yet, so macOS and Windows warn the first time you open Tags.
- Stored thumbnails take about 40 KB per item (4 GB per 100,000) in the data folder.
- Face grouping can merge look-alikes or split one person across very different photos. Use *Move to…*, *Same as…* or *Not a face* in the viewer to correct it (on Android: a person's page, then tap the face that isn't them).
- Tags for Android has been tested on emulators (Android 10, 11, 13 and 14), not yet on a wide range of phones or on libraries of tens of thousands of photos. It runs on 64-bit ARM phones only.
- Scene tags judge the whole picture: a place that is mostly one thing (an aquarium, a cockpit) can be called a people, object or animal photo.
- Remove background treats things in front of the subject (bars, fences) as background. The editor draws on a canvas, so pictures past about 60 MP may be slow; animated GIFs are saved as one frame.
- Text reading is reliable on screenshots and documents (98% of words) and receipts (95%), weaker on curved or stylised street text (about half) and handwriting.
- The hidden-content check finds JSteg reliably (79% at 0.05 bits per coefficient, 100% from 0.2) but not F5, nsF5, J-UNIWARD or UERD at the payloads tested, nor LSB *matching* (±1) in lossless pictures; steghide and OutGuess weren't tested. Its pixel tests don't judge pictures under 100,000 pixels or with transparency (rendered art fools them), and dithered graphics can still be flagged now and then (2 in 946 everyday images). These need a learned detector, and no published one has a licence that allows shipping it. It can't see hiding in the frames of compressed (H.264, HEVC) video. On Android it doesn't decode lossless video frames or audio.
- The video editor has no text, music or transitions other than a crossfade, and its "fit" adds black bars, not blurred ones. Every save re-encodes, even a plain trim, and HDR (HLG, PQ) comes out SDR. Android edits photos at up to 16 MP (it says so when saving a bigger one).
- Moving files is verified but isn't a multi-file transaction. Prefer copying until you trust the result.

## Licences and credits

Tags is free to use; its own source has no licence chosen yet. It is built on open models and libraries, each under its own licence: see [THIRD_PARTY.md](THIRD_PARTY.md) and [packaging/licenses](packaging/licenses). Demo photos are from [Unsplash](https://unsplash.com); the film's music is "Future Business" by Marco Margna (CC BY 3.0).

Made by [s41r4j](https://github.com/s41r4j).
