//! AI models that aren't in the packages: each is downloaded the first time someone turns on the
//! feature that needs it, from a pinned revision, and kept only if its SHA-256 matches. They live
//! in the data folder's `models/`, beside the library, so updates never download them again.
//!
//! One download runs at a time, in the background, with progress and Stop; a stopped download
//! resumes where it left off (`net::download`).
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

pub struct File {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}
pub struct Pack {
    pub id: &'static str,
    pub title: &'static str,
    pub files: &'static [File],
}
impl Pack {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

macro_rules! siglip {
    ($p:literal) => {
        concat!("https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad", $p)
    };
}

/// Search by meaning: SigLIP 2's text half, which turns words into the same kind of vector the
/// image model gives each photo. 16-bit: its vectors match the full-precision model's (cosine
/// 1.0000 on the 567 tag labels), at half the download; the 8-bit file drifted (0.959).
pub const MEANING: Pack = Pack {
    id: "meaning",
    title: "Search by meaning",
    files: &[
        File {
            name: "siglip_text_fp16.onnx",
            url: siglip!("/onnx/text_model_fp16.onnx"),
            sha256: "711da56ada0a4aa11c7dd3320df741081a3cae4f0ae1b5e5c6d5b294738d0eb0",
            bytes: 564_862_230,
        },
        File {
            name: "siglip_tokenizer.json",
            url: siglip!("/tokenizer.json"),
            sha256: "cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322",
            bytes: 34_363_039,
        },
    ],
};

/// Remove background, in the editor (BiRefNet-lite).
pub const CUTOUT: Pack = Pack {
    id: "cutout",
    title: "Remove background",
    files: &[File {
        name: "birefnet_lite.onnx",
        url: "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/de15b22ba131738a16dff04aab8bdf8dc32e3ac1/onnx/model.onnx",
        sha256: "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333",
        bytes: 224_005_088,
    }],
};

/// Better text reading: PP-OCRv6 medium detection and recognition (PaddlePaddle, Apache-2.0),
/// in place of the small pair that ships. Same character set; the publisher's benchmark puts
/// recognition at 83.2 against the small model's 81.3 (printed English 94.1 against 93.3,
/// artistic lettering 71.2 against 68.4).
pub const READPLUS: Pack = Pack {
    id: "readplus",
    title: "Better text reading",
    files: &[
        File {
            name: "ocr_det_medium.onnx",
            url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_medium_det_onnx/resolve/61323801669c338b7891481ec7bac61ce31b576a/inference.onnx",
            sha256: "eb13b44b25bb36f89528b68720af8a61d9cf381176107f465db1757b65d086e1",
            bytes: 62_032_837,
        },
        File {
            name: "ocr_rec_medium.onnx",
            url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_medium_rec_onnx/resolve/50c7eacafc52fa7bcf4194e8cd08e46f8558504b/inference.onnx",
            sha256: "9c09abf0957f7968c7586464b7397b84ad2387a0497a351af40e9acc71b673ba",
            bytes: 76_554_979,
        },
    ],
};

macro_rules! florence {
    ($p:literal) => {
        concat!("https://huggingface.co/onnx-community/Florence-2-base-ft/resolve/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f", $p)
    };
}
/// Describe photos: Florence-2 base (Microsoft, MIT). The 16-bit vision encoder with the 8-bit
/// text parts (describe.rs); the files' order is what describe.rs expects.
pub const DESCRIBE: Pack = Pack {
    id: "describe",
    title: "Describe photos",
    files: &[
        File { name: "florence_vision_fp16.onnx", url: florence!("/onnx/vision_encoder_fp16.onnx"), sha256: "a7abcd77199c5d0089cf985ede4dd8089acd84f30fb3fb1462d5930345c688b3", bytes: 183_930_536 },
        File { name: "florence_embed_int8.onnx", url: florence!("/onnx/embed_tokens_int8.onnx"), sha256: "6b2258db1c8ee9b160576ccde3cd3814d83a2edaed0dd1c6ca9ff3c38fa62214", bytes: 39_390_433 },
        File { name: "florence_encoder_int8.onnx", url: florence!("/onnx/encoder_model_int8.onnx"), sha256: "f4ad7a68f1fb875d3bcf735ea14a7021b7ba7e83baf7cf10289881b4ed6d9b85", bytes: 43_651_493 },
        File { name: "florence_decoder_int8.onnx", url: florence!("/onnx/decoder_model_merged_int8.onnx"), sha256: "f22f52f980c33df0efa15932c2f3db6d9d3595ce6387eca938b8cfe23dc4c641", bytes: 98_177_697 },
        File { name: "florence_tokenizer.json", url: florence!("/tokenizer.json"), sha256: "d69dcdb2323e124ac4f800cb9863ddccea0d7bb11e16125e8df3bd60f2f8aeac", bytes: 2_297_961 },
    ],
};

macro_rules! whisper {
    ($p:literal) => {
        concat!("https://huggingface.co/onnx-community/whisper-base/resolve/27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c", $p)
    };
}
/// Speech in videos: Whisper base (OpenAI, MIT), 16-bit (speech.rs).
pub const SPEECH: Pack = Pack {
    id: "speech",
    title: "Speech in videos",
    files: &[
        File { name: "whisper_encoder_fp16.onnx", url: whisper!("/onnx/encoder_model_fp16.onnx"), sha256: "ffba51b20185377c1b89362b1128148d0132de936a32b200af973da2a11a5369", bytes: 41_332_612 },
        File { name: "whisper_decoder_fp16.onnx", url: whisper!("/onnx/decoder_model_merged_fp16.onnx"), sha256: "2078fb08b753e3a74120e6a52446eef1b98f6152d1da43658731367a93fd71a4", bytes: 104_727_818 },
        File { name: "whisper_tokenizer.json", url: whisper!("/tokenizer.json"), sha256: "27fc476bfe7f17299480be2273fc0608e4d5a99aba2ab5dec5374b4482d1a566", bytes: 2_480_466 },
    ],
};

pub const PACKS: &[&Pack] = &[&MEANING, &DESCRIBE, &SPEECH, &READPLUS, &CUTOUT];

pub fn pack(id: &str) -> Option<&'static Pack> {
    PACKS.iter().copied().find(|p| p.id == id)
}

