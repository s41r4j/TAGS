# Changelog

All notable changes to Tags. Versions follow [Semantic Versioning](https://semver.org); the
version is set in `Cargo.toml` and shown in **Tags → About Tags**.

## 0.0.6 (released 2026-12-22)

**Windows:** if your user name has accented or non-Latin letters (such as José or 山田), 0.0.5
can't install this update by itself. Download **Tags-Setup-windows-x64.exe** and run it once;
your library stays.

### Smaller updates
- Desktop reuses verified local models, tries the website mirror and GitHub Releases, and falls back to the full package when necessary. Large transfers resume up to four ranges independently. Settings shows speed and estimated time remaining. Automatic retries start after five minutes.
- Android can rebuild a signed APK offline from a matching compact update and bundled models. The website supports resumable parallel transfers for these files. Install the regular 0.0.6 APK first to enable the feature.
- Fixed: on Windows, updates didn't install when the path had accented or non-Latin letters. An
  install that fails is no longer retried by restarting over and over, and the space needed is
  checked before downloading.

### Desktop: cooler background indexing
- Every AI stage now rests as long as it worked, or three times as long on battery, unless you are
  away and on mains power. On macOS, indexing also pauses for at least a minute when the system
  reports thermal pressure. Idle AI threads sleep instead of spinning.

### Android: cooler, safer background indexing
- One inference thread for background tagging, faces and OCR, with a rest of four times the work
  time after each item (about 20% active). Tags checks Android's thermal status (and the
  10-second forecast on Android 11+) while scanning, between video samples, in face and text
  batches and before each item, and pauses at the first warning; WorkManager retries after at
  least five minutes.
- Limited photo access no longer erases manual tags or face assignments: unavailable items are
  hidden and come back when access does. **Start over** also clears hidden-content results.
- Removing an SD card no longer erases the tags and names on what was on it: those items are
  hidden until the card is back.
- Failed analysis and OCR retry automatically (30 minutes). Interrupted indexing is rescheduled.
  Turning off hidden-content detection stops a running pass. Fewer database-wide counts and
  library reloads while indexing. Debug-only receivers now need a permission.
- Lower memory: photos up to 2.5 MP share one decode between tagging and OCR; larger ones use a
  1024 px preview and load detail only for faces and text. Video frames are processed one at a
  time. Database version 6 (an index for the OCR queue, and which storage each item is on); upgrading
  rechecks empty OCR results and hidden-content verdicts once.

### Desktop and Android: speed and accuracy
- Newest media first. OCR jobs are selected in batches of 64 (about 59 times less queue overhead
  on 6,000 photos). Failed OCR, transcription and descriptions retry after 30 minutes, doubling
  to a day, and keep earlier results.
- A JPEG cut off part-way is reported as failed on the desktop and gets no tags; its preview stays.
  A video with no sound no longer counts as a failed transcription.
- Face matching uses cached vectors with exact cosine scores; a name only breaks ties. The
  semantic search index appends new vectors instead of rebuilding. Event labels are removed when
  their evidence goes. Videos are sampled around scene changes and keep each tag's highest
  confidence across frames. OCR no longer joins words such as "50% OFF".
- Checked on the same 113 files on both: 101 of 101 known answers each, 55 of 55 searches on
  Android; 6 of 112 files differ in tags and 6 in OCR text (`photos/results/index_parity.json`,
  `scripts/index_parity.py`). Temperature and battery on a real phone are not yet measured.

## 0.0.5 (released 2026-12-17)

### Video editor (desktop and Android)
- *Edit* on a video, *Edit a copy…*, or **Make a video** from photos and videos: trim on a
  filmstrip, split, duplicate, reorder and remove clips, add more from the library (a photo is a
  still of 1 to 15 s), speed 0.25× to 4× with the pitch kept, volume to 200%, the photo editor's
  filters and adjustments with the same colour arithmetic, the frame (9:16, 1:1, 4:5, 16:9; fill
  or fit), rotation, size, mute, and undo. Saving shows progress and **Stop** and writes
  "name (edited).mp4" beside the original with its date and place; originals are only read.
- Desktop: crossfades and a cover frame too. Encoded with the system's H.264 encoder
  (VideoToolbox, Media Foundation) and OpenH264 on Linux, keeping the packaged FFmpeg LGPL.
- Android: built on AndroidX Media3, with the desktop's recipe JSON and a live preview.
- Saved videos carry their place as `©xyz`, as phone cameras write it, so galleries read it.
- Trims land on the exact frame and the sound stays in sync (within a frame) after trims, speed
  changes and joins, at 24, 30 and 60 fps, variable frame rate, turned clips, 4K60 HEVC and HDR
  (HLG): checked by `scripts/video_checks.py`, which reads a frame-number bar and beeps under
  flashes back out of each edit (on Android, all but the 4K60 HEVC and HLG clips, which the
  emulator can't decode). Variable-rate clips (phones in low light) export at their nominal
  rate, so no frame is dropped. HDR clips come out SDR; on Android the GPU tone-maps them where
  it can, else the decoder, else they're read as SDR. A save that fails says why in words (a
  full disk, a clip the phone can't decode) instead of ffmpeg's or Media3's messages.
- Desktop video saves with a look and a vignette are twice as fast (4K: 111 s → 56 s for 20 s
  of video on an M3): the picture is converted to RGB and back once instead of twice, and the
  vignette is read once instead of every frame. Same result, a rounding step fewer.

### Hidden content (desktop and Android)
- No longer experimental. A shared Rust detector (`crates/tags-stego`) checks the file's
  structure and metadata, embedded and appended files, two-formats-in-one files, LSB hiding in
  lossless pictures, sound and lossless video frames (chi-square, RS, SPA, Weighted Stego, with
  a payload estimate), messages read out of pixels, and JSteg in JPEGs (F5 as a hint).
  **Extract** saves what it finds: all 18 test payloads come out byte for byte, ZIPs cut out of
  a picture-and-ZIP file open on their own.
- **Checked automatically**: every photo and video is read once while nothing else is waiting,
  newest first (Settings › Hidden content, on by default, on both). `hidden:yes` lists what was
  flagged; on Android, Settings › Hidden content shows the count and the list.
- Tuned for ordinary libraries, not just the test set: on 946 everyday images (system
  wallpapers, app artwork, icons, screenshots, the demo photos) 2 are flagged (0.2%), down from
  43. Small (under 100,000 pixels) and partly transparent pictures aren't judged by the pixel
  tests, the three LSB estimates must agree, and JSteg's tests need enough coefficients and a
  quality under 97. No false alarms on the 337 clean test files; JSteg found from 79% at 0.05
  bpnzac, LSB replacement from 96% at 5%.
- Desktop: **Scan for hidden content** on a selection or the library, and `hidden:yes`.
- Android: *Check for hidden content* in a picture's or video's info; *Save what's hidden*
  writes to Download/Tags.

### Android fixes
- Videos now get their place: Android hid a video's GPS from the indexer. Videos already
  indexed are read again once.
- Editing a photo over 16 MP says it's saved at 16 MP, and the original's size.
- An edit of an edit is "name (edited) (1).jpg", not "name (edited) (edited).jpg".

### Building
- GitHub Actions builds the Android APKs (`.github/workflows/android.yml`): the detector with
  the NDK, the models from the desktop's (each checked against the original), unit tests, lint,
  and both APKs, signed when the repository has the signing secrets. The Release workflow
  attaches them to the release.

### Tags for Android
- A new Android app, installed from an APK. It looks at every photo and video on the phone and
  makes them searchable by what's in them, the words in them, the people in them (faces grouped,
  then named), the place and the date. It runs the same models as the desktop, with the
  analysis ported from it, so a photo gets the same tags on a phone as on a computer.
- **Search by meaning** in the full APK: describe the picture ("dog wrapped in a blanket") and the
  closest photos come first, as on the desktop. The lite APK leaves it out, at about 250 MB instead of
  680 MB.
- It indexes in the background (paused when the battery is low, or kept to charging time if you
  choose) and notices new photos by itself. Pictures open full screen, with zoom, swipe, share,
  and their tags, people and text, which you can edit.
