# Tags for Android

Tags for Android does on a phone what the desktop app does on a computer. It looks at every photo and video, tags what's in it, reads any words in it and groups the faces. That lets you search your phone's library for "dog", "receipt", "parking", a person's name, a place or a year. In the full APK you can also describe a picture: "kids playing in the snow".

Everything happens on the phone. The app has no internet permission. It reads your photos but never changes, moves or deletes them: the photo editor saves an edit as a new copy beside the original.

It's a native Kotlin app (Jetpack Compose, WorkManager) running the desktop's models on ONNX Runtime:

| What | Model | Android code |
|---|---|---|
| Tags, scenes, people details | SigLIP 2 base/16-224 (vision) | `ai/Engine.kt`, `ai/Labels.kt`, `ai/Scene.kt` |
| Faces | YuNet and SFace | `ai/Faces.kt` |
| Text in pictures | PP-OCRv6 small | `ai/Ocr.kt` |
| Search by meaning (full APK) | SigLIP 2 (text) and its tokenizer | `ai/Meaning.kt`, `ai/Words.kt` |
| Places | GeoNames table, offline | `ai/Places.kt` |
| Editor: Enhance | Real-ESRGAN General x4v3 | `edit/Tools.kt` |
| Editor: Remove background (full APK) | Silueta, a smaller U²-Net | `edit/Tools.kt` |

Android and desktop use the same model families and scoring rules. For photos up to 2.5 MP Android shares the original decode between tagging and OCR, subject to a 4096-pixel long-side limit. Larger photos use a 1024-pixel preview and load detail on demand for faces or text. Decoders, resizing and video samples can produce different results across platforms.

The indexer samples up to seven tiny keyframes on clips of eight seconds or longer, chooses representative moments around the strongest scene changes and processes one frame at a time. A tag keeps its highest confidence across frames. Face matching caches embeddings and norms and uses names to break ties. Existing user assignments are retained without a forced reindex.

## Compact updates

This starts with 0.0.6. Install 0.0.6 once using the regular APK. For later releases, download the Full or Lite `.tagsupdate` matching your installed edition from the website. The browser can resume completed chunks and shows the transfer rate and time remaining. If the website mirror is unavailable, it switches to the release file on GitHub.

In **Settings › Prepare compact update**, select that file and keep Settings open while Tags rebuilds the signed APK. Allow free space for two APK copies during preparation. Tags checks the SHA-256 of the rebuilt package, its app ID, signing certificates and increasing version code before saving it to Downloads. Open the APK there to let Android install it. No network or installer permission is added to Tags. Use the regular APK if models change, preparation fails or you want to switch editions.

For local verification, run `python3 scripts/compact_updates.py DIR` from the repository root on a directory containing the new release APKs. Put older APKs with the same filenames in `DIR/base/`. Set `TAGS_PATCH_FIXTURES` to the absolute path of DIR when running the Android unit tests with `--rerun-tasks` to check reconstruction against the target digest.

## Library access and retries

When access is limited, Tags hides unavailable items and keeps their tags and face assignments in the local database. Restoring access makes those entries available again. A complete scan with full image and video access removes records for files missing from a storage volume that is still mounted; items on a removed SD card are hidden and kept. **Start over** clears all local index records, including unavailable items, hidden-content results and recent searches.

Failed analysis or OCR is eligible for retry on the next scan after 30 minutes. Periodic scans are scheduled every six hours, subject to battery and charging settings. The upgrade to database version 4 clears potentially stale hidden-content verdicts and rechecks previously empty OCR results once. Run `python3 scripts/android_db_test.py` from the repository root to check the migration, visibility queries and reset with SQLite.

## Background indexing and heat

Tags uses one inference thread for background vision, face recognition and OCR. Between units of work it rests for four times the elapsed work time (at least 100 ms). For example, a 200 ms tagging pass earns an 800 ms break. This targets roughly 20% active time for the indexing loop. It is not a CPU cap or a measured temperature reduction. Video decoding and individual model calls can still cause bursts. Search and editing keep their interactive settings.

