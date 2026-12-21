# TODO: Tags 0.0.6

What's left before 0.0.6, then the 0.0.5 plan (released 2026-12-17) with its open items. Ticked items are done.

## Where things stand

The 0.0.6 builds support compact updates for subsequent versions.

- **Released:** 0.0.5 (2026-12-17): Tags for Android, the video editor and the hidden-content check. 0.0.4 (2026-12-12) before it.
- **0.0.6, prepared 2026-12-22, not yet committed or released:** versions set, CHANGELOG dated, READMEs and site updated. Android heat and reliability fixes, indexing speed and accuracy work on both platforms, smaller updates (CHANGELOG 0.0.6). Android database version 6 (storage volume per item, so a removed SD card keeps its tags).
- **Signed APKs:** the Release workflow builds them (the signing secrets are in the repository). The local build 6 in `android/dist/v6/` predates the last fixes: don't publish it.

To release:

- [ ] Push everything except `CHANGELOG.md`, the READMEs and `site/*.html`, and see CI, Android and Update test pass on every system. (A push of `CHANGELOG.md` or `site/**` to main redeploys the website.)
- [ ] Run Actions › Release on main.
- [ ] Once the release exists, push `CHANGELOG.md`, the READMEs and `site/*.html`.

Still to check by hand (not done):

- [ ] Temperature and battery on a real phone (android/README.md › Checking on a physical phone).
- [ ] Upgrade 0.0.5 → 0.0.6 on a real phone, and an SD card removed and put back.
- [ ] Install 0.0.6 over 0.0.5 on Windows and Linux.

Rules that hold for everything below. These are how Tags already works, so new features must keep them:

- **Originals are never changed.** An edit is a new file beside the original ("name (edited).ext"), or in `Pictures/Tags edits` when that folder can't be written. Never overwrite; never write inside a Photos library package (`tools::in_library_package`).
- **Nothing leaves the device.** The Android app has no INTERNET permission. Desktop downloads come only from pinned URLs with SHA-256 checks (`scripts/setup.sh`, `models::CUTOUT`).
- **Licences:** every shipped model and library is listed in THIRD_PARTY.md, and in the app (Settings › Models and licences on Android). FFmpeg in the packages stays LGPL (`scripts/build_ffmpeg.sh`: no `--enable-gpl`, no `--enable-nonfree`).
- **Checked against known answers,** not just "it ran":
  - the photo editor's arithmetic is compared with `ui/editor.js` (`EditorTest`);
  - the AI with `photos/test-set/expected.json`;
  - results and screenshots go in `photos/`.
- **Docs and site** (README, CHANGELOG, `android/README.md`, `site/*.html`) are updated in the same change as the feature.
- **Ask before publishing:** nothing is pushed to main (which redeploys tags.s41r4j.in), tagged or released without the owner's go-ahead.

---

## 1. Android photo editor: done; release steps left

The Android app has the desktop's photo editor (`android/app/src/main/java/app/tags/edit/`, `ui/Editor.kt`):

- Adjust: Auto and 12 adjustments.
- 11 filters.
- Crop, rotate, flip and straighten.
- Markup: pen, box, arrow, and Hide (pixelates).
- Undo and redo; touch-and-hold for the original.
- Enhance (Real-ESRGAN); Remove background (Silueta, full APK only).
- Saving a new copy with the original's EXIF.

It was checked on Android 14 and Android 10 emulators, in debug and signed release builds; see `photos/README.md` › The photo editor.

Left to do:

- [x] **Silueta's licence.** No licence file is published with the weights (only a rembg release asset). THIRD_PARTY.md now says Tags ships them on the basis of rembg (MIT) and U²-Net (Apache-2.0). Original note: Confirm it at its source. It comes from rembg (MIT) and is derived from U²-Net (Apache-2.0); rembg's release is the only place it is published. Update THIRD_PARTY.md if the answer differs.
- [ ] **Try it on a real phone.** Only emulators so far. In particular:
  - Enhance time on a mid-range phone (budgeted at 0.35 s a tile);
  - memory on a 4 GB phone with a 16 MP photo;
  - Remove background on a busy photo.