- **Photo editor**, as on the desktop: Auto, 12 adjustments (exposure, brightness, contrast,
  highlights, shadows, saturation, warmth, tint, sharpness, blur, grain, vignette), 11 filters,
  crop with fixed ratios, rotate, flip and straighten, markup (pen, box, arrow, and *Hide* to
  pixelate), undo and redo, and touch-and-hold for the original. Its colour arithmetic is the
  desktop's, checked against the desktop's own code on 21 edits. **Enhance** (the desktop's
  Real-ESRGAN, same size, ×2 or ×4) with progress, Stop and a Strength slider, and, in the full
  APK, **Remove background**. Saving writes a new copy beside the original ("name (edited).jpg",
  or PNG when it's transparent) with the original's date, place and camera; the original is
  never changed. The copy is indexed like any other photo. Pictures are edited at up to 16 MP.
- Remove background on the phone uses Silueta, a smaller U²-Net (45 MB): the desktop's
  BiRefNet-lite needs about 7 GB of memory, more than a phone gives an app. Its cut-outs are a
  little softer than the desktop's (0.94 to 0.98 overlap on the demo photos).
- No internet permission: nothing leaves the phone. It works with "Select photos" access too.
- **People**: a person's page shows every face grouped as them; tap one that is someone else and
  it becomes a person of its own, and the two aren't grouped again.
- Dates come from the photo itself (EXIF capture time, in its own time zone when it says one),
  so "2019" and "july" find old photos copied onto the phone, not the day they were copied.
- Icons and pictures a few pixels across get colour tags only, instead of guesses.
- When no photo has every word you searched for (and search by meaning is off, or it's the lite
  APK), the photos with most of the words come first, instead of nothing: "a lion resting in the
  grass" finds the lion. Filler words ("a", "the", "with") don't count.
- Sideways (landscape, tablets, open foldables): the tabs move to a rail down the side and the
  photo grid fits more photos to a row, at the same size. At the largest system text size,
  names and Explore cards still fit.
- First launch asks for photos first and only then for notifications. After "Don't allow" the
  button asks again; only once Android stops asking does it send you to Settings, saying where
  to switch access on.
- A picture that can't be opened (damaged, or only partly copied) says so, in the grid and the
  viewer, and Info explains why it wasn't analysed in words instead of the decoder's error.
- Explore's cards each get a different cover photo where they can.
- Counts read right in the singular ("1 photo", "Show 1 person seen once").
- Changing the system text size no longer restarts the app (which closed what you were doing).
- Built by `scripts/android_assets.py` and Gradle; see `android/README.md`. Checked against known
  answers by `scripts/android_test_photos.py` and `scripts/android_check.py` (whose `--push`
  puts every check picture on the device) on Android 14, 13, 11 and 10: 100 of 101 picture
  checks and 55 of 55 searches on each. The results and screenshots are in `photos/`.

### Website
- **Tags for Android** on the home page, the features page (with screenshots from the phone),
  the privacy page and the download page, whose Android card offers the full and the lite APK.
  On an Android phone that card comes first, and nothing downloads by itself. Until a release
  has an APK, its button says "Coming soon" instead of linking to a missing file.
- The download card for your system fades in first, not last, when it's moved to the top.
- Every **Download** button starts the newest installer for your system (the disk image, the
  Windows installer or the AppImage for your processor), on a page that says how to install
  it. The download page no longer offers archives, and its release details are refreshed every
  ten minutes instead of once per visit.
- A redesigned **About** page: what Tags believes, the AI models that run on your computer
  (built in and optional), the story so far, who makes it, and the credits.
- **New in 0.0.4** on the home page, linking to each new feature.
- Squarer corners throughout.
- The live demo is rebuilt from Tags 0.0.4's own output for the same 76 photos (the text read
  is unchanged; a few tags and the "looks similar" picks differ), and its broken "massey"
  suggestion is now "adele". `scripts/build_site_demo.py` takes the version from `Cargo.toml`.
- The version shown on every page is 0.0.4.

## 0.0.4 (released 2026-12-12)

### Search by meaning
- Describe what you're looking for ("kids playing in the snow", "receipt from a restaurant")
  and Tags finds the photos that show it, whatever their tags say, best first. It uses SigLIP
  2's text half, the partner of the image model every photo already went through, so nothing
  is analysed again. When no item has every word you typed, Tags switches to meaning by
  itself; *Every word / By meaning* switches back. The search palette (⌘K) shows the top
  matches by meaning as you type.
- Videos are matched moment by moment: each analysed frame keeps its own vector, and a video
  found by meaning opens at the matching moment.
- The model (16-bit, 599 MB) is a one-time download in **Settings › More AI**: its vectors
  match the full-precision model's (cosine 1.0000 on the 567 labels), where the 8-bit file
  drifted (0.959). On Flickr30k's 1,000 test photos and 5,000 captions, the right photo is
  first for 79% of captions and in the top 10 for 97%. A search takes 35 to 50 ms; the
  model loads when you search and is unloaded after 90 seconds unused (it needs about
  1.6 GB while loaded).

### More AI, downloaded only if you want it
- **Settings › More AI** lists the optional models with their size, a Download button,
  progress, Stop (a stopped download resumes) and Remove. Each comes from a pinned revision
  and is checked against its SHA-256 before Tags uses it; they live in the data folder, so
  updates never download them again.