During scanning, between video samples, in batches of faces and text lines, and before starting another item, Tags checks [Android's thermal status](https://developer.android.com/reference/android/os/PowerManager#THERMAL_STATUS_LIGHT). It requests a break at light throttling or higher. On Android 11 and later it also checks the [10-second thermal forecast](https://developer.android.com/games/optimize/adpf/thermal) at most once every 10 seconds. The 0.65 threshold is a conservative starting point on Android's normalized scale, not a temperature. When the forecast is unavailable, pacing and status checks still work. WorkManager schedules a retry after at least five minutes, with longer waits for repeated warnings. Finished items stay indexed.

### Checking on a physical phone

Use a test library with comparable mixes of photos, screenshots and video for each run. Keep ambient conditions, charge state and screen use consistent. Start cool and unplugged. Record the initial indexing counts, then background the app. Check at 1, 3, 5 and 15 minutes using wireless ADB to avoid charging over USB.

```sh
adb shell dumpsys thermalservice
adb shell dumpsys battery
adb shell dumpsys cpuinfo | grep in.s41r4j.tags
```

Compare thermal status, battery temperature trend, CPU activity and completed items. Battery temperature is a separate signal from skin or CPU temperature. Confirm progress resumes after cooling. Stop the test if the phone becomes uncomfortable. Avoid using **Start over** on a personal library because it clears manual tags and names.

## The photo editor

The viewer's edit button opens the desktop's editor, ported: Auto, 12 adjustments, 11 filters, crop (free or a fixed ratio), rotate, flip, straighten, markup (pen, box, arrow, and *Hide* to pixelate), undo and redo, and touch-and-hold to see the original. An edit is a recipe drawn live on a screen-sized preview (`edit/Session.kt`) and drawn once more at full size when saving. The colour and texture arithmetic (`edit/Develop.kt`) is the desktop's (`ui/editor.js`): `EditorTest` runs 21 edits through both, using `src/test/resources/editor_reference.json` written by `node scripts/android_editor_reference.js` from the desktop's own code, and the pixels agree within 2 of 255.

- **Enhance** is the desktop's Real-ESRGAN, in 128 px tiles with 8 px of overlap. A phone works on at most 1.5 MP (the desktop 3 MP) and makes at most 16 MP, so any photo takes about a minute or less. It shows progress, can be stopped, and has a Strength slider.
- **Remove background** (full APK) uses Silueta, a smaller U²-Net (45 MB, 8-bit, 320 px). The desktop's BiRefNet-lite works at a fixed 1024 px and needed about 7 GB of memory, more than a phone gives an app. Silueta's masks overlap BiRefNet's by 0.94 to 0.98 on the demo photos; it is a little softer at the edges, and like BiRefNet it finds no single subject in a wide landscape.
- **Saving** writes a new file beside the original through MediaStore ("name (edited).jpg", or PNG when the picture has transparency), in the original's folder when that is under DCIM or Pictures, otherwise in Pictures/Tags edits. It carries the original's EXIF date, place and camera, turned upright. No permission is needed to create it; the original is never written to. Pictures over 16 MP are edited and saved at 16 MP.

## The video editor

Edit on a video (or *Make a video* in a photo's info) opens the desktop's video editor, built on AndroidX Media3 (`ui/VideoEditor.kt`, `edit/VideoRecipe.kt`, `edit/VideoExport.kt`): trim, split, duplicate, reorder and remove clips, add photos and videos from the library, speed (0.25× to 4×, pitch kept) and volume per clip, the photo editor's filters and colour adjustments, the frame (9:16, 1:1, 4:5, 16:9; fill or fit), rotation, size and mute, with undo and redo.

- The edit is the desktop's recipe JSON (`src/video_edit.rs`), with clips named by content URI. `VideoRecipeTest` checks the sizes, lengths and JSON against the desktop's, and that the colour LUT (a 33³ `SingleColorLut`) is the photo editor's colour plan, so a filter looks the same on a photo and a video, on the phone and the computer.
- The preview is ExoPlayer with the same effects as the export; ExoPlayer shows photos outside its effects, so a photo clip is drawn by the app with the same frame and colour.
- Saving runs Media3 Transformer on the phone's own H.264 encoder, with progress and Stop, then writes "name (edited).mp4" through MediaStore beside the original (under DCIM or Movies) or in Movies/Tags edits, with the first clip's date in MediaStore and in the file (`creation_time`), and its place as `©xyz`.
- HDR clips (HLG, PQ) come out SDR: tone-mapped on the GPU where the phone can (it needs `GL_EXT_YUV_target`), else by the decoder (Android 12+), else read as SDR.
- Desktop-only for now: crossfades, a cover frame, and blur, sharpening, grain and vignette on video.

## Hidden content

Once photos are tagged and read, the indexer checks every item once for hidden content (Settings › Hidden content, on by default), newest first, and keeps the verdict in the `hidden` table; Settings shows how many were checked and flagged, and *Show what was flagged* (or searching `hidden:yes`) lists them. `Stego.VERSION` follows the detector's version, so a better detector checks everything again.

*Check for hidden content* in a photo's or video's info runs the desktop's detector, `crates/tags-stego` (Rust), built for the phone into `libtags_stego.so` (`native/`, a small JNI layer, `hidden/Stego.kt`). The file goes to it as a file descriptor, opened with `setRequireOriginal` so nothing is redacted; a lossless picture's pixels follow when the report asks for them. *Save what's hidden* writes what it found to Download/Tags. See `photos/README.md` › Hidden content for what it finds and misses.

## Two APKs

- **`Tags-android-arm64.apk`** (about 680 MB) has everything.
- **`Tags-android-arm64-lite.apk`** (about 250 MB) is the same app without search by meaning and the editor's Remove background. When no photo has every word searched for, it shows the ones with most of them.

Both share an app ID and signing key, so either can be installed over the other, and a newer APK installs over an older one keeping the index, tags and names. Both need Android 10 or later on a 64-bit ARM phone. GitHub Actions builds them (`.github/workflows/android.yml`, below); the Release workflow attaches them to the release, and the website's download page links to `releases/latest/download/<name>`. A local build can go in `dist/` (not committed).

## Building

The models aren't in the repository. Fetch the desktop's, then convert them:

```sh
./scripts/setup.sh                          # the desktop's models, into assets/
python3 -m pip install onnx onnxruntime numpy pillow tokenizers==0.21.4
python3 scripts/android_assets.py           # into android/app/src/{main,full}/assets/
```

`android_assets.py` makes these changes to the models:
- It stores the weights at 16 bits, but they're expanded to 32 bits as each layer runs, so the arithmetic is the desktop's.
- It saves them in ONNX Runtime's own format, so the phone reads the weights straight from the memory-mapped APK. They're never copied, which keeps the app at about 100 MB of memory while it indexes.
- It downloads the search-by-meaning text model and Silueta once, into `target/android-cache` (pinned, SHA-256 checked). The text model's word table is stored at 8 bits.

It checks every converted model against the original on real pictures and queries, and stops if they disagree. Pass `--no-meaning` to build only what the lite APK needs.

The hidden-content check is native code. It needs the Android NDK (`sdkmanager "ndk;30.0.16248370"`) and Rust's Android target (`rustup target add aarch64-linux-android`); Gradle runs `scripts/android_native.sh` before each build, which builds `native/` against `crates/tags-stego` into `app/src/main/jniLibs/arm64-v8a/` (not committed).

Then, with JDK 21 and the Android SDK (`local.properties` gives `sdk.dir`):

```sh
cd android
./gradlew assembleFullRelease assembleLiteRelease   # app/build/outputs/apk/{full,lite}/release/
./gradlew testFullDebugUnitTest                     # logic ported from Rust, the tokenizer, both editors
```

Release builds are signed with the key named in `android/keystore.properties`, which is never committed:

```properties
storeFile=/absolute/path/to/tags-release.jks
storePassword=…
keyAlias=tags
keyPassword=…
```

### In GitHub Actions

`.github/workflows/android.yml` does all of the above on every push that touches the app, the detector or the model scripts: the NDK build, `setup.sh`, `android_assets.py` (with its checks), unit tests and lint, then the APKs. With these repository secrets it builds both release APKs, signed, as the `Tags-android` artifact (with SHA-256 sums), which the Release workflow attaches to the release:

| Secret | Value |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | `base64 -i tags-release.jks` |
| `ANDROID_KEYSTORE_PASSWORD` | the keystore's password |
| `ANDROID_KEY_ALIAS` | `tags` |
| `ANDROID_KEY_PASSWORD` | the key's password |

Without them it builds a debug APK (`android-debug-apk`, for testing; it can't update a signed install) and a release goes out without Android. The key is written to the runner's temporary folder for the build and deleted after.

**Keep that key safe and backed up.** Android only installs an update over an existing copy if the update is signed with the same key. If the key is lost, everyone has to uninstall (and re-index) to move to a new one.

## Checking it

`photos/` at the repo root has the last full check: screenshots of every feature and how the app
did against known answers. To run it again on an emulator or phone:

```sh
python3 scripts/android_test_photos.py   # photos/test-set/ (already in the repo): 27 pictures, a video, expected.json
python3 scripts/android_check.py --push  # copies them, the demo photos and the demo faces to the device
./gradlew installFullDebug               # the debug build answers searches over adb
# open Tags, allow access, and let it index all 113 items (Settings shows "Up to date")
python3 scripts/android_check.py         # writes photos/results/
python3 scripts/android_check.py --edits # both editors on known pictures, checked from the saved files (needs Pillow, and assets/bin/ffprobe from setup.sh)
python3 scripts/video_checks.py make     # test clips with frame numbers and beeps (photos/test-set/video/)
python3 scripts/video_checks.py android  # trims, speed and joins on the device: right frames, sound in sync
                                         # (--skip hevc on an emulator: it can't decode 4K60 or 10-bit HEVC)
# --out DIR on android_check.py keeps another Android version's results out of photos/results/
```

The earlier 0.0.5 runs gave 100 of 101 picture checks and 55 of 55 searches on both an Android 14 and an Android 10 emulator, with no crashes. Also checked by hand: the permission screens (all photos, "Select photos", denied once, denied for good and then allowed in Settings), landscape, the largest system text size, the lite APK installed over the full one, and the signed release build. The editor was checked by hand on both: every tab, Enhance (with Stop and Strength), Remove background, and saving, with the saved copies' size, EXIF and indexing (a cropped, rotated copy of the Paris photo is found by "paris").

### Comparing the same library on both platforms

On the Android 13 emulator the build 5 model checks passed 101 of 101 picture checks and 55 of 55 searches. These checks cover the shared fixture set, and the physical phone heat test remains separate.

The separate Android test APK provides an emulator-only model runner. Use an empty debug library on a disposable emulator with the test fixtures and media permissions granted. Leave the app closed. This test omits scheduled rests, checks thermal status and runs the production models. Use the normal app for thermal tests.

```sh
# From android/
./gradlew installFullDebug installFullDebugAndroidTest
adb shell am instrument -w in.s41r4j.tags.debug.test/app.tags.FixtureRunner
# From the repository root, after indexing the same files on desktop
python3 scripts/index_parity.py /path/to/library.sqlite3 --out /tmp/parity.json
```

The report separates failures against known answers from differences in tags, face counts and OCR. The intentionally damaged JPEG should appear as a failed decode. Database version 5 adds an index for the pending OCR queue; version 6 records which storage volume each item is on.

## Layout

```
app/src/main/java/app/tags/
  ai/       models and the analysis (Engine runs one item end to end)
  data/     SQLite index (Db), MediaStore scanning (Scanner), search parsing (Query)
  index/    background indexing (Indexer, IndexWorker: WorkManager, foreground while busy)
  edit/     the photo editor's arithmetic (Develop), AI tools (Tools) and session (Session);
            the video editor's recipe (VideoRecipe) and export (VideoExport)
  hidden/   the hidden-content check (Stego: the JNI calls into libtags_stego.so)
  ui/       Compose screens: Library, Search, People, Viewer, Editor, VideoEditor, Hidden, Settings
native/                        the JNI layer over crates/tags-stego (built by scripts/android_native.sh)
app/src/full/assets/           search by meaning and Remove background (full flavor only, built by the script)
app/src/debug/                 DebugSearch: run a search over adb (debug builds only)
```
