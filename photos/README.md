# Tags for Android: checked

## Build 5 comparison

Android 13 on an ARM64 emulator and the Rust desktop release on macOS each passed 101 of 101 known-answer checks on the same 113 files. One intentionally truncated JPEG failed analysis as expected. Among the remaining 112 files, face counts agreed on all 112, AI tags differed on six and normalized OCR output differed on six. Android also passed all 55 search checks. The [comparison report](results/index_parity.json) lists the differences. Model checks used the emulator fixture runner without scheduled rests. The normal worker was separately checked with a simulated light thermal warning and scheduled a retry. These results do not measure temperature or battery use on a physical phone.

## Earlier checks

The Android app (0.0.5, full APK) was checked feature by feature on an Android 14 emulator, then
again on an Android 10 emulator (the oldest Android it supports), both arm64, on 16 December
2026, and on Android 11 and 13 emulators on 17 December. The library had the 76 website demo photos, the 10 demo faces and the 27 pictures and
short video in [`test-set/`](test-set/), 113 items in all, put on the device by
`scripts/android_check.py --push`. Every result below comes from the app itself: tags, text
and faces read from its index, and searches run through its own search code.

| What | Result |
|---|---|
| Pictures against known answers ([`test-set/expected.json`](test-set/expected.json)) | **100 / 101** on Android 14, 13, 11 and 10 |
| Searches, by word and by meaning ([`results/searches.json`](results/searches.json)) | **55 / 55** on all four |
| Same tags as Tags 0.0.4 on the desktop, same photos | **30 / 30** photos identical |
| Same number of faces as the desktop | **30 / 30** |
| Search by meaning: scores against the desktop model | same order, within 0.001 |
| Indexing 113 photos and videos from scratch | 93 to 151 s on the Android 14 emulator, about 65 s for 100 on Android 10; peak native memory 141 MB |
| Unit tests (tokenizer against the reference for 597 phrases, search logic, the photo and video editors against the desktop's code), full and lite | 22 / 22 |
| Photo editor: every tab, Enhance, Remove background and saving, by hand on both | all worked; see [the editor](#the-photo-editor) |
| Both editors driven over adb, the saved files read back (`android_check.py --edits`) | **8 / 8** on Android 14, 13 and 11 |
| Video edits: frames and sound (`video_checks.py android`, [below](#frames-and-sound-measured)) | **9 / 9** on Android 14, 13 and 11 |
| Hidden content checked automatically after tagging | every item on Android 14, 13 and 11; the hidden test files flagged, no false alarm |
| Crashes | none, on any |

## Screenshots

| | |
|---|---|
| [01](screenshots/01_library.jpg) | Library: every photo and video, newest first |
| [02](screenshots/02_search_explore.jpg) | Search before typing: screenshots, documents, receipts, places, and the things in your photos |
| [03](screenshots/03_search_receipt.jpg) | "receipt": both receipts, found by what they are, and a café photo |
| [04](screenshots/04_search_words_in_a_screenshot.jpg) | "bluetooth": a word read from inside a screenshot |
| [05](screenshots/05_search_place.jpg) | "paris": from the photo's GPS, offline |
| [06](screenshots/06_search_date.jpg) | "july 2019": the date from the photo's EXIF, not the day it was copied |
| [07](screenshots/07_search_dog_any_format.jpg) | "dog": JPEG, WebP, a sideways-stored photo, a duplicate and a video |
| [08](screenshots/08_search_by_meaning.jpg) | By meaning: "a castle on a hill surrounded by forest" (the JPEG and the HEIC copy) |
| [09](screenshots/09_search_by_meaning_2.jpg) | By meaning: "fireworks in the night sky" |
| [10](screenshots/10_people.jpg) | People, grouped by face on the phone |
| [11](screenshots/11_person_page.jpg) | One person's photos |
| [12](screenshots/12_naming_a_person.jpg) | Naming them |
| [13](screenshots/13_person_named.jpg) | Named |
| [14](screenshots/14_search_by_name.jpg) | "maya" finds the 5 photos grouped as her (two of them wrongly, fixed in 15–17) |
| [15](screenshots/15_person_faces.jpg) | Every face grouped as her: two are another woman |
| [16](screenshots/16_not_this_person.jpg) | "Not Maya?": take that face out |
| [17](screenshots/17_after_split.jpg) | Fixed: 4 photos, and only her |
| [18](screenshots/18_viewer.jpg) | A photo full screen |
| [19](screenshots/19_info_tags_and_text.jpg) | Swipe up: tags and the text read from the receipt, word for word |
| [20](screenshots/20_info_place_and_date.jpg) | Place (France, Paris, Île-de-France) and the 2019 date |
| [21](screenshots/21_tags_edited.jpg) | Editing tags: "skyscrapers" removed, "honeymoon" and "summer" added |
| [22](screenshots/22_search_your_own_tag.jpg) | "honeymoon" finds it |
| [23](screenshots/23_settings.jpg) | Settings: 112 of 112 tagged, text read in all 111 pictures, up to date |
| [24](screenshots/24_paused.jpg) | Indexing paused |
| [25](screenshots/25_search_video.jpg) | "sea dog" finds the video |
| [26](screenshots/26_video_info.jpg) | The video's tags, from both of its scenes (a dog, then the sea) |
| [27](screenshots/27_first_launch.jpg) | First launch, before any access is given |
| [28](screenshots/28_select_photos_only.jpg) | "Select photos": only the 3 picked are indexed and searchable, with a banner to allow all |
| [29](screenshots/29_denied_for_good.jpg) | After "Don't allow" twice, the button opens Settings and says where to switch access on |
| [30](screenshots/30_landscape.jpg) | Landscape: tabs down the side, 9 photos a row |
| [31](screenshots/31_landscape_viewer.jpg) | Landscape viewer |
| [32](screenshots/32_largest_text_people.jpg) | Largest system text (200%): People still fits its names |
| [33](screenshots/33_largest_text_search.jpg) | Largest system text: Explore cards keep their titles whole |
| [34](screenshots/34_damaged_file_android10.jpg) | Android 10: a damaged file says so, in the grid and the viewer |
| [35](screenshots/35_lite_some_of_the_words_android10.jpg) | Lite APK on Android 10: "a lion resting in the grass" has no photo with every word, so the ones with most of them come first |
| [36](screenshots/36_library_android10.jpg) | Android 10, with its three-button navigation |
| [37](screenshots/37_editor_adjust.jpg) | The editor: Auto, then contrast +48 (the adjusted ones are ringed) |
| [38](screenshots/38_editor_filter.jpg) | The Noir filter |
| [39](screenshots/39_editor_hold_for_original.jpg) | Touch and hold: the original |
| [40](screenshots/40_editor_crop_square.jpg) | Crop, with the Square ratio |
| [41](screenshots/41_editor_markup.jpg) | Markup: pen, box, arrow and Hide (pixelated, top right) |
| [42](screenshots/42_editor_enhance_progress.jpg) | Enhance running, with progress, time left and Stop |
| [43](screenshots/43_editor_background_removed.jpg) | A saved cut-out (PNG) opened again: the checkerboard is the see-through part |
| [44](screenshots/44_editor_landscape.jpg) | The editor sideways: tools on the right |
| [45](screenshots/45_editor_largest_text.jpg) | The editor at the largest system text size |
| [46](screenshots/46_editor_lite_android10.jpg) | Lite APK on Android 10: Enhance is there, Remove background is in the full APK |
| [47](screenshots/47_video_editor.jpg) | The video editor: a clip split in two, the second at 2×, a photo added, Vintage, 9:16 |
| [48](screenshots/48_video_editor_mono_9x16.jpg) | The Mono filter on video, cropped to 9:16, in the live preview |
| [49](screenshots/49_video_editor_photo_clip.jpg) | A photo as a 3 s clip, filled to 9:16 with the same look |
| [50](screenshots/50_video_saving.jpg) | Saving: progress and Stop |
| [51](screenshots/51_video_stopped.jpg) | After Stop: nothing saved, the edit still open |
| [52](screenshots/52_video_sound.jpg) | Sound: mute the video, or a clip's volume from 0 to 200% |
| [53](screenshots/53_make_video_from_photo.jpg) | *Make a video* from a photo's info |
| [54](screenshots/54_hidden_content.jpg) | Check for hidden content: a ZIP read out of a PNG's lowest bits, ready to save |

## What was checked

[`test-set/`](test-set/) has the 27 pictures and the video, made by
`scripts/android_test_photos.py` from the demo photos, and what each should give.
[`results/`](results/) has every check and its outcome: `picture_checks.json` and
`search_checks.json` from Android 14, `android10_*.json` from Android 10.

| Check | Passed |
|---|---|
| Text read: every word of each expected line (two receipts, tilted sign, parking sign, serif page, dark mode, contact card, two screenshots, logo, text over a photo) | 29 / 30 |
| Tags (receipt, document, sign, screenshot, dog, castle, cow, mountains, the video's dog) | 12 / 12 |
| Place from GPS: country and city (Paris, Tokyo, New York, Bengaluru, Sydney) | 10 / 10 |
| Date from EXIF | 5 / 5 |
| Same tags as the original after rotating (EXIF orientation), re-encoding (WebP, HEIC, GIF) or copying | 10 / 10 |
| Faces: a collage of four people finds them and puts each with the right person | 5 / 5 |
| Every picture and the video analysed without error, including 8000 px, a 6000 × 1000 panorama, 8 px, a transparent PNG | 28 / 28 |
| A truncated JPEG is marked failed, without stopping the rest | 1 / 1 |
| Searches by word: text, places, dates, tags, plurals ("dogs"), people, video, and a word that should find nothing ("zebra") | 43 / 43 |
| Searches by meaning: the best match is the right photo | 12 / 12 |

Also checked by hand, in the app:

- Naming a person, then finding them by name
- Taking a wrong face out of a person
- Adding and removing tags. A removed tag stays removed, and added tags stay, after the photo is analysed again.
- Deleting a photo takes it out of the index and search, about 30 s later
- Pausing indexing holds new photos back, and resuming analyses them at once
- The signed release APK (shrunk by R8) indexes, searches by meaning and shows people the same way
- First launch: all photos, "Select photos" (then allowing all from the banner), "Don't allow" once (asks again), "Don't allow" twice (sends you to Settings; access given there is picked up on return, and so is the location in photos)
- Landscape, and the largest system text size, on every screen
- The lite APK installed over the full one keeps the index and searches by word
- Android 10: the same checks, its single storage permission, and three-button navigation

## The photo editor

Checked on both emulators, by hand, and by pulling the saved files off the device:

| Check | Result |
|---|---|
| Colour and texture arithmetic against the desktop's own code (`ui/editor.js`, run by `scripts/android_editor_reference.js`): 21 edits, every adjustment and filter | colour tables equal (±1 rounding), pixels within 2 of 255 |
| Adjust, Auto, filters, touch-and-hold, crop (free and fixed ratios), rotate, flip, straighten, markup, undo, redo | all work |
| Enhance, same size, on 1,400 × 934 | 22 s on the emulator; Strength blends it back; Stop leaves the picture as it was |
| Enhance on an 8000 × 6000 photo (Android 10) | edited and saved at 16 MP (4,618 × 3,464), no memory trouble |
| Remove background (full APK) on the dog-in-a-blanket photo | about 1 s; saved as a PNG, 74% see-through |
| Saving: name, folder, size | "place_paris (edited).jpg" beside the original in DCIM/Camera; rotated and cropped to 4:5 it is exactly 909 × 1,136 |
| Saving keeps the original's EXIF | date and GPS kept, orientation upright, the original untouched |
| The saved copy is indexed | "paris" finds the original and the edited copy |
| Signed release APK (R8), Android 10: rotate, Remove background, Enhance, save | works |
| Discard prompt, editing through a change of text size, landscape, largest text | all work |

Remove background on the phone uses Silueta, a smaller model than the desktop's BiRefNet-lite,
which needed about 7 GB of memory. On the demo photos their cut-outs overlap by 0.94 to 0.98;
Silueta's edges are softer. Neither finds a single subject in a wide landscape: on the castle
photo both keep only the castle's towers (BiRefNet 6%, Silueta 4% of the picture).

## The video editor

Checked on the Android 14 emulator on 17 December 2026, by hand and by pulling each saved
video off the device and reading it with ffprobe and ffmpeg:

| Check | Result |
|---|---|
| The recipe against the desktop's (`VideoRecipeTest`): output sizes, lengths with speed, JSON both ways, a desktop recipe read on the phone, the colour LUT equal to the photo editor's colour plan | equal |
| Split at 2.1 s, second part at 2×, a photo added, Vintage, 9:16 | 7.05 s, 480 × 854 shown upright (stored 854 × 480 turned 90°, as phones do), 240 frames, no gaps; the photo filled and coloured like the clips |
| Speed and volume on a clip with a 440 Hz tone: 2× and 50% | 3.0 s; −6.1 dB; still 440 Hz (pitch kept) |
| A photo then a video ("Make a video") | 9.0 s, 1,400 × 934, the photo's 3 s then the clip; decodes without errors |
| Date and place | a clip from 14 Nov 2023 in Bengaluru saved as "trip_clip (edited).mp4" beside it in DCIM/Camera, dated 14 Nov 2023, with `creation_time` and `©xyz` +12.9716+77.5946 |
| Stop while saving a 28 s edit at 26% | "Stopped. Nothing was saved."; no file, no temporary file, the edit still open |
| Editing an edit | "mdat_gap (edited) (2).mp4", not "(edited) (1) (edited)" |
| The preview | plays across clips at each clip's speed; filters, frame and rotation show on the paused frame too |
| Lint | no errors |
| `scripts/android_check.py --edits` (both editors driven over adb, the saved files read back; [`results/editor_checks.json`](results/editor_checks.json)) | **8 / 8**: the photo cropped square, turned, with its date and GPS; the video 480 × 854 upright, 6.00 s, with sound |

### Frames and sound, measured

`scripts/video_checks.py` makes 8 test clips (`test-set/video/`, 2.5 MB): 24, 30 and 60 fps,
variable frame rate (a fifth of the frames missing, as phones record in low light), turned 90°
in the metadata, 4K at 60 fps in HEVC, HDR (HLG, 10-bit HEVC), and no sound. Every frame carries
its number as a bar of 16 cells (and testsrc's visible counter), and every 2 s a white flash
with a 1 kHz beep under it. Each edit is decoded again, the bar read from every frame, and the
beeps from the sound ([`results/video_checks_desktop.json`](results/video_checks_desktop.json),
[`results/video_checks_android.json`](results/video_checks_android.json)):

| Job | Desktop | Android (14, 13 and 11, emulators; the same on each) |
|---|---|---|
| Trim 2.5–6.5 s of each clip: first and last frame | exact on all 8 (e.g. 75–194 at 30 fps, 150–389 at 60) | exact on the 6 the emulator decodes |
| …sound against picture | 0 ms | 4 ms |
| 2× speed, 1–9 s at 30 fps | frames 30–268 of 30–269, every other one; sound −8 to −16 ms | 30–269; +18 to +20 ms |
| Half speed, 3–5 s at 24 fps | 72–119, each shown twice; −38 ms | 72–119 (at 12 fps); +48 ms |
| Join: 30 fps clip then 60 fps clip | 75–134, then 210–328; 0 ms at the cut | 75–134, then 210–329; +28 to +30 ms |
| Turned 90° | comes out upright (portrait) | upright |
| Variable frame rate | no frame dropped (after a fix, below) | no frame dropped |
| No sound track | a silent track, so it joins with clips that have sound | the same |
| 4K60 HEVC, HLG | exact, in sync; HLG comes out SDR | **not checked**: the emulator's software decoder stalls on 4K60 HEVC (one run finished, with one damaged frame) and can't decode 10-bit HEVC; phones decode both in hardware |

Every output, and the Android ones, plays and decodes to the last frame in AVFoundation (what
Photos and QuickTime on macOS and iOS use). Not tried: Windows Photos, VLC, Chrome, Google
Photos (all play H.264 and AAC in MP4).

Under stress: a 10-minute 4K clip with the Vintage look saved at 4K in 33 min 25 s on an M3
(0.3× real time), with ffmpeg using at most 919 MB; all 18,000 frames and 600 s of sound came
out. A save onto a disk with no room fails with "The disk is full: there wasn't room
to save the video. Nothing was saved." and leaves no file behind. On Android a 46 s, 6-clip
edit saved in 42 s while the app was sent to the background and a phone call came in and was
answered. Stop part-way leaves nothing on both.

Desktop-only for now: crossfades, a cover frame, and blur, sharpening, grain and vignette on
video (Media3 joins clips with cuts and has no such effects). Saving always re-encodes.

## Hidden content

The detector (`crates/tags-stego`, shared by the desktop and the phone) was measured on 1,124
files made by `scripts/stego_test_set.py`: 787 with something hidden and 337 ordinary ones
(the 76 demo photos as JPEG and PNG, 48 re-saved and 76 rewritten JPEGs, 57 screenshots and
graphics, and 4 clean videos and sounds). The full report is
[`results/stego_report.md`](results/stego_report.md); the files themselves are made again by
the script (they're not committed).

**False alarms: 0 of 337 ordinary files**, in every group.

**And on everyday images: 2 of 946 flagged (0.2%).** The test set's clean files are photos, so
the detector was also run over 946 images that aren't anyone's photos: macOS's wallpapers and
account pictures (HEIC), the artwork, textures and icons inside the installed apps, the
website's images and these screenshots. The first run flagged 43 (6%): rendered and dithered
graphics, tiny icons and partly transparent art fooled the LSB tests, smooth textures fooled
F5's calibration, quality-99 JPEGs fooled JSteg's chi-square, and PNG optimisers' palettes
looked like palette hiding. Now the pixel tests skip pictures under 100,000 pixels (the
smallest test picture with something hidden has 180,000) or with transparency, the three LSB
estimates must agree within 4× (they did within 3.8× on every hidden file), JSteg's tests need
50,000 coefficients and quality under 97, F5 and near-duplicate palettes are hints that never
flag on their own, and the two left are rendered graphics measuring 5–6%. On the 3 face
thumbnails (160 px) the Android emulator flagged at first, nothing now.

**Extraction: 18 of 18 payloads come out byte for byte**
(`scripts/stego_extract_check.py`): the ZIPs (appended, in base64 comments and XMP, an MKV
attachment, an MP4's unreferenced data, BGR pixel bits), the random bytes in EXIF, a private
chunk and hex text, the messages in pixels and sound, and the ZIP inside the picture-and-ZIP
file, which is saved with its offsets made its own so it opens anywhere. Three were cut short
or wouldn't open before this check (hex text 4 bytes short, plain-text messages a few
characters short, the polyglot's ZIP).

Hiding in the file (each found): data after the end, an MKV
attachment, an unreferenced stretch of an MP4's media data, an extra chunk, four kinds of
metadata payload, a picture that is also a ZIP, LSB hiding in a WAV's samples and a message in
them, and messages in PNG pixels (a 32-bit length header, plain text, Stegano's format, and a
ZIP in the BGR order).

Hiding in the pixels or the JPEG compression, share found at each payload (24 files each):

| Kind | Method | 0.05 | 0.1 | 0.2 | 0.4 |
|---|---|---|---|---|---|
| PNG | LSB replacement, random places | 100% | 100% | 100% | 100% |
| PNG | LSB replacement, in order | 96% | 100% | 100% | 100% |
| PNG | LSB matching (±1) | 0% | 4% | 4% | 0% |
| JPEG | JSteg | 79% | 96% | 100% | 100% |
| JPEG | F5 | 0% | 0% | 0% | 0% |
| JPEG | nsF5 | 0% | 0% | 0% | 0% |
| JPEG | J-UNIWARD | 0% | 0% | 0% | 0% |
| JPEG | UERD | 0% | 0% | 0% | 0% |

Payload estimates for LSB replacement (RS, SPA and Weighted Stego) are within 0.02 of the
truth from 0.05 to 0.4 for RS and SPA; Weighted Stego reads high from 0.2 (0.24 at 0.2, 0.47
at 0.4). It takes a
median of 19 ms a file on the Mac.

(Before the everyday-image tuning, F5's calibration also caught 12% of nsF5 at 0.4 and, by
chance, one JSteg file and one J-UNIWARD file; it's a hint now.) F5, nsF5, J-UNIWARD and UERD
keep the statistics these tests use, as they were designed to,
so only a trained network finds them. None of the published steganalysis networks (SRNet,
Yedroudj-Net, the ALASKA2 EfficientNets) was found with a licence that allows shipping its
weights, so Tags has none. steghide and OutGuess weren't tested.

On the phone (Android 14 emulator): an LSB PNG was "Hidden content found" (about 41% of its
values), a JSteg JPEG about 56%, and the ZIP inside a PNG (screenshot 54) was saved to
Download/Tags as a 220-byte ZIP that opens, holding the 384-byte `plans.txt`.

**Checked automatically** (Android 14 emulator, 118 items): after tagging, the indexer checked
all 118 and flagged exactly the 4 test files with something hidden (an appended ZIP, a base64
ZIP in a comment, a message in pixels, a private chunk); Settings › Hidden content showed
"118 of 118 · 4 flagged", *Show what was flagged* listed those 4, and the private chunk's 20,000
bytes saved from the viewer were identical to what was hidden. On Android 11, of 131 items the
same four, a picture with LSB-hidden bits (0.97) and hex text ("Something unusual", 0.6) were
flagged and nothing else, the clean JPEG with a comment included. On the desktop the same pass
runs while the indexer is idle (a unit test checks it finds and stores a hidden ZIP).

## What isn't perfect

- **"50% OFF" was read as "50%OFF"**: the text model joined the two words, so the check on that line fails. Searching "50% off" still finds the photo.
- **Single faces can be grouped with someone similar.** A face 4% of the picture wide was 0.45 alike to another woman, above the 0.38 threshold, so two women were grouped together (screenshot 15). The desktop uses the same models, rule and threshold, so it can make the same mistake. "Not this person" (16, 17) is the fix, and the app doesn't group the two again.
- The face detector takes the hand holding a camera in demo photo 823 for a face. The desktop finds the same faces in those photos.
- Two expectations were corrected after the first run because the expectations were wrong, not the app. The receipt is tagged "receipt" and "document" but not "text", and the serif page is tagged "text", not "document". The search "a small dog wrapped in a blanket" ranks the dog-on-a-beach video first (0.159) and the blanket photo second (0.158), and both now count as right.
- Not checked: a real phone, Android 12, or a library of thousands of photos.
- The phone doesn't decode lossless video frames or a video's audio for the hidden-content check (the desktop does, with ffmpeg); it checks the file's structure and pictures' pixels.
- The editor works on at most 16 MP, so a photo from a 50 MP camera mode is saved at 16 MP. The desktop saves at full size.

## Fixed during this check

- Photos copied onto the phone were dated the day they were copied. The phone's media index leaves the capture date empty when the EXIF has no time zone, which is most photos. Dates now come from the photo's EXIF.
- An 8-pixel picture was tagged "red umbrella". Pictures under 32 px now get colour tags only.
- A wrongly grouped face could not be taken out of a person: the database could do it, but no screen offered it. The person page now shows the faces, with "Not this person".
- Pressing Enter on the keyboard didn't add a tag or save a name. It does now.

In the second round:

- The first-launch button asked about notifications before photos. It asks for photos first now.
- After one "Don't allow", the button said "Allow access in Settings" but showed Android's dialog again. It says that only once Android stops asking, and explains where in Settings.
- In landscape the grid kept 4 photos a row, so one row nearly filled the screen, and the bottom tabs took a third of it. Wide screens now get more photos a row and the tabs down the side. The first-launch screen scrolls when it doesn't fit.
- At the largest text size, People cut names to "Add n…" and Explore broke "Screenshots" mid-word.
- A damaged file was a blank square and a black screen; Info showed the decoder's error ("getPixels failed with error invalid input").
- The lite APK found nothing for a description like "a lion resting in the grass". It now shows the photos with most of the words.
- Explore gave Documents and Receipts the same cover photo.
- "1 photos", "Show 1 people seen once".
- Three of the searches used pictures that weren't in `test-set/`, so the check couldn't be repeated elsewhere; they and the video are in it now.
- After "Don't allow" twice, reopening the app showed "Allow access to photos" again, and tapping it did nothing (Android no longer shows the dialog). It now remembers, and goes straight to Settings.

While adding the video editor:

- A variable-frame-rate clip was exported at its average rate (21.8 fps for the test clip), and a frame could fall between two of the output's, so a flash frame went missing. It's exported at its nominal rate (30) now.
- Android stopped with "Video frame processing error" on an HDR clip where the GPU lacks `GL_EXT_YUV_target` (the emulator). It now tries the GPU, then the decoder, then reads HDR as SDR, and a save that still fails says why in words instead of naming codecs.
- A full disk gave ffmpeg's "av_interleaved_write_frame(): No space left on device"; it's plain words now.
- A 10-minute 4K save with a look and a vignette was heading for an hour: each frame went to RGB and back twice and the vignette picture was decoded again for every frame. Now it's converted once and the vignette read once: 20 s of 4K in 56 s instead of 111 s, the frames equal to within rounding (51 dB).

- Videos never got a place on the phone: Android hides a video's GPS unless the app asks for the original file, which the indexer did for photos only. Now it does for videos too, and videos already indexed are read again once.
- With Media3's speed effect, a trimmed clip at 2× lost its second half (frames were timed from the start of the file, not of the trim). Speed is now set on the clip itself.
- Desktop and phone alike, saved videos kept their place only in a 3GPP `loci` box (what ffmpeg writes), which phone galleries don't read. They now also get `©xyz`, as phone cameras write it.
- The video preview didn't show a new filter or frame until played; photos in it had no filter at all.

While adding the editor:

- The crop screen left a one-pixel bright line at the picture's edge (the dimming and the picture were rounded differently).
- *Hide* came out blurred, not in blocks: Android smooths scaled bitmaps unless told not to.
- Enhance darkened the edges of pictures smaller than its 128 px tile, which were padded with black (the desktop does the same). They're padded with their own edge pixels now.
- Changing the system text size restarted the app and lost the edit in progress.
- At the largest text size, the editor's five tab names ran together.
- A stroke that started off the picture was drawn squashed along its edge; it's ignored now.