- **Photo descriptions** (Florence-2 base, 367 MB): a few sentences about each photo, written
  on your computer after tagging ("A woman sitting on the boat and holding a paddle. Behind:
  water, trees, mountains and sky."). Search finds their words; the viewer shows them and
  screen readers read them as the picture's description. About 2.6 s a photo on 4 cores,
  newest photos first. The 16-bit vision encoder with 8-bit text parts wrote the same
  descriptions in substance as the 1.08 GB full-precision model on 12 test photos.
  It replaces the developer-only "Florence-2, local service" caption option.
- **Speech in videos** (Whisper base, 146 MB): the first ten minutes of each video are
  written down so you can search what was said ("chocolate cake" finds the birthday video);
  the viewer shows it under *What's said*. Silent stretches, and stretches the model itself
  judges to hold no speech, are skipped, and notes like "[Music]" are dropped. Word for word
  right on test recordings, about 1 s per 30 s of sound; the 8-bit decoder misheard words,
  so the pack is 16-bit.
- **Sharper text reading** (PP-OCRv6 medium, 139 MB): a larger reader for signs, posters and
  stylised lettering (83.2 against 81.3 on the publisher's recognition benchmark). Pictures
  where text was found are read again with it; it is about five times slower (0.39 s a
  picture).

### Tags that learn from you
- Give five or more photos your own tag ("our dogs", "grandma's house") and Tags finds the
  others that look the same, marked as learned: pale and in italics, with ✓ to confirm and ×
  to remove. Either answer is learned from. Each tag is a small model over the photo vectors,
  trained in milliseconds whenever its examples change. Tags the built-in AI already knows
  are left to it.
- Measured by pretending to tag 5 or 10 photos of 7 AI tags in a 1,076-photo library: about
  two thirds of what Tags finds agrees with the AI's own tag, and it finds about half of them.

### Best shots
- Every photo gets a quality score from how sharp and well exposed it is and how it looks,
  fitted to human ratings (800 photos of the KonIQ-10k database): its ranking agrees with
  people's at 0.83 (Spearman, cross-validated). **Best shots first** in the sort menu;
  in *Looks similar*, a sharper or better exposed shot of the same moment is marked **Best**,
  or the viewer says the photo is already the best of its burst. Photos analysed before this
  version are scored from their thumbnails while the computer is idle (1,076 photos in 3 s).

### Smart albums and memories
- **Save as album** keeps the current search and filters in a new *Albums* section of the
  sidebar. Albums are searches, so new photos that match join them by themselves. Update,
  rename or delete an album (deleting can be undone; the photos stay).
- **On this day**: at the top of the Library, photos taken within three days of today's date
  in earlier years, with the best-looking ones as covers. Hide it from the strip or in
  Settings › Appearance.

### Faster
- *Looks similar* uses an in-memory index of 8-bit vectors: 5 ms on 100,000 items, from about
  200 ms.
- Analysis works on one shrunk copy of each photo instead of shrinking the full picture once
  per model: 197 ms a 12 MP photo instead of 316 ms. The next photo is decoded while the
  current one is analysed, hiding the decode (about 60 ms).
- **Work faster when you're away** (Settings › Indexing, on): when nobody has used the
  keyboard or mouse for three minutes and the computer is on mains power, indexing uses more
  file readers and, on machines with more fast cores than it normally uses, more model
  threads; it slows down again the moment you're back. On a 4+4-core Mac the model already
  uses the 4 fast cores (7 threads took 25 s for 60 photos where 4 took 22), so only the
  readers grow there.
- Measured and left out: Core ML on the Mac ran the image model slower than the CPU (235 ms
  against 123 ms), batching gave nothing on the CPU, and WebP thumbnails were only 6% smaller
  than JPEG at the same quality, not worth re-encoding every library.

### External drives
- Plug in a USB stick, memory card or external disk and Tags offers to index it, with a
  quick count of its photos and videos: **Index it**, **Not now** (asked again next time) or
  **Never for this drive**. Settings › Library lists every drive Tags has seen, with
  **Index** / **Stop indexing** and **Remove from library**, and an **Ask about drives**
  switch.
- A drive's photos stay in the library while it's unplugged: searchable, with thumbnails,
  tags and names; the viewer says which drive a copy is on and that it isn't plugged in.
  They are never shown as moved or deleted.
- Drives are known by their volume ID (UUID on a Mac and Linux, serial number on Windows),
  so a drive that comes back under another name ("CARD 1", another drive letter) has its
  paths moved over instead of being read again. Tested end to end with a disk image: offer,
  index, unplug, plug back under another name (12 paths moved, nothing re-read), remove.
- Tags never writes to a drive, and on Windows doesn't watch one (a watched folder can't be
  ejected); drives are rescanned when plugged in.

### The whole computer, without the clutter
- **Index the whole computer** now leaves out what holds pictures but never photos: the
  Mac's ~/Library (app data, which also triggered "access data from other apps" prompts),
  temporary folders, /opt, apps, frameworks and plug-ins, code projects (folders with
  `.git`), Python packages, and images under 16 KB (icons). On a developer's Mac it found
  752 photos and videos instead of 82,716, and the walk visits 10,300 folders instead of
  152,000 (0.5 s). Files a previous scan took that are now left out leave the library quietly rather
  than showing as moved or deleted. External drives are no longer walked as part of `/`.
- Folders you add yourself are still read in full, whatever their contents.

### Smoother status card
- The sidebar card no longer stutters: one ring for the whole job that only moves forward
  (reading counts a quarter, tagging the rest), counts that glide between updates, every
  stage named ("Reading text · 56 pictures left", "Describing photos", "Listening to
  videos", "Learning your tags") instead of "Up to date" while work went on, no flash of
  "Up to date" between stages, and a step shine the compositor animates instead of
  repainting the card every frame. While files pour in, the photo wall catches up every few
  seconds, never under a scrolling hand.
- Its counts are cached for 20 times as long as they take: on a 100,000-item library they
  took 190 ms, asked every 1.5 s.

### Fixes
- Text reading could stop the worker with "user-provided comparison function does not
  correctly implement a total order" on pictures with many text boxes (also in 0.0.3): the
  reading-order sort compared boxes "on the same line" in a way that isn't consistent. Lines
  are now grouped first, then sorted.
- If the worker ever hits such a bug again it notes it in Diagnostics and restarts (up to 3
  times in 10 minutes) instead of leaving the card frozen on its last stage.
- After the computer had been busy, text reading, descriptions and speech waited up to two
  minutes before starting again; they now resume at once.
- When idle, the worker no longer rescans the library about once a second to see whether
  text, descriptions or speech have work (0.3 s each time at 100,000 items).
- The "Search by meaning isn't turned on" message pointed to the wrong Settings section.

### Real installers
- Tags now downloads as something you install, not an archive to unpack:
  - **macOS**: `Tags-macos-arm64.dmg`, a disk image to drag Tags from into Applications.
  - **Windows**: `Tags-Setup-windows-x64.exe`, an installer that needs no administrator rights.
    It installs into your user folder (so Tags can still update itself), adds Tags to the Start
    menu and, if you like, the desktop, and lists it in Settings › Apps to uninstall. Uninstalling
    keeps your library and removes **Open at login**.
  - **Linux**: `Tags-linux-<arch>.AppImage`, one file to make executable and run on any
    distribution, and `Tags-linux-<arch>.deb` for Debian and Ubuntu, which installs to `/opt/tags`
    with a menu entry and `tags` on the PATH.
- The `.zip` and `.tar.gz` stay in each release: installed copies update themselves from them,
  and they still work as portable copies.
- The AppImage and the `.deb` don't replace themselves; Tags says when a new version is out.
  **Open at login** from an AppImage starts the AppImage itself.
- Every release checks each installer end to end before publishing it (the new Packages
  workflow): it installs and uninstalls the Windows installer and the `.deb`, opens the disk
  image, and runs the AppImage.
- The download page offers the installers, and the archives for releases made before them.

### About
- Settings › About links to the website, the changelog and the source code, and has a
  **Sponsor** button; its licence note lists the optional models and KonIQ-10k.

### Website
- A **Changelog** page, built from this file on every deploy: released versions only, with a
  version list that follows as you scroll.
- **Sponsor** buttons link to GitHub Sponsors (s41r4j), in the header of every page, the
  footer and About; the repository has a Sponsor button too.

## 0.0.3 (released 2026-12-12)

### Updates install themselves
- Tags checks GitHub for a new release a couple of minutes after it opens and then twice a day,
  downloads the package for its system in the background (resuming if interrupted), checks it
  against the release's SHA256SUMS.txt, unpacks it and test-runs the new program. It goes in
  when Tags quits or restarts: a small script waits for Tags to exit, swaps the files, and puts
  the old ones back if anything fails. A sidebar notice offers **Restart**; when Tags is
  running with no window (closed on a Mac, or opened at login in the background), it
  restarts quietly after two minutes and comes back without a window. Settings › About shows the state, with **Check now** and an
  **Update automatically** switch (on by default). Builds compiled from source never update;
  neither does a copy Tags can't write to (it says so and links the release instead).
- Tested end to end against a local test release: on macOS by hand (download, checksum, test
  run, quiet restart, swap, relaunch; a tampered download is deleted and nothing changes; a
  swap that fails half-way restores the old files), and on Windows and Linux by the
  Update test workflow (`scripts/update_test.py`), which runs whenever the updater changes.

### Smaller downloads, more formats
- Remove background's model (224 MB) is no longer in the packages: the editor downloads it
  from its pinned source the first time the tool is used, with progress and Stop, and checks
  its SHA-256. Each download is about 155 MB smaller (about 430 MB, down from 585 MB).
- FFmpeg in the packages now includes dav1d (VideoLAN, BSD-2-Clause), so AV1 videos and AVIF
  photos are read on every system; FFmpeg can't decode AV1 in software on its own.
- HEIC photos on Windows and Linux are read whole: Tags used to take only the first 512-pixel
  tile of a phone's tiled HEIC.
- Videos: the AI now looks at one frame from each shot (shot changes are found from keyframes
  in a fraction of a second), longest shots first, instead of only evenly spaced moments.
  Fingerprints still use the even frames, so duplicate matching is unchanged.
- Fixed: a very short video failed analysis when one sampled moment fell after its last
  frame; moments that don't decode are now skipped.

### Privacy wording
- Tags now makes two kinds of connection, neither carrying anything about your library: the
  update check and its download, and the one-time model download. "No network requests while
  it runs" is gone from the site, README and film; they now say your photos, tags and names
  never leave your computer, and the Privacy page lists the update check.

### Build and checks
- CI also runs Clippy (no warnings allowed; the 9 there were are fixed) and the end-to-end
  smoke test on all three systems, with the models cached.
- The FFmpeg build has its own workflow, run whenever `scripts/build_ffmpeg.sh` changes, so a
  broken build shows up before a release; the Release workflow calls it.
- Each release regenerates the crate licence list from `Cargo.lock` (cargo-about) and attaches
  the dav1d source next to FFmpeg's.
- GitHub Actions moved to versions that run on Node 24 (cache v5, upload-artifact v6,
  download-artifact v7).
- The film project's HyperFrames pin moved from 0.10.33 to 0.10.35 (check passes).

### Website
- No small capital labels above headings; pages open straight on their titles. "Free for Mac,
  Windows and Linux" moved into the ticks under the home page buttons.
- Features has a "The real app" gallery: screenshots of Tags itself, indexing the demo photos.
- The version on the Download page and in the footers follows the latest GitHub release.
- Fixed: when GitHub's API refused a request (it allows 60 an hour), every download button
  turned into "Coming soon". Now only a missing release does that; otherwise the fixed
  download links stay. The release is asked once per visit.

### Releases
- The Release workflow runs only by hand (Actions > Release > Run workflow), so pushing to
  `main` never publishes a release.

### Repository
- README rewritten: banner, download table with direct links, new screenshots of the current
  app (Library, search, viewer, editor), and the reference sections (measurements, command
  line, project layout, vocabulary) folded away. Corrected: 567 labels in `src/vocab.rs`,
  shortcuts for Windows and Linux, and the checks that actually run.
- THIRD_PARTY.md rewritten as a grouped list (models, libraries, FFmpeg, data, optional
  captions, website and film); `assets/bin` and `assets/models` READMEs describe `setup.sh`.
- Removed: `scripts/package.py` and its unused `embed-assets` feature (replaced by the
  `bundle_*.sh` scripts), `docs/VALIDATION.md` (out of date; CI and `smoke_test.py` cover it)
  and the screenshots of the pre-0.0.1 interface. `about.toml` moved to `packaging/`.
- Code: removed two unused functions (`fingerprint::quantize`, the AI text `query`), and the
  build without AI (`--no-default-features`) compiles without warnings.

## 0.0.2 (released 2026-12-11)

A photo editor with on-device AI, search by the text in pictures, scene tags (indoors/outdoors,
people/place/object photos), more detailed people tags, right-click menus, smooth zoom, Move to
Trash, an experimental hidden-content check, a cleaner viewer and a redesigned Settings.

### Search the text in pictures

- Tags now **reads the text in every picture** (screenshots, signs, receipts, documents,
  posters) in the background, on this Mac, with **PP-OCRv6 small** (PaddlePaddle, Apache-2.0).
  The words are not added as tags: they are kept with the item and searched with everything
  else, so typing a word that appears in a picture finds it, in instant search and in the full
  results.
- The viewer has a **Text in the picture** section (folded, with the first words as its
  summary) listing the lines read, the words you searched for highlighted, and **Copy text**.
- Runs after a picture's AI tags, one picture at a time, and steps aside like the rest of
  indexing; the status bar says *Reading text* with the number left. An existing library is read
  on the next launch (67 pictures took a few minutes here). Settings → People & AI → **Read
  text in pictures** turns it off.
- Latin script, Chinese, Japanese and more (an 18,708-character dictionary). Pictures are read at
  up to 960 px on the long side; lines read with less than 80% confidence are dropped, so stray
  marks don't become words.

### More detailed people tags

- 27 new tags describe people: what they're doing (*person jumping*, *person climbing*,
  *person in the water*, *person on a boat*, *person riding a horse*, *person with a dog*,
  *person holding a baby*, *person drinking*, *person eating*, *person playing football*,
  *person playing basketball*, *person playing drums*, *performer on stage*, *audience*), who
  they are (*musician*, *athlete*, *chef*, *soldier*, *police officer*, *construction worker*)
  and what they wear or look like (*sports jersey*, *apron*, *cowboy hat*, *hard hat*,
  *graduation gown*, *blonde hair*, *silhouette of a person*). Each also adds its broader tag
  (*sports*, *music*, *clothing*, *dog*, *hat*…).
- They are chosen in their own pass, after the main tags, so they never push a main tag out; at
  most two per photo, only when the photo shows people, only when they clearly beat the
  alternatives, and only when something they need is in view (a dog for *person with a dog*,
  water for *person in the water*). Selfies, close-ups and passport photos get none, since a
  hand near a face was read as eating or drinking.
- Worked out from the embedding already stored, so an existing library gets them at the next
  launch without analysing anything again. Removed ones stay removed.

### Right-click menus

- **Editor**: right-click the picture for **Copy picture** (⌘C, the edited picture at full
  size), **Save copy** (⌘S), **Save as…** (⇧⌘S, choose the folder and name), Undo, Redo, Show
  the original, Zoom in, Zoom out, Fit, Rotate left/right, Flip, Auto adjust, Enhance…, Remove
  background, Show original in Finder and Undo every edit.
- **Viewer**: Copy picture (⌘C, the original file at full size), Edit a copy, Zoom in/out, Fit,
  Show in Finder, Copy file path and Move to Trash.
- **Library grid**: Open, Edit a copy, Copy picture, Select, Show in Finder, Copy file path and
  Move to Trash; on a selection, Edit tags, Organize, Clear selection and Move to Trash for all
  of it. The web view's own menu (*Download Image*, *Open Image in New Window*) no longer
  appears; text fields and selected text keep theirs.
- Copied pictures go on the clipboard as an image (PNG and TIFF), ready to paste into any app.

### Smooth zoom

- Zoom in the viewer and the editor now **glides**: the mouse wheel zooms in eased steps around
  the pointer, the trackpad pinch follows your fingers, and double-click, `+`, `−` and `0` ease
  too. A mouse wheel and a trackpad are told apart, so a trackpad swipe pans a zoomed picture
  instead of zooming.
- The picture stays sharp while zoomed: the viewer swaps in the original file, and the editor
  redraws its preview with more pixels once a zoom settles (up to the picture's own size).
- The editor has a zoom bar (−, percentage, +) and pans by dragging, with the middle button, or
  with Space held while drawing. Crop always shows the whole picture.

### Search palette

- **⌘T** opens instant search, as do Control-T, ⌘K and `/`.
- Only the **last 4 searches** are remembered (was 6). Each has an **×** to forget it, **Clear**
  forgets them all, and ⇧⌫ forgets the highlighted one.

### Scene tags

- Every photo now says **indoors** or **outdoors** and what kind of photo it is: **people
  photo**, **place photo**, **object photo** or **animal photo**. Logos, banners, screenshots
  and artwork are tagged **graphic** instead and get neither. Worked out from the SigLIP 2
  embedding already stored for each item against averaged prompt vectors
  (`assets/models/scene.json`), so nothing is analysed again: an existing library gets them a
  few seconds after launch.
- More detail from facts already known: **vertical / horizontal / square / panoramic**,
  **1 person / 2 people / 3+ people** (people, not faces: a photo strip of one person is one
  person) and **morning / afternoon / evening / night time** from the camera's own clock (EXIF
  only, never file dates).
- Too close to call stays untagged rather than guessed, and passport photos get no
  indoor/outdoor tag (a plain backdrop says nothing). Removed scene tags stay removed.
- The viewer groups tags as *In the picture*, *Scene* and *File*, each scene tag explaining
  where it came from on hover. The library's tag strip starts with the scene group.
- **Search understands synonyms and plurals**: *outside*, *outdoor*, *exterior* find outdoors;
  *inside*, *interior* find indoors; *person*, *portrait*, *scenery*, *things*, *night* and
  others map to their tags; *beaches* finds beach. Instant search suggests the matching tag
  (typing *outside* offers **outdoors**).

### Move to Trash

- **Move to Trash** in the viewer (⌘⌫), for a selection (the selection bar, or ⌘⌫), and for a
  single copy under *Stored at* when a file is stored in more than one place.
- Always asks first, saying how many files and copies, how much space, and that they can be
  put back from the Trash. Files go to the system Trash on macOS (via NSFileManager, so no
  Finder permission prompt), Windows (Recycle Bin) and Linux (freedesktop Trash); nothing is
  deleted outright.
- Files inside a Photos or Photo Booth library are never touched (they'd break the library) and
  the dialog says which were skipped. Tags forgets the trashed copies, keeps a record in the
  path history, and no longer indexes the Linux Trash folder (`.Trash`/`.Trashes` were already
  skipped).

### Viewer

- **Folding sections.** Only the tags and the actions are always shown. People, Details, Camera &
  file, Looks similar, Stored at and Technical details fold into one line each, with a short
  summary on the right (names, size, camera, folder…). All start folded when Tags opens; a
  section you open stays open as you move between photos, until Tags quits.
- **Actions** are a tidy grid of icon buttons: a full-width **Edit** (with its **E** shortcut
  shown), then Select, Show in Finder, Check integrity and Analyse again.
- **Zoom** works like a map: over the picture the mouse wheel and the trackpad pinch zoom in
  around the pointer, two-finger swipes pan once zoomed, touch screens pinch and drag; elsewhere
  the page scrolls normally. Also double-click (2×), `+` `−` `0`, and arrow keys to pan.
- **Sharpness**: the thumbnail shows at once, then the 1600 px preview, then the original file
  for large pictures, each swapped in only after it has decoded; neighbours are preloaded.
- **Click a colour to copy it** as Hex (default), RGB, HSL or the nearest colour name
  (Settings → Appearance → Colours).
- Faces: *Same as…* (merge into an existing person), *Move to…*, drag one face onto another to
  merge them, or **Not a face** for posters, statues and patterns. A removed face is remembered
  by its position, so analysing again doesn't bring it back; ⌘Z restores it.
- **Edit** (or **E**) opens the photo editor.

### Photo editor

- Opens the original at full resolution (formats the web view can't draw open as the 1600 px
  preview, and the editor says so). Edits stay a recipe until saved, so the preview stays quick.
- **Adjust**: exposure (in linear light), brightness, contrast, highlights, shadows, saturation,
  warmth, tint, sharpness (unsharp mask), grain, vignette and blur. Double-click a slider to
  reset it.
- **Filters**: Vivid, Warm, Cool, Chrome, Drama, Fade, Matte, Vintage, Sepia, Mono and Noir,
  previewed on the picture and added on top of your adjustments.
- **Crop**: free, original, square, 4:5, 3:2, 16:9 and 9:16; rotate left or right, flip, and
  straighten up to ±45° (zooming just enough to keep the corners filled).
- **Markup**: pen, box and arrow in eight colours or any colour, adjustable thickness, and
  *Hide area*, which pixelates faces, plates or text.
- **AI** (on this Mac, only when clicked):
  - **Enhance** with **Real-ESRGAN General x4v3** (1.2 M parameters, 4.8 MB) at **any size**:
    *Same size*, *×2* or *×4*. It used to be greyed out for anything above 2.1 MP (×2) or 1 MP
    (×4), which is nearly every camera photo; now large pictures are worked on at up to 3 MP
    and the result resized to the size you picked (up to 64 MP; ×4 is offered only when the
    result fits). 128 px tiles with 8 px of overlap so no seams show. A 12 MP photo takes
    about 43 s at same size or ×2 (measured: 42.7 s and 43.2 s).
  - Shows an **estimate** before you start, then a **progress bar** with the time left, and a
    **Stop** button that ends the run within about a second (ONNX Runtime's run termination),
    leaving the picture unchanged.
  - **Strength** slider after Enhance blends the result with the picture before it, since
    Enhance can smooth fine texture on sharp photos.
  - *Remove background* with **BiRefNet-lite** (about 56 M parameters, 224 MB) at 1024 × 1024, mask
    scaled back to full size; about 7.5–10 s on the CPU, also stoppable. Saves as PNG with
    transparency.
  - Only one AI tool runs at a time. Both replace the working picture and can be undone like
    any edit.
- **Redesigned editor**: an icon rail (Adjust, Filters, Crop, Markup, AI) beside the picture, a
  side panel with titled groups, and a header with undo, redo, Compare, Revert, the format and
  *Save copy*. Every slider has its own icon (sun for brightness, half-circle for contrast,
  thermometer for warmth…), fills from its resting point, shows its value and is marked when
  changed; double-click resets. **Auto** sets exposure, contrast, highlights, shadows and
  saturation from the picture's histogram, shown live above the sliders. Crop ratios are drawn
  as shapes (5:4 added); Markup tools and AI tools are cards with a short explanation.
  **Compare** also on the `\` key, with an *Original* badge while held.
- **Compare** (hold) shows the original; **⌘Z / ⇧⌘Z** undo and redo inside the editor; **⌘S**
  saves; Esc twice discards.
- **Save as copy** draws everything once more at full resolution and writes a new file beside
  the original, `name (edited).jpg`, then `(edited 2)` and so on: JPEG at quality 95 or
  maximum, or lossless PNG. **The original is never opened for writing.** The copy keeps the
  original's EXIF (date, camera, place) with orientation reset, since rotation is applied. In a
  Photos or Photo Booth library, or a folder that can't be written, copies go to
  *Pictures › Tags edits*. The folder watcher indexes the copy like any new file.

### Experimental: hidden-content check

- Off by default (Settings → Experimental). When it's off nothing about it is shown; when it's
  on, the viewer gets *Inspect for hidden content* (**I**). It runs only when clicked, on one
  file, and only reads it.
- JPEG: walks every segment; reports comments, unknown APP segments and data after the end
  marker. Normal extras are recognised and labelled: EXIF, XMP, colour profiles, MPF extra
  pictures (depth maps, HDR gain maps), Google/Samsung motion-photo videos, Samsung trailers,
  Content Credentials (C2PA), and the camera tuning data vivo, OPPO, Xiaomi and MediaTek phones
  write.
- PNG: every chunk with its checksum; text chunks shown; unknown or private chunks; data after
  `IEND`. GIF: comments, unknown application blocks, data after the trailer. WebP/RIFF: data
  past the declared size. MP4/MOV: top-level boxes walked without reading the media; unknown
  boxes, filler boxes with content, and data after the last box.
- Archives, PDFs, programs and databases embedded anywhere (ZIP, RAR, 7z, PDF, ELF, Mach-O,
  Windows PE, PGP, SQLite), each signature sanity-checked so random bytes rarely match.
- Lossless pictures (PNG, BMP, TIFF): a chi-square test on the lowest colour bit (Westfeld &
  Pfitzmann) over the first 5%, 10%, 25%, 50% and all of the picture, giving the probability
  of sequential LSB hiding.
- Gives an overall likelihood and verdict; anything found can be **extracted** into a folder
  you choose as a new file.
- It can't see hiding done inside JPEG compression (steghide, F5, OutGuess) or data spread
  through video frames, and it says so.

### Settings

- Redesigned: a category list on the left (Library, Appearance, Indexing, People & AI,
  Captions, Experimental, About) that follows as you scroll, and each group as a card of rows,
  each with a title, a one-line explanation and its control on the right: toggles, numbers with
  their unit (%, MB, sec, min), segmented choices.
- Changes are no longer saved with a button at the bottom of a long form: a floating bar
  appears only when something has changed, with **Save changes** and **Revert**.
- About shows the version, the data folder, open at login, quit, and the credits. **Open at
  login** is a single switch (was two buttons) showing whether Tags really opens at login.
- **Sidebar**: each section (Photos, Videos, People, Events, Duplicates, Moved or deleted) can
  be *Shown*, shown *On hover* over the sidebar, or *Hidden* behind **More**.

### Look and feel

- The Tags logo swings on its string, with a passing shine, when you point at it (skipped with
  *Reduce motion*).
- File-type chips (JPEG, PNG, GIF…) are solid, so unselected ones no longer look cut off.
- Grid thumbnails are **768 px** (was 512) with a Catmull-Rom filter at JPEG quality 86, sharp on
  Retina screens. Older thumbnails are remade a few at a time while Tags is idle.

### Diagnostics

- Ignoring a folder removes everything at or under it from the library: files, read errors,
  queued work and analysis errors, including subfolders (also re-applied at every start).
- Items that couldn't be analysed are grouped by folder (a Photos or Photo Booth library counts
  as one folder) with *Retry these* and **Ignore folder**, and each file has Retry and
  **Ignore**.

### Windows and Linux

- Tags now runs on **Windows** (x64) and **Linux** (x64 and arm64) as well as macOS, from the
  same code. `scripts/setup.sh` fetches the pinned, SHA-256-checked runtime for each system
  (Microsoft's CPU build of ONNX Runtime 1.22 on Windows); `scripts/bundle_windows.sh` and
  `scripts/bundle_linux.sh` make a folder and an archive (`.zip`, or `.tar.gz` with
  `install.sh`, which adds Tags to the applications menu).
- On Windows and Linux the app keeps the system title bar (dark), has no menu bar, and the page
  handles the same shortcuts with Ctrl (Ctrl+K or Ctrl+T search, Ctrl+O add a folder, Ctrl+1/2/3,
  Ctrl+, settings, Ctrl+Q quit). Wording follows the system: Ctrl instead of ⌘, "this computer",
  and the Recycle Bin on Windows. The window and taskbar show the Tags icon; Windows gets it in
  Tags.exe too, and opens no console window, also for ffmpeg and other helpers.
- Fixed for Linux: the page loaded from an address only Windows serves (a blank window), and
  WebKitGTK dropped request bodies, so edits, merges and settings didn't save.
- `scripts/smoke_test.py` checks a build end to end on any system. GitHub Actions now builds and
  tests on macOS, Windows and Linux.
- Releases are automatic: every push to `main` that changes the app builds, checks and
  publishes all four packages as the release for the version in `Cargo.toml`, at fixed
  download links the website uses.
- The packages ship FFmpeg 9.0.3 built from the official source under the LGPL
  (`scripts/build_ffmpeg.sh`; source attached to each release), in place of the downloaded
  GPL builds, and a `licenses` folder with every licence text and notice, including all Rust
  crates (cargo-about).

### Website and film

- A website in `site/` for GitHub Pages: dark only, in the app's own palette, typeface and
  luggage-tag logo. It has separate pages: Home (a live search that types for itself, the
  measured numbers and a card for each page), Features (with how it works), Film, Privacy,
  Download (a card per system, the visitor's first) and About, which says why Tags exists.
  Building from source is described in the README, not on the site.
- `demo.html` is the app in the browser: search palette (⌘K, ⌘T or Ctrl-T, four removable
  recent searches), tag and colour filters, the viewer with text, colours and look-alikes,
  People you can name, Text in pictures and Animals. Its 76 photos (Unsplash licence) were
  indexed by Tags itself and exported by `scripts/build_site_demo.py`, which lists the few
  corrections made to the demo data; `site/assets/js/search.js` ports Tags' search rules.
- A 52-second film (`promo/`, HyperFrames), shown on the site and downloadable as 1080p MP4.
  Music: "Future Business" by Marco Margna (CC BY 3.0); sound effects are credited on the
  About page.
- GitHub Actions: `pages.yml` publishes `site/`; `ci.yml` and `release.yml` are described above.

### Fixes

- Quitting no longer makes macOS report a crash: ONNX Runtime's C++ globals aborted while the
  process tore them down, so once the runtime is loaded Tags now ends the process before that
  step.
- `scripts/setup.sh` expected an outdated checksum for `labels.json` and stopped there; it now
  verifies every file. Its closing hint no longer says Tags opens in the browser.
- The README's download size is corrected to about 760 MB (it still said 470 MB).
- Messages shown while a dialog (such as the editor) is open now appear above it.
- **Escape** reliably closes the topmost window (search, editor, viewer, sheets); the web view
  didn't always pass it on. In the viewer it still zooms out first, and in the editor it still
  asks about unsaved edits.
- The editor no longer warns about unsaved edits after you've undone them all.
- The Enhance size buttons no longer wrap out of their box (*Same size* broke onto two lines), and
  the size tooltip that covered the estimate is gone.

### Data format

- New tables (created on first launch, `user_version` stays 5): `rejected_faces` (removed faces:
  picture, box, frame, and enough to restore them), `thumb_v` (which thumbnails are already
  768 px), `scene_v` (which items have the current scene tags; version 2 adds the people
  details) and `ocr` (the text read from each picture, with the reader's version). Tags with
  source `scene` and `detail`. The search index includes the text read.
- Trashed copies are recorded in `path_history` as `trashed`.
- Window preferences (sidebar sections, colour copy format, experimental check) are stored in
  the web view's local storage, like the theme. Which viewer sections are open is kept in memory
  only.

### API

- `GET /api/edit/tools`, `POST /api/edit/enhance`, `/api/edit/cutout`, `/api/edit/save`,
  `/api/inspect`, `/api/inspect/extract`, `/api/face/remove` (see `docs/API.md`).
- `GET /api/edit/progress` and `/api/edit/estimate`, `POST /api/edit/stop` (Enhance and Remove
  background progress, time estimates and stopping); `POST /api/trash` (plan, then move to the
  Trash). `/api/tags` returns the 60 most used tags (was 40).
- `POST /api/edit/copy` (a picture to the clipboard: PNG bytes, or an item's file with `?hash=`);
  `/api/edit/save?to=chosen` writes where the user picked in the Save dialog; `GET
  /api/autostart` (whether Tags opens at login); `/api/status` adds `text` (pictures read, total,
  whether the models are present); `/api/detail` adds `text`.

### Models and data files (SHA-256)

| File | SHA-256 | Source and licence |
|---|---|---|
| `assets/models/real_esrgan_general_x4v3.onnx` | `604aa55f73e84ffc2e423289c5e3973478476a67c8bf0b6ac85d8ed1958dd35e` | Real-ESRGAN General x4v3 (Xintao Wang et al.), BSD-3-Clause; ONNX export by Qualcomm AI Hub v0.68.0 (zip `b9201fd659b77335fcd746bde63d30a989c86a6f479744127a7678df806682c5`) |
| `assets/models/real_esrgan_general_x4v3.data` | `512d0ec9940c2e9d85d27f2952f12a0b77b7841dc22df4ce9f3ea458bc98f37f` | its weights, same zip |
| `assets/models/scene.json` | `12315cafe8837cda9c53f50a6a1e24e7c0fd9f13e03cb1178463bf46cf7fc37b` | Averaged SigLIP 2 text vectors for the scene prompts (Apache-2.0 model), made by `scripts/precompute_scene.py`; ships with the source and is verified by `setup.sh` |
| `assets/models/ocr_det.onnx` | `d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e` | PP-OCRv6 small text detection (PaddlePaddle), Apache-2.0; PaddlePaddle/PP-OCRv6_small_det_onnx revision `28fe5895`, 9.9 MB |
| `assets/models/ocr_rec.onnx` | `5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634` | PP-OCRv6 small text recognition (PaddlePaddle), Apache-2.0; PaddlePaddle/PP-OCRv6_small_rec_onnx revision `b8f84f0b`, 21.2 MB |
| `assets/models/ocr_dict.json` | `a6aaf6650c339de9db6789590125d7cda1fbeeb5c7fd29897132fa99b18fe927` | The recogniser's 18,708-character dictionary from its `inference.yml`, made by `scripts/precompute_ocr_dict.py`; ships with the source |
| `assets/models/labels.json` | `c8a906104aa49a6730a868cb216cc74b7f97c2df0ae8dc81706f55a70eea42ff` | Updated: 567 labels (27 people details added; the 540 existing entries are unchanged byte for byte) |
| `assets/models/birefnet_lite.onnx` | `5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333` | BiRefNet-lite (Peng Zheng et al.), MIT; onnx-community/BiRefNet_lite-ONNX revision `de15b22b` |

### Measured

- **Enhance**, 24 Flickr30k photos shrunk 4× and restored: PSNR 22.70 dB vs 22.97 dB for
  bicubic (PSNR penalises the detail a GAN-trained model invents). Side by side it gives clearly
  crisper edges and lettering but smooths fine texture such as grass, stubble and fabric, hence
  the Strength slider.
- **Remove background**: clean cut-outs on portraits, pets, sports, crowds and a wedding group
  in a visual check of Flickr30k photos; 7.9–8.7 s per picture (fp32), against 10–15 s for the
  half-size fp16 file, which is why fp32 ships. Core ML was tried and took over 10 minutes to
  compile the model, so it isn't used.
- **Indoors / outdoors** on 285 SUN397 photos (57 scenes, 105 indoor): 97.2% right (indoor
  100%, outdoor 95.6%); leaving the closest 1.8% untagged, 98.2% of the rest. The obvious
  alternative, the existing "indoor room" vs "outdoors" tags, managed 64.9%; scene-name label
  sets 91.9–93.3%.
- **People / place / object / animal photo** on 1,216 benchmark photos (SUN397, Food-101,
  Oxford pets, Flickr30k): 93.7% (people 96.8%, place 81.4%, object 100%, animal 98.3%). Places
  that are mostly about one thing (an aquarium, a cockpit) are its main error.
- **Photo vs graphic**: 0.25% of the benchmark photos were called graphic; every logo, banner,
  palette and artwork in the test library was.
- **Enhance at any size**: a 4032 × 3024 photo in 42.7 s at same size and 43.2 s at ×2 (8064 ×
  6048); ×4 is refused there (195 MP). Stop ends a run in under 1.5 s (unit test). Core ML was
  measured per tile against the CPU (159 ms): 186–220 ms on the Neural Engine, GPU or both, so
  the CPU stays.
- **Text in pictures**, Tags' own reader on 460 pictures (words found / words read that were
  right): 60 app and web screenshots 98.0% / 98.4% (median 1.1 s each); 100 CORD receipt photos
  94.9% / 91.3% (0.25 s); 300 Total-Text photos of curved and stylised text in the street 52.5%
  / 64.4% (0.14 s). Four threads. PP-OCRv6 small was picked over PP-OCRv6 tiny (41% / 91% on the
  last two sets) and PP-OCRv5 mobile English (50% / 93%); reading at 1280 or 1600 px instead of
  960 gained nothing, and dropping lines under 80% confidence raised precision by 6 points with
  no loss of recall. Your library: 34 of 67 pictures had text.
- **People details** on Flickr30k photos whose captions mention people: 0.48 details per photo,
  72.6% of them named by the captions (a strict check, since captions leave a lot out). The gate
  was chosen by sweeping it (0.03: 71.3%, 0.025: 72.6%, 0.02: 73.5% with fewer tags). On the
  test library, mostly selfies, none were given; before the selfie and evidence checks, 10 were,
  all wrong.
- **Hidden-content check** on all 22 pictures in the test library: no false alarms (phone
  camera data recognised as normal); unit tests confirm it finds an appended ZIP or PDF and
  random LSB embedding (probability above 0.9; a photo-like clean picture stays below 0.2).

### Known limits

- Scene tags read the whole picture: a place photo that is mostly one thing (an aquarium, a
  cockpit) can be called a people, object or animal photo, and a window view may read as
  outdoors.
- Remove background treats things in front of the subject (bars, fences) as background, which
  can leave gaps; Enhance can't recover detail that isn't there and may smooth textures.
- Text reading is weak on curved, stylised or tiny text (about half the words in street photos)
  and can't read handwriting well; small print in a large photo may be too small at 960 px.
- People details are deliberately rare: they skip selfies and close-ups, and need the scene to
  show what they describe.
- The editor draws on a canvas, so very large pictures (beyond about 60 MP) may be slow or
  refused by the web view; animated GIFs are saved as one frame.

## 0.0.1 (2026-12-10)

The first numbered version. It collects everything built so far (internal builds were labelled
0.1 to 0.4 before numbering was reset to 0.0.1).

### App

- Native Mac app in Rust: its own window (tao + wry, the system WKWebView), native menus (muda)
  and folder pickers (rfd). No local server and no network port: the page talks to Rust over a
  private `tags://` scheme, under a strict content security policy.
- One instance at a time; launching again brings the running window forward. Closing the window
  keeps indexing in the background; **⌘Q** quits. Optional *Open Tags at login*.
- Data lives in `~/.tags` (`library.sqlite3`, `thumbs/`, `config.json`); override with `--data`
  or `TAGS_DATA`. Libraries from older locations are moved there on first launch.
- Command line: `tags`, `--hidden`, `scan`, `doctor`, `status`, `verify <hash>`,
  `autostart install|remove`, `serve`.
- Packaged as `dist/Tags.app` by `scripts/bundle_macos.sh` (ad-hoc signed; see *Known limits*).

### Indexing

- Three stages, each draining its queue before the next: **Find** (names, sizes, dates; cheap,
  starts the moment a folder is added), **Read** (hash, metadata, thumbnail; up to 6 files at
  once) and **Tag** (on-device AI, one item at a time).
- The queue is stored in the database, so it survives restarts. Folder changes are watched live.
- **Indexing queue** panel (click the sidebar status card or press **⌘J**): counts per stage, the
  item being worked on, what's next, recent results, pace, time left, pause and resume.
- A resource governor pauses work while other programs keep the CPU busy or memory is short.

### Search and browsing

- Instant search (**⌘K**, **⌘F**, Ctrl-T or `/`): people, tags, events and photos as you type,
  under 10 ms per keystroke on a 100,000-item test library (SQLite FTS5 with prefix indexes).
- Justified photo wall grouped by month, infinite scroll, sort by date or size.
- Filters: type, colour, camera, date range, file size, duration, resolution, codec, orientation,
  person, event, tag, duplicates, missing files, and **near** (taken within about 1 km).
- Colour row above the tags: click a colour to see pictures containing it.
- Tag strip: the most common tags, then file types (JPEG, PNG, GIF…).

### Viewer

- Full-screen viewer with arrow-key navigation; videos stream in place (range requests).
- Zoom: pinch, ⌘-scroll, double-click, `+` `−` `0`.
- Badges: quality (**8K / 4K / Full HD / HD / SD** by the longer side: ≥7680, ≥3840, ≥1920,
  ≥1280, smaller), megapixels, file format, duration.
- **Camera & file** details read from the file: lens, aperture, shutter, ISO, focal length (and
  35 mm equivalent), exposure, metering, flash, white balance, scene, orientation, colour space,
  altitude, direction, time zone, software, artist, copyright, description, file dates.
- Colours with how much of the picture each covers.
- Place name and *Photos taken nearby*.
- Faces in the picture: name them, or *Change ▾* to move a face to another person.
- Show in Finder, check file integrity, analyse again, technical details (all hashes).

### Tags and on-device AI

- **Image model**: SigLIP 2 base/16-224 (ONNX, CPU). 540-label vocabulary (`src/vocab.rs`):
  scenes, objects, clothing, food, animals, documents, screenshots and more. Text vectors are
  precomputed in `assets/models/labels.json` (format 2), so the text model never ships.
- **Selection rule**: rank by *cosine − 0.5 × the label's average cosine over 1,000 everyday
  photos* (Flickr30k test set), so specific labels beat ones that match everything; keep up to 6
  within 0.02 of the best; never below max(0.07, top − 0.03). Broader tags are added (ramen adds
  food, couple adds people).
- **Decisions from several sources**: the image model is overruled when another measurement
  disagrees.
  - Face detector: "couple", "friends", "people hugging" and other group labels need two or more
    faces; "passport photo" and "close-up of a face" can't have three or more; "smiling person"
    needs a visible face.
  - Measured colours: "Holi" needs three or more vivid colours in the pixels.
  - Visible evidence (gates): dishes need "food" or "meal"; festivals and "engagement" need a
    festival, party, wedding or ceremony, and Diwali needs lamps, lights or fireworks, Christmas a
    tree, lights or gifts, engagement a ring or flowers, a birthday party a cake or balloons;
    saree, lehenga, kurta, hijab and turban need "traditional clothing". Nothing is inferred from
    who is in the picture. No gender or age labels.
  - Screen labels (code editor, web page…) only when the picture is a screen.
- **Colours** measured from pixels (96×96, HSV): red, orange, yellow, green, teal, blue, purple,
  pink, brown, beige, black, white, gray, plus "black and white" and "colorful". Small areas
  count (3% for vivid colours), so a red umbrella is found by "red".
- **File-type tags**: jpeg, png, gif, heic, webp, avif, tiff, bmp, svg, raw, mp4, mov, mkv, webm,
  avi, 3gp. "meme" and "screenshot" come from the image model.
- **Places**: GPS coordinates are named offline from 31,812 GeoNames towns and cities
  (`assets/places.tsv`): city, region and country tags. Distance is weighed against size, so
  central Paris is "Paris" rather than a district. Searchable like any tag.
- **Edit tags** on one picture or many: select with ⌘-click, ⇧-click or the tick; *Edit tags*
  in the selection bar; *Select all*. Remove any tag (AI, file type, place or your own), add your
  own or pick from the vocabulary. Removed tags stay removed when a picture is analysed again.
- Optional captions (off by default): bundled SmolVLM, local Florence-2, or an OpenAI-compatible
  endpoint you choose (HTTPS and explicit consent required).

### People

- **Faces**: YuNet detection (each face re-detected in a close crop on large photos), 5-point
  alignment, SFace identity (128-d, stored as int8). Faces under 40 px count towards the people
  tag but aren't used for identity.
- **Grouping**: a face joins the person whose closest face scores ≥ **0.38** (*Face match strictness* in Settings);
  in the same picture only at ≥ 0.45, or when another photo matches at ≥ 0.55. Named people
  win ties. After each analysis run, people whose faces match at ≥ 0.60 are joined, unless you
  said they are different.
- **Merging**: drag one face onto another; *Same as…* on any person or face (likely matches
  first); *Merge…* to pick several; *Might be the same person* suggestions with *Same person*
  and *Not the same* (remembered).
- **Unmerge**: people combined into someone can be taken out again from *Unmerge…*, even after
  later edits; they are then kept apart automatically.
- In a person's photos, a picture with several faces rings that person and shades the rest.
- Face crops fall back to the saved thumbnail when the original can't be read.

### Undo

- **⌘Z** (Edit → Undo) or *Undo* on the message after each change takes back tag edits, merges,
  "not the same" and moved faces, newest first, up to 200 steps. While typing, ⌘Z undoes text.

### Events, duplicates, organizing

- Events: photos close in time, from the same camera and place, named from their content.
- Duplicates: byte-identical copies anywhere are one item with several paths; near-duplicates
  under *Looks similar* (perceptual hash and image embedding).
- Organize: copy or move selected items into a folder, or People / Non-people folders, with a
  preview first; nothing is overwritten and moves are verified byte for byte.

### Diagnostics and settings

- Diagnostics lists folders and files that couldn't be read, with **Retry**, **Ignore** and
  *Retry all*; ignored paths with *Stop ignoring*.
  Folders macOS protects explain why and open *Privacy & Security → Full Disk Access*.
- Settings: folders, themes (Graphite, Ink, Forest, Paper, each previewed as a miniature
  window), face match strictness, captions, open at login.

### Formats

- JPEG, PNG, WebP, GIF, TIFF, BMP, AVIF and common video formats; on a Mac also HEIC, ProRAW/DNG
  and camera RAW (CR2, CR3, NEF, ARW, RAF, ORF, RW2…) through macOS's own decoder.

### Hashes and identifiers

| What | How | Used for |
|---|---|---|
| Content hash | **BLAKE3** of the whole file, 64 hex characters | The item's identity: copies anywhere are one item; *Check file integrity* re-hashes and compares |
| Visual hash | 64-bit **DCT perceptual hash** (32×32 grey, 8×8 low frequencies, median split), 16 hex | Near-duplicates (Hamming distance) |
| Frame hashes | Perceptual hash per sampled video frame | Similar videos |
| Fingerprint | **BLAKE3** of a summary of how the item looks: visual and frame hashes, palette, size, capture time, camera | Shown under *Technical details*, a stable summary of the picture independent of its file bytes |
| Image embedding | SigLIP 2, 768-d, stored as int8 | Tags, *Looks similar* |
| Face embedding | SFace, 128-d, stored as int8 | People |

### Data format

- SQLite `user_version` **5**. Tables: `assets`, `locations`, `path_history`, `tags`, `people`,
  `faces`, `events`, `queue`, `search_index` (FTS5), `not_same`, `merges`, `rejected_tags`,
  `undo_log`.
- Tag sources: `ai`, `user`, `color`, `format`, `place`, `metadata`, `event-inferred`.
- Migrations: schema 4 re-analyses everything with the 540-label vocabulary and coverage colours,
  and replaces old resolution tags with 8K / 4K / Full HD / HD / SD; schema 5 adds file-type
  tags. Names, merges and your own tags are kept.

### Models and data files (SHA-256)

| File | SHA-256 | Source and licence |
|---|---|---|
| `assets/models/vision_model.onnx` | `8517ae360bc546c43559d552ae5894ec576138755f313d26157d9271fc68b485` | SigLIP 2 base/16-224 ONNX (upshift export of google/siglip2-base-patch16-224), Apache-2.0 |
| `assets/models/vision_model.onnx_data` | `c97378996ce898160a3f93b6a65cbf3c9bfa112a5926fc11c718e6f43548f54a` | as above |
| `assets/models/labels.json` | `7848e3462e0798849d6dd450d06cb304a6a0218f3e992ac7a5cb0b9fef92fd1d` | 540 label vectors from the SigLIP 2 text model, `scripts/precompute_labels.py` |
| `assets/models/yunet.onnx` | `8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4` | OpenCV Zoo YuNet, MIT |
| `assets/models/sface.onnx` | `0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79` | OpenCV Zoo SFace, Apache-2.0 |
| `assets/places.tsv` | `dc4a3e5fa16b74fe3097e231609f8a0c31f30b353768fdf54c1e88837e2e4bc5` | GeoNames cities15000, CC BY 4.0, `scripts/build_places.py` |
| `assets/bin/libonnxruntime.dylib` | `10b8fdb6c3541cf2c2d170264e0501f284658719e1441e0922c34e6e9b45cf7c` | ONNX Runtime 1.22.0, MIT |
| `assets/bin/ffmpeg` | `a2ad6f0fc42a3c8f5183ef1d53e906d6bb35478d14a6b67175c30ce6c17e9214` | FFmpeg static build |
| `assets/bin/ffprobe` | `c846d5db9d3b5bc33f987725e21f3ea14953931221c191575918e907ad6c18ff` | FFprobe static build |

### Measured

- **Faces**, LFW (6,000 standard pairs): SFace 99.43% best accuracy; only 0.1% of
  different-people pairs score above 0.35. AuraFace (ArcFace ResNet-100, 260 MB) was tested
  as a replacement or second opinion and scored 99.35%, and lower on a hand-labelled personal
  library (separation 0.960 vs SFace 0.995), so it isn't used.
- **Tags**, a second image model (CLIP ViT-B/32) combined with SigLIP 2 on 500 Flickr30k photos
  scored against human captions: top tag right 55.4% vs 52.4%, top-3 0.374 vs 0.361, but every
  95% interval included no change, so it isn't shipped (it would add 89 MB and time per photo).
- Search: 3 ms per library page and 4 to 9 ms per text search on 100,000 items.
- Indexing: about 0.6 s per photo for tags and faces on one laptop-class CPU core.
### Known limits

- Each rebuild of the app is signed ad hoc, so macOS forgets its Full Disk Access; protected
  folders (Photo Booth, Photos library) fail with "Operation not permitted" until access is
  granted again, then *Diagnostics → Retry all*. Signing with a stable certificate fixes this.
- Very blurry, masked or extreme side-on faces may still form their own person; merge them by
  dragging.
- Face groups are for organizing your own photos, not identity verification.