/// Where downloaded models are kept.
pub fn dir() -> PathBuf {
    crate::config::data_dir().map(|d| d.join("models")).unwrap_or_else(|_| PathBuf::from("models"))
}

/// A model file: in the app's own assets (a build that bundles it, or `setup.sh`), or downloaded.
pub fn path(assets: &Path, file: &str) -> PathBuf {
    let p = assets.join("models").join(file);
    if p.is_file() {
        return p;
    }
    dir().join(file)
}

pub fn installed(assets: &Path, p: &Pack) -> bool {
    p.files.iter().all(|f| path(assets, f.name).is_file())
}

/* ---------- the download that's running ---------- */

#[derive(Default)]
struct Job {
    pack: &'static str,
    done: u64,
    total: u64,
    cancel: bool,
    error: String,
    /// Packs waiting their turn.
    queue: Vec<&'static str>,
    running: bool,
}
static JOB: Mutex<Option<Job>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Job) -> T) -> T {
    let mut g = JOB.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Job::default))
}

/// Every pack with its state: installed, downloading (with bytes done), queued, or failed.
pub fn list(assets: &Path) -> Value {
    with(|j| {
        json!(PACKS
            .iter()
            .map(|p| {
                let active = j.running && j.pack == p.id;
                json!({
                    "id": p.id, "title": p.title, "bytes": p.bytes(),
                    "installed": installed(assets, p),
                    "downloading": active,
                    "queued": j.queue.contains(&p.id),
                    "done": if active { j.done } else { 0 },
                    "error": if j.pack == p.id && !j.running { j.error.clone() } else { String::new() },
                    // Downloaded copies can be removed; ones in the app's assets can't.
                    "removable": p.files.iter().any(|f| dir().join(f.name).is_file()),
                })
            })
            .collect::<Vec<_>>())
    })
}

/// Start downloading a pack in the background (or queue it behind the one running). `then` runs
/// on the download thread once the pack is in place, e.g. to start using it.
pub fn start(assets: &Path, id: &str, then: impl Fn(&'static str) + Send + 'static) -> Result<()> {
    let p = pack(id).ok_or_else(|| anyhow!("Unknown model"))?;
    if installed(assets, p) {
        then(p.id);
        return Ok(());
    }
    let spawn = with(|j| {
        if j.running {
            if j.pack != p.id && !j.queue.contains(&p.id) {
                j.queue.push(p.id);
            }
            false
        } else {
            *j = Job { pack: p.id, running: true, queue: std::mem::take(&mut j.queue), ..Default::default() };
            true
        }
    });
    if spawn {
        let assets = assets.to_path_buf();
        std::thread::spawn(move || run(&assets, p, &then));
    }
    Ok(())
}

fn run(assets: &Path, mut p: &'static Pack, then: &dyn Fn(&'static str)) {
    loop {
        let r = fetch(assets, p);
        let next = with(|j| {
            j.running = false;
            j.error = match &r {
                Err(e) if e.to_string() != "Stopped" => e.to_string(),
                _ => String::new(),
            };
            if j.cancel {
                j.queue.clear();
            }
            let next = (!j.queue.is_empty()).then(|| j.queue.remove(0)).and_then(pack);
            if let Some(n) = next {
                j.pack = n.id;
                j.running = true;
                j.done = 0;
                j.cancel = false;
            }
            next
        });
        if r.is_ok() {
            then(p.id);
        }
        match next {
            Some(n) => p = n,
            None => return,
        }
    }
}

fn fetch(assets: &Path, p: &Pack) -> Result<()> {
    let total = p.bytes();
    with(|j| j.total = total);
    let mut before = 0;
    for f in p.files {
        if path(assets, f.name).is_file() {
            before += f.bytes;
            continue;
        }
        crate::net::download(f.url, &dir().join(f.name), f.bytes, f.sha256, |done, _| {
            with(|j| {
                j.done = before + done;
                !j.cancel
            })
        })?;
        before += f.bytes;
    }
    Ok(())
}

/// Stop the running download (and anything queued). What was fetched stays, to resume later.
pub fn stop() {
    with(|j| {
        j.cancel = j.running;
        j.queue.clear();
    });
}

/// Delete a downloaded pack. Files in the app's own assets are left alone.
pub fn remove(id: &str) -> Result<()> {
    let p = pack(id).ok_or_else(|| anyhow!("Unknown model"))?;
    if with(|j| j.running && j.pack == p.id) {
        return Err(anyhow!("It's still downloading"));
    }
    for f in p.files {
        for q in [dir().join(f.name), dir().join(format!("{}.part", f.name)), dir().join(format!("{}.part.merge", f.name))]
            .into_iter().chain((0..4).map(|i| dir().join(format!("{}.part.{}.{i}", f.name, f.bytes)))) {
            if q.is_file() {
                std::fs::remove_file(q)?;
            }
        }
    }
    Ok(())
}
