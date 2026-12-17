# Third-party software

Tags is built on the open models, libraries and data below. Each keeps its own licence. Tags' own source has no licence chosen yet.

**What ships where.** The repository holds only a few third-party files: the Geist font (`ui/fonts/`), the label and scene vectors derived from SigLIP 2 (`assets/models/labels.json`, `scene.json`), the PP-OCRv6 character dictionary (`assets/models/ocr_dict.json`) and the place table (`assets/places.tsv`). `scripts/setup.sh` downloads everything else from pinned sources and refuses any file whose SHA-256 doesn't match.

**Licence notices in every package.** Each package carries `packaging/licenses/` as `licenses/`: the licence texts and notices for the models, ONNX Runtime, FFmpeg, the font, the place data and every Rust crate. `Rust-crates.txt` is generated from `Cargo.lock`; regenerate it when dependencies change:

```bash
cargo about generate -c packaging/about.toml -o packaging/licenses/Rust-crates.txt packaging/about.hbs
```

Before redistributing a package built another way, include the same notices and meet the source-offer terms below.

## AI models

- **SigLIP 2** base/16-224 (Google), Apache-2.0: https://huggingface.co/google/siglip2-base-patch16-224. ONNX export: https://huggingface.co/upshift/siglip2-base-patch16-224-onnx (Apache-2.0). Tags, scenes and "looks similar".
- **YuNet** face detection (Shiqi Yu, MIT) and **SFace** face recognition (Apache-2.0), from https://github.com/opencv/opencv_zoo.
- **PP-OCRv6** small text detection and recognition (PaddlePaddle, https://github.com/PaddlePaddle/PaddleOCR), Apache-2.0. ONNX files: https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx (revision 28fe5895c24fd108c19eb3e8479f4ab385fbfc62) and https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx (revision b8f84f0b80c529de40b4fbb3544b84fa7233a513). The character dictionary is taken from the recogniser's `inference.yml` by `scripts/precompute_ocr_dict.py`.
- **Real-ESRGAN** General x4v3 (Xintao Wang et al., https://github.com/xinntao/Real-ESRGAN), BSD-3-Clause. ONNX export from Qualcomm AI Hub Models v0.68.0 (https://huggingface.co/qualcomm/Real-ESRGAN-General-x4v3, BSD-3-Clause). The editor's Enhance, only when clicked.
- **BiRefNet-lite** (Peng Zheng et al., https://github.com/ZhengPeng7/BiRefNet), MIT. ONNX export: https://huggingface.co/onnx-community/BiRefNet_lite-ONNX (MIT), revision de15b22ba131738a16dff04aab8bdf8dc32e3ac1. The editor's Remove background, only when clicked. Not in the packages: Tags downloads this pinned file (SHA-256 checked) into the data folder the first time the tool is used.

### Downloaded when you turn a feature on (Settings › More AI)

Not in the packages. Each file comes from the pinned revision below, is checked against its SHA-256 (in `src/models.rs`) and is kept in the data folder's `models/`.

- **Search by meaning**: the text half of **SigLIP 2** base/16-224 (Google, Apache-2.0), 16-bit ONNX export with its tokenizer from https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX (revision dedd1e35000301332db9d8d769b3c0f9d5af72ad).
- **Photo descriptions**: **Florence-2** base, fine-tuned (Microsoft, MIT, https://huggingface.co/microsoft/Florence-2-base-ft). ONNX export from https://huggingface.co/onnx-community/Florence-2-base-ft (revision e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f): the 16-bit vision encoder and the 8-bit token embedding, encoder and decoder, with the tokenizer.
- **Speech in videos**: **Whisper** base (OpenAI, MIT, https://github.com/openai/whisper). 16-bit ONNX export with its tokenizer from https://huggingface.co/onnx-community/whisper-base (revision 27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c).
- **Sharper text reading**: **PP-OCRv6** medium detection and recognition (PaddlePaddle, Apache-2.0), from https://huggingface.co/PaddlePaddle/PP-OCRv6_medium_det_onnx (revision 61323801669c338b7891481ec7bac61ce31b576a) and https://huggingface.co/PaddlePaddle/PP-OCRv6_medium_rec_onnx (revision 50c7eacafc52fa7bcf4194e8cd08e46f8558504b).

### Fitted to published data

- **Photo quality** (`src/quality.bin`, 775 numbers): a linear model fitted to the human ratings of 800 photos from the **KonIQ-10k** database (V. Hosu, H. Lin, T. Szirányi and D. Saupe, "KonIQ-10k: An Ecologically Valid Database for Deep Learning of Blind Image Quality Assessment", IEEE Transactions on Image Processing 29, 2020; https://doi.org/10.18419/DARUS-2435), CC BY 4.0. No KonIQ photos are included; only the fitted weights.

## Libraries

- **ONNX Runtime** 1.22.0 (Microsoft, https://github.com/microsoft/onnxruntime), MIT. `setup.sh` takes the official shared library from the `onnxruntime-node@1.22.0` npm package on macOS and Linux, and from Microsoft's release zip on Windows.
- **Rust crates**, each under its own licence (listed in `packaging/licenses/Rust-crates.txt`). Among them: tao, wry, muda and rfd for the window (Tauri and rfd projects, MIT or Apache-2.0); trash (MIT) for the system Trash; arboard (MIT or Apache-2.0) for the clipboard; rusqlite, which bundles **SQLite** (public domain, https://sqlite.org/copyright.html).
- The page is drawn by the system's own web view: WKWebView on macOS, WebView2 on Windows, WebKitGTK on Linux. None of them ships with Tags.

## FFmpeg

Tags runs `ffmpeg` and `ffprobe` as separate programs to read videos (https://ffmpeg.org/legal.html).

- **Published packages** (GitHub Releases) carry FFmpeg 9.0.3 built by `scripts/build_ffmpeg.sh` from the unmodified official source (https://ffmpeg.org/releases/ffmpeg-9.0.3.tar.xz, SHA-256 pinned in the script) under the LGPL 2.1 or later: no `--enable-gpl`, no `--enable-nonfree`, no network protocols. The one library linked in everywhere is **dav1d** 1.5.5 (VideoLAN, BSD-2-Clause, https://code.videolan.org/videolan/dav1d), for AV1, which FFmpeg can't decode in software on its own. FFmpeg has no H.264 encoder of its own under the LGPL, so the video editor saves through the system's: VideoToolbox on macOS and Media Foundation on Windows (both part of the operating system, nothing added). On Linux the build links **OpenH264** 2.6.0 (Cisco, BSD-2-Clause, https://github.com/cisco/openh264, source SHA-256 pinned in the script), built from source. Cisco pays the H.264 patent royalties only for its own prebuilt binary, not for one built from source; where that matters to you, use the macOS or Windows app, or replace `libopenh264` with Cisco's binary. Sound is FFmpeg's own AAC encoder. The Release workflow attaches both source tarballs and the build script to every release.
- **Developer setup** (`scripts/setup.sh`) downloads static builds from the `@ffmpeg-installer` and `@ffprobe-installer` npm packages, for local use only. They are GPL builds and the macOS one is configured with `--enable-nonfree`, so they must not be redistributed. To package, point `TAGS_FFMPEG_DIR` at a `build_ffmpeg.sh` build, as the Release workflow does.

## Tags for Android

The APKs carry converted copies of models listed above (16-bit storage in ONNX Runtime's format, made by `scripts/android_assets.py`): SigLIP 2's vision half, YuNet, SFace, PP-OCRv6 small, and Real-ESRGAN General x4v3 for the editor's Enhance; the full APK also SigLIP 2's text half and tokenizer (search by meaning). It has one model the desktop doesn't:

- **Silueta**, a smaller U²-Net (8-bit), for the editor's Remove background in the full APK, from https://github.com/danielgatis/rembg/releases/download/v0.0.0/silueta.onnx (rembg, MIT; SHA-256 75da6c8d2f8096ec743d071951be73b4a8bc7b3e51d9a6625d63644f90ffeedb). U²-Net (Xuebin Qin et al., https://github.com/xuebinqin/U-2-Net) is Apache-2.0. The weights are published only as a rembg release asset, with no licence file of their own; rembg's code is MIT and the network and its training code are U²-Net's (Apache-2.0), and mirrors of the file are marked Apache-2.0. Tags ships it on that basis. The desktop's BiRefNet-lite needs more memory than a phone gives an app.

And libraries: **ONNX Runtime** for Android 1.32.0 (MIT), **AndroidX** with Jetpack Compose, WorkManager and ExifInterface (Apache-2.0), **AndroidX Media3** 1.11.1 (ExoPlayer, Transformer and effects, for the video editor; Apache-2.0), **Coil** 3 (Apache-2.0) and **kotlinx.coroutines** (Apache-2.0). The hidden-content check is Tags' own Rust code (`crates/tags-stego`, built into `libtags_stego.so`) with the **jni** crate (MIT or Apache-2.0) and serde_json (MIT or Apache-2.0). Videos are encoded by the phone's own H.264 encoder. The place table and the Geist font below are in it too. Settings › Models and licences lists them in the app.

## Data and fonts

- **Place names**: GeoNames (https://www.geonames.org), `cities15000` with country and region names, CC BY 4.0: "Contains data from GeoNames, geonames.org, CC BY 4.0". Built into `assets/places.tsv` by `scripts/build_places.py`; districts and historical places are left out.
- **Geist** typeface (The Geist Project Authors), SIL Open Font License 1.1, via Fontsource. Licence text in `ui/fonts/OFL-Geist.txt`.

## Optional captions from another engine (off by default, not shipped)

- **llama.cpp** (https://github.com/ggml-org/llama.cpp, MIT) with SmolVLM (https://huggingface.co/HuggingFaceTB/SmolVLM-500M-Instruct, GGUF at https://huggingface.co/ggml-org/SmolVLM-500M-Instruct-GGUF), if you add them to `assets/`. Review the model and projector licences first.

## The website and film

- Demo photos: Unsplash, through picsum.photos, under the Unsplash License; the photographers are credited on the site's About page.
- Film music: "Future Business" by Marco Margna (CC BY 3.0). Sound effects from Freesound (CC BY 4.0) are credited in `promo/YOUTUBE.md` and on the About page.
