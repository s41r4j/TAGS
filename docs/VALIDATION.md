# Validation and release gates

Tags compiles and passes its unit tests, schema check and an end-to-end run with the real models on Linux x86-64 (see README, Checks). It has not yet been exercised on Windows or on large real-world libraries. Do not distribute a production binary until the gates below pass on each target.

## 1. Build matrix

- Stable Rust and C toolchain: Ubuntu x64, Windows x64/MSVC, macOS Apple Silicon, macOS Intel where available.
- Generate `Cargo.lock`; `cargo fmt`, `cargo clippy --all-targets --all-features`, `cargo test --no-default-features`, `cargo check --all-features`, and release builds. Resolve any library API incompatibilities. Pin exact crate versions after successful resolution.
- Run `node --check ui/app.js`, Python compile check and `python scripts/check_schema.py`.
- Confirm CLI Doctor reports actual supplied assets; compare manifest hashes to trusted upstream release checksums.
- Test portable and embedded packages in a fresh OS profile without installed development tools, FFmpeg or Python, using a compatible runtime library. Verify loaded native libraries and no unintended network access.

## 2. Functional smoke test

Use disposable fixtures, never the only copy of a photo library. Create two temporary roots plus a destination. Include JPEG, PNG, WebP, TIFF, animated GIF, phone EXIF JPEG, MP4, MOV, corrupt files, permission-denied folder, symbolic links, long names, unicode and duplicate bytes under different names. Add known timestamp/device/GPS sets and filesystem-only dates. Test:

1. Initial scan discovers supported media, stores only metadata and links; originals' BLAKE3 and names remain unchanged.
2. Second scan does not recompute content/AI for unchanged paths; copy duplicate yields same hash, two locations. Rename then rescan: same hash, new present path, old path retained as missing after complete scan. Edit bytes: separate hash. Permission error doesn't erase known paths. Unmount a drive, then reconnect; inspect history and errors.
3. Search exact tag, names, date, device, color, numeric size/duration, resolution, codec and orientation. Check duplicate count and missing-history views. Rename a person/event and verify FTS results refresh. Test pagination and punctuation/Unicode.
4. Compare near-duplicate recompression/resizing to different scenes; check pHash and semantic similarity. Verify BLAKE3 match before/after modifications. Test exact-byte change with same size/mtime: explicit verification detects it, cached scan may not.
5. Video: verify FFprobe duration/dimensions against original; verify sample times and stored frame hashes for short/long/variable-frame-rate videos. Check sample frames and faces. Confirm missing FFmpeg yields warning instead of fake data.
6. UI: test session auth, Host validation, cross-origin rejection, token-free access denied, no external browser requests, file names rendered as text, inaccessible directories handled. Test no remote caption requests without opt-in and HTTPS. Run two launches and verify one worker.
7. Organization: copy first, verify output byte hash, preview collisions, no-clobber, partial failure, insufficient disk, destination symlink, source changed, read-only source, cross-volume move. Confirm marker off by default and only filename changes. Test backup/recovery; harden move races before real use.
8. Shutdown while scanning/inference and relaunch. Pause during high CPU and low memory; confirm it admits no subsequent work until resource conditions recover. Test autostart install/remove on next login. Test browser closing while index runs.

## 3. Model parity

- Prepare same known sample using upstream Hugging Face processor. Compare SigLIP embeddings and cosine ranking versus Rust/ORT, including non-square images and EXIF orientation. Compare cached label vectors with text model output. Measure cosine drift from INT8 model conversion and signed-byte vector quantization.
- Compare YuNet bounding boxes/landmarks and NMS against OpenCV Zoo reference. Compare SFace alignment and cosine against reference. Use consented test photographs of multiple people, pose, lighting, twins/near-lookalikes, video samples and no-face scenes. Calibrate detection and matching thresholds. Track false merges and false splits. Verify manual corrections survive normal scans; re-inference currently can reassign clusters.
- Verify SmolVLM GGUF/projector compatibility, CLI flags, output quality, and subprocess timeout; confirm caption failure leaves successful base tags. Verify Florence local service only if explicitly enabled.
- Context events: wedding/caption example, unrelated adjacent photographs, different cameras, missing EXIF and GPS, clock offsets, travel, overlapping events. Evaluate false joins and splits; ensure inferred tags and manual names are distinguishable.

## 4. Performance (8 GB targets)

Benchmark both Intel i7 x64 and Apple M3, with no dedicated GPU assumption. Use 1k, 10k, 100k assets and a mix of small/large images and videos. Record hardware model, OS, model weights and exact versions, filesystem, number of faces per image, duration and codec distribution.

| Metric | Method | Initial target, not a measured result |
|---|---|---|
| Idle RSS | OS process monitor after idle model release | <100 MiB core process; browser separate |
| Active peak RSS | Include child processes and model sessions | ~1–2 GiB target for compact assets |
| First scan throughput | New files per second; split hash/metadata/AI stages | Establish baseline; no promised rate |
| Incremental scan | Same collection, then 1% changes | No repeat inference for unchanged files |
| Search p50/p95 | 100 queries after index populated | Aim <100/250 ms for structured filters on 10k assets |
| Similarity p95 | Exact and approximate candidates across sizes | Establish scaling; current search is linear |
| UI gallery load | Cold/warm previews and scroll | Progressive, no full library materialization |
| Index storage | Closed-service SQLite + config, separate model weights | Budget 30–100 MiB / 10k photos, measure actual |
| Foreground impact | Concurrent normal workload, CPU/RAM pressure | Pause/resume between jobs, no sustained overload |
| Packaging | Compressed/extracted app size, clean machine launch | No mandatory network/download after extraction |

If the build violates these targets, reduce concurrent workers (already one), precompute labels, quantize compatible models, lower sampling rate, add cooperative job cancellation, improve image decoding/thumbnail caches and batch SQLite writes. Test memory peaks with malformed and enormous files. Do not claim smooth operation before measuring.