- [x] **Edits are capped at 16 MP.** Kept; the app now says so when saving a bigger photo ("saved at 16 MP; the original is 50 MP"), as the docs do. Photos from 50 MP camera modes are saved at 16 MP; the desktop saves at full size. Either tile the final render, or keep the cap and say so in the app as well as the docs (the docs already do).
- [x] **Desktop Enhance pads small pictures with black.** Fixed (edge padding). Pictures smaller than one 128 px tile get dark edges. Android was fixed by padding with edge pixels (`Enhance.run` in `edit/Tools.kt`); do the same in `tools::enhance`.
- [x] **Commit, then release** (released 2026-12-17 with both APKs). CI builds the APKs now (`.github/workflows/android.yml`; the Release workflow attaches them) once the four signing secrets are in the repository (android/README.md › In GitHub Actions). Earlier plan: Rebuild the models (`scripts/android_assets.py`), build, then `gh release upload` both APKs and `SHA256SUMS.txt` to the release. Until a release carries the APKs, the site's Android card says "Coming soon".

---

## 2. Video editor (desktop and Android)

A quick editor for videos, like Instagram's: open a video from the viewer, trim it, cut pieces out, add more clips, and save a new video. Video gets the same **Edit** button photos have.

### 2.1 What it does (both apps)

| Feature | Notes |
|---|---|
| **Trim** | Drag handles on a filmstrip of frames; play from the playhead. Show the length. |
| **Split and delete** | Split at the playhead; select a piece; delete it. |
| **Add clips** | "+" opens a picker of the library (photos and videos, with search). A photo becomes a still clip, 3 s by default and adjustable. Clips can be reordered by dragging. |
| **Speed** | 0.25×, 0.5×, 1×, 2×, 4× per clip. Audio follows the speed, keeping its pitch where the platform can. |
| **Sound** | Volume or mute per clip. No bundled music: it raises licensing questions and every clip has its own sound. |
| **Crop and frame** | Original, 9:16, 1:1, 4:5, 16:9. Fit, with blurred bars, or fill. Rotate 90° and flip. |
| **Look** | The photo editor's filters and Light/Colour adjustments, applied to every frame. Use the same colour arithmetic, so a filter looks the same on a photo and on a video. |
| **Transitions** | None (a cut), or a crossfade of 0.5 s between clips. |
| **Text** (phase 2) | One line of text with a start and end time. Leave it out of the first version. |
| **Cover frame** | Pick the thumbnail frame. |
| **Undo and redo** | The whole edit is a recipe, as in the photo editor. |
| **Export** | 720p, 1080p, or the original size (max 4K). Progress, time left and Stop. A plain trim saves without re-encoding when possible (see 2.2). |
| **Saving** | "name (edited).mp4" beside the original. Keep the creation date and GPS (`creation_time` and `location` / `©xyz`), then index the copy like any other video. |

The recipe is one JSON format shared by desktop and Android, so the two can be tested against each other:

```json
{ "v": 1, "size": [1080, 1920], "fit": "blur", "fade": 0.5,
  "clips": [ { "src": "<hash>", "in": 1.20, "out": 6.75, "speed": 1, "volume": 1,
               "rot": 0, "flip": false, "crop": null, "filter": "warm", "adj": {"contrast": 20} },
             { "src": "<hash of a photo>", "still": 3.0 } ],
  "cover": 2.5 }
```

### 2.2 Desktop

The desktop app is Rust with a web UI: `wry` and `tao` for the window, the page in `ui/`, and routes in `src/api.rs`. Videos already play in the viewer: `api::stream_video` serves them with HTTP Range requests. `src/media.rs` runs the bundled `ffmpeg` and `ffprobe` for frames, scene cuts and metadata.

- **UI:** a new `ui/video.js`, built like `ui/editor.js`.
  - Preview with a `<video>` element over the existing range route.
  - The filmstrip comes from `media::frame` at evenly spaced times (cache the thumbnails).
  - Filters preview on a `<canvas>` or WebGL, with the same arithmetic as `editor.js` (move the shared colour code into one module).
