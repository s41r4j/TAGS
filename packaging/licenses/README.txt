Tags: third-party software and licences
=======================================

Tags includes the work of the people and projects below. Each keeps its own licence; the
texts are in this folder. Tags itself is free to use; its source is at
https://github.com/s41r4j/TAGS.


FFmpeg (ffmpeg and ffprobe, in assets/bin)
------------------------------------------
FFmpeg 9.0.3 by the FFmpeg developers, https://ffmpeg.org, licensed under the GNU Lesser
General Public License version 2.1 or later: FFmpeg-LGPL-2.1.txt.

Tags runs ffmpeg and ffprobe as separate programs to read videos. They were built from the
unmodified official source release, without GPL or non-free components and without network
support, by scripts/build_ffmpeg.sh in the Tags repository. They include dav1d (below), for
AV1 videos and pictures:

  Source:     https://ffmpeg.org/releases/ffmpeg-9.0.3.tar.xz
  SHA-256:    ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da
  Configure:  --disable-shared --enable-static --disable-debug --disable-doc
              --disable-ffplay --disable-network --disable-autodetect
              --enable-libdav1d --pkg-config=pkg-config --pkg-config-flags=--static
              plus, per system: --enable-pthreads --enable-zlib (macOS, Linux) or
              --enable-w32threads (Windows); assets/bin/BUILD.txt has the exact line.
              The video editor saves H.264 through the system's encoder:
              --enable-videotoolbox --enable-audiotoolbox (macOS),
              --enable-mediafoundation (Windows), and OpenH264 (Linux, below).

dav1d 1.5.5 by VideoLAN and the dav1d authors, https://code.videolan.org/videolan/dav1d,
BSD 2-Clause: dav1d-LICENSE.txt. Linked into ffmpeg and ffprobe as a static library, built
from https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz
(SHA-256 ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e).

Linux only: OpenH264 2.6.0 by Cisco Systems, https://github.com/cisco/openh264, BSD 2-Clause:
OpenH264-LICENSE.txt. Linked into ffmpeg as a static library, built from
https://github.com/cisco/openh264/archive/refs/tags/v2.6.0.tar.gz
(SHA-256 558544ad358283a7ab2930d69a9ceddf913f4a51ee9bf1bfb9e377322af81a69). Cisco pays the
H.264 patent royalties only for its own prebuilt library, not for one built from source.

The same source tarballs and build script are attached to every Tags release at
https://github.com/s41r4j/TAGS/releases. You may replace ffmpeg and ffprobe in
assets/bin with your own build of FFmpeg.


AI models (in assets/models)
----------------------------
- SigLIP 2 (Google), Apache License 2.0: Apache-2.0.txt.
  https://huggingface.co/google/siglip2-base-patch16-224
- YuNet face detection (Shiqi Yu), MIT: YuNet-LICENSE.txt. https://github.com/opencv/opencv_zoo
- SFace face recognition (OpenCV Zoo), Apache License 2.0: Apache-2.0.txt.
- PP-OCRv6 text detection and recognition (PaddlePaddle), Apache License 2.0:
  Apache-2.0.txt. https://github.com/PaddlePaddle/PaddleOCR
- Real-ESRGAN General x4v3 (Xintao Wang et al.), BSD 3-Clause: Real-ESRGAN-LICENSE.txt.
  ONNX export by Qualcomm AI Hub Models (BSD 3-Clause).
- BiRefNet-lite (Peng Zheng et al.), MIT: BiRefNet-LICENSE.txt.
  ONNX export by onnx-community (MIT). Downloaded into the data folder the first time
  Remove background is used, rather than shipped.


Libraries
---------
- ONNX Runtime 1.22.0 (Microsoft), MIT: ONNXRuntime-LICENSE.txt, with the notices for the
  software it includes in ONNXRuntime-ThirdPartyNotices.txt.
- Rust crates compiled into Tags (tao, wry, rusqlite, image and others), each under its own
  licence: Rust-crates.txt lists every crate with its licence text. option-ext is under the
  Mozilla Public License 2.0; its source is at https://crates.io/crates/option-ext.
- SQLite, public domain (https://sqlite.org/copyright.html), bundled by rusqlite.


Data and fonts
--------------
- Place names: contains data from GeoNames, geonames.org, CC BY 4.0
  (https://creativecommons.org/licenses/by/4.0/).
- Geist typeface (The Geist Project Authors), SIL Open Font License 1.1: Geist-OFL.txt.