- **Export:** a new `src/video_edit.rs` turns the recipe into one ffmpeg run.
  - Build the arguments as a list, never a shell string.
  - Video: `-filter_complex` with `trim`/`atrim` and `setpts`/`atempo` per clip; `scale`, `crop`, `transpose` and `hflip`; `boxblur` for the blurred bars; `xfade` and `acrossfade`; `concat`.
  - Filters: either through `lut3d` (write the photo editor's colour plan as a `.cube` file, so the colours match exactly), or `colorchannelmixer` plus `curves`.
  - Progress from `-progress pipe:1`; Stop kills the process.
  - Write to a temporary file in the target folder, then rename. Check free space first.
- **Encoder: decide first, because it's a licensing question.** The packaged FFmpeg (`scripts/build_ffmpeg.sh`) is LGPL with `--disable-autodetect`, and the only external library is dav1d, so **it has no H.264 encoder**. The developer copy that `setup.sh` downloads does have libx264 (GPL); don't build on it. Options:
  - macOS: `h264_videotoolbox` / `hevc_videotoolbox`. Add `--enable-videotoolbox`; LGPL is fine; hardware, so fast.
  - Windows: `h264_mf` (Media Foundation). Add `--enable-mediafoundation`.
  - Linux: `h264_vaapi` needs libva and a GPU that supports it, so it's unreliable. Fallbacks:
    - OpenH264: BSD licence, but the H.264 patent licence covers only Cisco's own binary, downloaded at run time from Cisco. That download goes against the "pinned downloads only" habit; decide explicitly.
    - VP9/WebM through libvpx (BSD): widely playable, but not by Photos on older iPhones.
  - Audio: FFmpeg's own `aac` encoder (LGPL) everywhere.
  - Record the choice and the new libraries in THIRD_PARTY.md and `packaging/licenses/`.
- **Fast path:** a single clip trimmed with no other change can be saved with `-c copy`, which is instant and lossless. It can only cut on keyframes, so say "starts at the nearest keyframe (0.4 s earlier)", or re-encode just the first GOP.
- **Indexing:** the saved copy is new, so the watcher picks it up. Mark it the way `tools::was_saved` does for photos, so the viewer can show it at once.

### 2.3 Android

The Android viewer plays video with the platform `VideoView` (`ui/Viewer.kt`). The indexer reads frames with `MediaMetadataRetriever` (`ai/Engine.kt`).

- **Libraries:** AndroidX Media3, all Apache-2.0. Pin a version and add it to THIRD_PARTY.md and the in-app licences. They add a few MB to the APK.
  - `media3-exoplayer`: preview, and it can replace `VideoView`.
  - `media3-transformer`: `Composition` and `EditedMediaItemSequence` for trims, joins and stills.
  - `media3-effect`: `Presentation` for size and aspect, `Crop`, `ScaleAndRotateTransformation`, and `SpeedChangeEffect` or the speed setting on the clip.
- **Colours:** port `edit/Develop.kt`'s `colourPlan` (LUTs and a 3×3 matrix) to a GL effect (`SingleColorLut` or a custom `GlShaderProgram`). The editor and the video then share one colour pipeline. Test it against the same reference JSON as the photo editor (`EditorTest`).
- **Encoding:** hardware H.264/HEVC through MediaCodec, done by Transformer, so there's no licensing issue on Android.
  - HDR (HLG/HDR10) from newer phones: keep it HDR where the encoder supports it, otherwise tone-map.
  - The export runs as a foreground job (WorkManager, as indexing does) with a notification and Stop, so a long export survives leaving the app.
- **Saving:** MediaStore with `IS_PENDING`, as the photo editor does: in the original's folder under DCIM/ or Movies/, otherwise `Movies/Tags edits`. Copy the date and location.
- **Lite and full** both get it; it needs no models.

### 2.4 Tests (both)

Done in the first version (2026-12-17): the editor on both, as in 2.1, except text, blurred bars, flip, the `-c copy` fast path, and on Android crossfades, the cover and blur/sharpen/grain/vignette on video (README › Known limits). Recipe JSON: the desktop's `src/video_edit.rs` `Recipe` (clips by `hash` on the desktop, `uri` on Android; `aspect`/`fit` instead of `size`/`fit:"blur"`). Saved videos carry `©xyz` as well as ffmpeg's `loci`.

- [x] **Test clips** (`scripts/video_checks.py make`, 2.5 MB in `photos/test-set/video/`) made with ffmpeg `testsrc2` with the frame number burned in, at 24, 30 and 60 fps, with variable frame rate, rotated 90° in the metadata, 4K60 HEVC, HDR (HLG), and no audio track. Put them in `photos/test-set/video/` with an `expected.json`.
- [x] **Trims land on the right frame** (a frame-number bar read back from every frame, not OCR; exact on the desktop and Android): read the burned-in number of the first and last frame with the app's own OCR, and accept ±1 frame on a re-encode.
- [x] **Sound stays in sync** (within a frame; `video_checks.py desktop` / `android`): a beep under a flash frame, after trim, speed change and join.
- [x] **Desktop and Android give the same result** (as unit tests: sizes, lengths, JSON, the colour LUT equal to the photo editor's plan; `VideoRecipeTest`, `video_edit` tests). And the same 11 recipes rendered on both by `video_checks.py` give the same frames in the same order (Android: 9 of 11; the emulator can't decode the two HEVC clips). Colours not compared between them.
- [x] **Metadata:** date and place kept (desktop `export_end_to_end`, Android by hand and `android_check.py --edits`):, orientation upright, the original untouched (compare its hash before and after).
- [x] **Stress** (desktop): a 10-minute 4K30 clip with the Vintage look saved at 4K in 33 min 25 s on an M3 (0.3× real time; it was about 60 min before the RGB fix below), ffmpeg at most 919 MB, all 18,000 frames and 600 s of sound there. A disk with no room: "The disk is full… Nothing was saved.", no file left. Stopped or failed part-way: no file left. Android: a 46 s, 6-clip edit saved while the app was in the background and a call came in. Left for you: a long 4K edit on a real phone (the emulator can't decode 4K60 HEVC).
- [ ] The result plays in Photos (macOS and iOS), Windows Photos, VLC, Chrome and Google Photos. **Partly:** every desktop and Android output decodes to the last frame in AVFoundation (what Photos and QuickTime on macOS and iOS use). Left for you: Windows Photos, VLC, Chrome, Google Photos (open one of `photos/test-set/video/`'s edits in each).
- [x] Screenshots and results added to `photos/README.md`; README, CHANGELOG, site (features page) and the Android README updated. The home page's "New in" band shows 0.0.5.

---

## 3. Hidden-content (steganography) detector for photos and videos

### 3.1 What exists

The desktop has **Inspect for hidden content**, which is experimental and off by default (Settings › Experimental, then **I** in the viewer). It is `tools::inspect`, and only reads the file:

- It walks JPEG, PNG, GIF and WebP/RIFF structures, and MP4/MOV top-level boxes.
- It recognises normal extras (EXIF, XMP, ICC, MPF depth and gain maps, motion photos, C2PA, phone-maker camera data).
- It flags data after the end of the picture and files embedded anywhere (ZIP, RAR, 7z, PDF, ELF, Mach-O, PE, PGP, SQLite, each with a sanity check).
- It runs the **chi-square LSB test** (Westfeld & Pfitzmann) on lossless pictures, over growing prefixes.
- It reports a likelihood and verdict, and can **extract** a found payload to a new file.

Its own stated limits: it **can't** see hiding inside JPEG compression (steghide, F5, OutGuess), LSB *matching* (±1), adaptive methods (WOW, S-UNIWARD, HILL), or anything in video frames. **Android has none of it.**

### 3.2 Goal

A detector that is **useful and honest**. For each file it reports:

- the methods that found something;
- an estimated payload size where the method can give one;
- the false-positive rate measured on ordinary photos;
- the extracted data when it can be recovered.

It also scans a whole folder or the library in the background, and runs on the desktop and on Android.

### 3.3 Detectors to add

**A. Structure and metadata** (extends the current scans; cheap, so run on everything)

- [x] **More containers:** MKV/WebM (walk the EBML structure; **attachments** and unknown tracks are a classic hiding place), AVI/RIFF chunks, HEIC/AVIF (`ftyp`/`meta`/`iloc` items not referenced by the primary image), TIFF/DNG (IFDs and strips past the image data), BMP (bytes past the pixel array and in the gap before it).
- [x] **Inside MP4/MOV:** go below the top level. Report `udta`/`meta` items, `free`/`skip` boxes with high-entropy content, data/text/subtitle tracks with unknown codecs, extra tracks, and `mdat` bytes not referenced by any sample table (`stco`/`co64`).
- [x] **Metadata payloads:** oversized or high-entropy EXIF UserComment/MakerNote outside known maker formats, XMP with base64 or hex blobs, ICC profiles with unexpected tags, PNG `tEXt`/`zTXt`/`iTXt` with encoded data, and JPEG COM segments. Measure entropy and decode base64 to check for magic bytes.
- [x] **Polyglots:** a file that is a valid picture and also a valid ZIP, PDF or HTML from its start or end.

**B. Pixel-level, for lossless pictures** (PNG, BMP, TIFF, lossless WebP, GIF palettes)

- [x] **RS analysis** (Fridrich, Goljan & Du, 2001) and **Sample Pair Analysis** (Dumitrescu, Wu & Wang, 2003): estimate the LSB-replacement payload as a fraction, even for randomly scattered embedding, which the current chi-square misses.
- [x] **Weighted Stego** (Fridrich & Goljan 2004, improved by Ker & Böhme 2008): the most accurate payload estimate for LSB replacement.
- [ ] **LSB matching (±1):** implemented as a hint, but it finds almost nothing (0–4%); needs the learned detector. the histogram characteristic-function centre of mass, calibrated by downsampling (Ker 2005). Weaker, so report it as a hint, not a finding.
- [x] **Palette pictures (GIF, PNG-8):** palette order and near-duplicate colours (EzStego, Gifshuffle).
- [x] **Trial extraction** (the evidence users trust most), like `zsteg`. Read bit planes 0–1 in each channel order and scan direction, and look for magic bytes, readable text, or a length header that matches the space. Anything found can be extracted like today's findings.

**C. JPEG compression domain** (most photos are JPEG)

- [x] **A decoder to quantised DCT coefficients** (not pixels). The `image` crate doesn't expose them. Check whether `zune-jpeg` or `jpeg-decoder` can; if not, write a small Huffman decoder for baseline and progressive JPEG (it only needs coefficients, not colour conversion). Test it against libjpeg's `jpegtran`/`djpeg` coefficient dumps on the test set.
- [x] **JSteg / JPHide:** the chi-square test on DCT coefficient pairs.
- [ ] **OutGuess and F5/nsF5: calibration** implemented, but it finds 0% of F5 at these payloads without false alarms (re-saved JPEGs look the same); OutGuess untested (building it was not allowed here). (Fridrich): decompress, crop 4 px, recompress with the same quantisation table, then compare coefficient histograms. F5 shows as more zeros and fewer ±1 coefficients. Gives an estimated payload.
- [x] **steghide** (untested; documented as not detected) keeps first-order statistics, so only the learned detector (D) sees it. Note that steghide's own **password-free check** is impossible, and guessing passwords (as stegseek does) is out of scope.
- [x] **Double compression** (a quantisation table that doesn't match the camera, or a periodic DCT histogram) gives context for "this was re-saved".

**D. Learned detector** (catches adaptive methods: J-UNIWARD, UERD, nsF5, S-UNIWARD, HILL, WOW)

- [ ] **Not done: no shippable licence found** (SRNet, Yedroudj-Net, ALASKA2 EfficientNets; 2026-12-17). Training our own is what's left. Find a **pretrained steganalysis network whose licence allows shipping**: SRNet, Yedroudj-Net, or ALASKA2-trained EfficientNets. Many published weights are "research only" or have no licence: check each one, and only ship one whose licence allows redistribution. If none does, train one on ALASKA2-style data generated from images whose licences allow it, and document the dataset.
- [ ] Convert to ONNX like every other model. Desktop: optional download in Settings › More AI, pinned and SHA-256 checked. Android: a smaller ORT version in the full APK, or skipped there.
- [ ] Calibrate it on the project's own clean photos (the demo photos and `photos/test-set/`) and on phone photos. Report "how unusual" with the measured false-positive rate, never a bare "hidden data: yes".

**E. Video**

- [x] Everything in **A** for the container. Sizes alone already find most real-world hiding: appended files, attachments, data tracks, and unreferenced `mdat` bytes.
- [x] **Audio tracks** (LSB tests on PCM/lossless; not MP3Stego): if the audio is PCM or lossless (WAV, ALAC, FLAC), run the LSB tests of **B** on the samples, and look for MP3Stego-style patterns in MP3.
- [x] **Frames** (desktop only; Android doesn't decode frames): for lossless video codecs (FFV1, PNG, QTRLE, raw), decode keyframes with the bundled ffmpeg and run **B** on them. For H.264/HEVC, pixel-domain hiding doesn't survive compression, and published motion-vector or coefficient detectors aren't reliable enough. Say so plainly in the limits instead of guessing.
- [x] Keep the 512 MB read cap for whole-file reads, but stream large videos (box walking already does this).

### 3.4 Accuracy: test set and acceptance

- [x] **Corpus:** `photos/test-set/stego/` plus a generator script `scripts/stego_test_set.py`, which makes stego versions of the demo photos with known payloads at 0.05, 0.1, 0.2 and 0.4 bpp or bpnzac. It records the tool, payload and password in `expected.json`.
  - Tools used for testing only, never shipped: steghide, OutGuess, F5 (Java), Stegano/OpenStego/`stegpy` for LSB, a self-written LSB-matching embedder, and `zsteg` as a reference.
  - Also: appended ZIPs, MKV attachments, MP4 data tracks, and EXIF/XMP payloads.
- [ ] **Clean set:** 337 clean files used (demo photos as JPEG and PNG, re-saved and rewritten JPEGs, screenshots, clean containers); real phone photos (HDR, portrait depth maps) still to add. the 76 demo photos, the test set, and 200+ ordinary phone photos (screenshots, edited and re-saved photos, HDR, and portrait mode with depth maps), which tend to cause false alarms.
- [x] **For each detector:** detection rate at each payload, and false-positive rate on the clean set. Set thresholds so **false positives stay at or below 1%** on the clean set. Publish the table in `photos/README.md`, as the AI checks are.
- [ ] Payload estimates within ±0.05: RS and SPA yes; WS reads high from 0.2 (0.24, 0.47). Original: of the true rate for RS, SPA and WS at 0.1 bpp and above.

### 3.5 In the apps

- [x] **Desktop:** move it from Experimental to a normal viewer action once 3.4 passes.
  - Show the result as a list of findings, each with its method, evidence, estimated payload and **Extract**.
  - Add **Scan for hidden content** for a folder, album or search result. It runs in the background with low priority, like indexing.
  - Results are stored, so a search `hidden:yes` lists the files flagged.
- [x] **Android:** the viewer menu gets **Check for hidden content**, with the same report and extraction that saves to Downloads/Tags through MediaStore.
  - **Recommended:** write the detector once as a Rust crate (`crates/tags-stego`, no ffmpeg or `image` inside), used by the desktop and built for Android with `cargo-ndk` behind a small JNI layer. A second port to Kotlin (as was done for the editor) would double the code and the tests for every detector.
  - Android has no ffmpeg, so video frames come from `MediaExtractor`/`MediaCodec`, and containers are parsed by the crate.
- [x] **Limits text** updated for each platform, and the privacy page saying it runs only on the device.
- [x] CHANGELOG, README feature table, the site's features page, and THIRD_PARTY for any model.

---

## 4. Housekeeping

- [ ] **Emulator disk use.** The test emulators take about 18 GB, and the Mac had 18 GB free on 2026-12-16; see `~/Desktop/android-emulator.md` for what to delete. Gradle's build cache (`~/.gradle/caches/build-cache-1`, 6 GB) can go too; it's rebuilt as needed.
- [x] **Android `versionCode`:** now 2 (the APKs in `dist/` were 1). bump it for every APK published, or installing over an older copy fails.
- [x] `scripts/android_check.py --edits` (debug `DebugEdit` receiver; also the video editor): 8 / 8. Was: add the editor checks (open, Auto, a crop, save, then confirm the copy and its EXIF) so they can be repeated without tapping by hand.
- [x] Android 11 and 13 (emulators, 2026-12-17): 100/101 pictures, 55/55 searches, 8/8 editor checks, 9/9 video checks, the automatic hidden-content check right on every test file. Left for you: Android 12, a real phone, and a library of thousands of photos.
