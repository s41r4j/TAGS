//! What's said in videos, written down on this computer, so a video can be found by its words:
//! "happy birthday", the name of a place, a joke. Whisper base (OpenAI, MIT licence), downloaded
//! once as the "Speech in videos" pack (models.rs), in 16-bit (146 MB): word for word the same
//! as the full model on test clips, where the 8-bit decoder misheard words.
//!
//! The first 10 minutes of each video, in 30-second pieces. A piece that is silent, or that
//! the model itself says holds no speech, is skipped: Whisper otherwise invents words for
//! music and wind ("Thank you for watching").
#![cfg_attr(not(feature = "ai"), allow(dead_code))]
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub const VERSION: i64 = 1;
/// Seconds of each video that are listened to.
const LISTEN: u32 = 600;
const RATE: usize = 16_000;
const CHUNK: usize = 30 * RATE;

/// Drop the model's notes about sounds ("[Music]", "(applause)", "♪"): they aren't words
/// anyone said.
pub fn without_notes(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for ch in s.chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            '♪' | '♫' => {}
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
pub fn available(assets: &Path) -> bool {
    crate::models::installed(assets, &crate::models::SPEECH)
}

/// Whisper's 80-band log-mel spectrogram of 30 seconds (padded with silence): 25 ms Hann
/// windows every 10 ms, Slaney mel scale, log10, floor 8 below the peak, scaled to about ±1.
pub fn log_mel(a: &[f32]) -> Vec<f32> {
    const N: usize = 400;
    const HOP: usize = 160;
    const BINS: usize = N / 2 + 1;
    const FRAMES: usize = 3000;
    let mut x = vec![0f32; CHUNK + N];
    // Reflect-pad 200 samples at each end, as the reference does.
    let get = |i: isize| -> f32 {
        let n = CHUNK as isize;
        let j = if i < 0 { -i } else if i >= n { 2 * n - 2 - i } else { i };
        a.get(j as usize).copied().unwrap_or(0.)
    };
    for (i, v) in x.iter_mut().enumerate() {
        *v = get(i as isize - 200);
    }
    let win: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (2. * std::f32::consts::PI * i as f32 / N as f32).cos()).collect();
    let (cos, sin): (Vec<f32>, Vec<f32>) = (0..BINS * N)
        .map(|k| {
            let (b, i) = (k / N, k % N);
            let t = -2. * std::f64::consts::PI * (b * i % N) as f64 / N as f64;
            (t.cos() as f32, t.sin() as f32)
        })
        .unzip();
    let fb = filters();
    let mut mel = vec![0f32; 80 * FRAMES];
    let mut frame = [0f32; N];
    let mut power = [0f32; BINS];
    for f in 0..FRAMES {
        for i in 0..N {
            frame[i] = x[f * HOP + i] * win[i];
        }
        for b in 0..BINS {
            let (c, s) = (&cos[b * N..b * N + N], &sin[b * N..b * N + N]);
            let (mut re, mut im) = (0f32, 0f32);
            for i in 0..N {
                re += frame[i] * c[i];
                im += frame[i] * s[i];
            }
            power[b] = re * re + im * im;
        }
        for m in 0..80 {
            let e: f32 = fb[m * BINS..m * BINS + BINS].iter().zip(&power).map(|(w, p)| w * p).sum();
            mel[m * FRAMES + f] = e.max(1e-10).log10();
        }
    }
    let top = mel.iter().cloned().fold(f32::MIN, f32::max);
    for v in mel.iter_mut() {
        *v = ((*v).max(top - 8.) + 4.) / 4.;
    }
    mel
}

/// 80 triangular mel filters over the 201 frequency bins, Slaney scale and area-normalised.
fn filters() -> Vec<f32> {
    let to_mel = |f: f64| if f >= 1000. { 15. + (f / 1000.).ln() / (6.4f64.ln() / 27.) } else { 3. * f / 200. };
    let to_hz = |m: f64| if m >= 15. { 1000. * (6.4f64.ln() / 27. * (m - 15.)).exp() } else { 200. * m / 3. };
    let top = to_mel(8000.);
    let pts: Vec<f64> = (0..82).map(|i| to_hz(top * i as f64 / 81.)).collect();
    let mut fb = vec![0f32; 80 * 201];
    for m in 0..80 {
        let (lo, c, hi) = (pts[m], pts[m + 1], pts[m + 2]);
        for b in 0..201 {
            let f = 8000. * b as f64 / 200.;
            let w = ((f - lo) / (c - lo)).min((hi - f) / (hi - c)).max(0.);
            fb[m * 201 + b] = (w * 2. / (hi - lo)) as f32;
        }
    }
    fb
}

#[cfg(feature = "ai")]
mod native {
    use super::*;
    use crate::seq2seq::{argmax, Cache};
    use ort::{session::Session, value::Tensor};
    use tokenizers::Tokenizer;

    const SOT: u32 = 50258;
    const EOT: u32 = 50257;
    const TRANSCRIBE: u32 = 50359;
    const NO_SPEECH: usize = 50362;
    const NO_TIMESTAMPS: u32 = 50363;
    /// The first language token and how many there are.
    const LANG: usize = 50259;
    const LANGS: usize = 99;

    pub struct Listener {
        encoder: Session,
        decoder: Session,
        tok: Tokenizer,
    }
    impl Listener {
        pub fn new(assets: &Path) -> Result<Self> {
            crate::ai::init_runtime(&crate::ai::runtime_lib(assets))?;
            let f = crate::models::SPEECH.files;
            let p = |i: usize| crate::models::path(assets, f[i].name);
            Ok(Self {
                encoder: crate::ai::session(&p(0))?,
                decoder: crate::ai::session(&p(1))?,
                tok: Tokenizer::from_file(p(2)).map_err(|e| anyhow::anyhow!("{e}"))?,
            })
        }
        /// The words in up to 30 seconds of sound, and the language's code ("en"), or None when
        /// there's no speech.
        pub fn piece(&mut self, a: &[f32]) -> Result<Option<(String, String)>> {
            let rms = (a.iter().map(|x| x * x).sum::<f32>() / a.len().max(1) as f32).sqrt();
            if rms < 0.003 {
                return Ok(None);
            }
            let mel = log_mel(a);
            let hidden = {
                let o = self.encoder.run(ort::inputs!["input_features" => Tensor::from_array(([1usize, 80, 3000], mel))?])?;
                let (shape, v) = o[0].try_extract_tensor::<f32>()?;
                Tensor::from_array((shape.iter().map(|&d| d as usize).collect::<Vec<_>>(), v.to_vec()))?
            };
            let ids = |v: &[u32]| Tensor::from_array(([1usize, v.len()], v.iter().map(|&x| x as i64).collect::<Vec<_>>()));
            // Which language, and whether there's speech at all.
            let mut cache = Cache::new(&self.decoder, 8);
            let first = cache.step(&mut self.decoder, vec![("input_ids".into(), ids(&[SOT])?.into()), ("encoder_hidden_states".into(), (&hidden).into())], true)?;
            let p = softmax(&first);
            if p[NO_SPEECH] > 0.6 {
                return Ok(None);
            }
            let lang = (LANG + argmax(&first[LANG..LANG + LANGS]) as usize) as u32;
            let mut cache = Cache::new(&self.decoder, 8);
            let prompt = [SOT, lang, TRANSCRIBE, NO_TIMESTAMPS];
            let mut logits = cache.step(&mut self.decoder, vec![("input_ids".into(), ids(&prompt)?.into()), ("encoder_hidden_states".into(), (&hidden).into())], true)?;
            let (mut out, mut logprob) = (vec![], 0f32);
            for i in 0..224 {
                // No timestamps or other control tokens; the text can't start with a space or end.
                for x in logits.iter_mut().skip(TRANSCRIBE as usize - 1) {
                    *x = f32::MIN;
                }
                if i == 0 {
                    logits[220] = f32::MIN;
                    logits[EOT as usize] = f32::MIN;
                }
                let next = argmax(&logits);
                logprob += softmax(&logits)[next as usize].max(1e-9).ln();
                if next == EOT || looping(&out) {
                    break;
                }
                out.push(next);
                logits = cache.step(&mut self.decoder, vec![("input_ids".into(), ids(&[next])?.into()), ("encoder_hidden_states".into(), (&hidden).into())], false)?;
            }
            // Unsure all the way through: most likely made up.
            if out.is_empty() || logprob / out.len() as f32 <= -1.0 {
                return Ok(None);
            }
            let text = without_notes(&self.tok.decode(&out, true).map_err(|e| anyhow::anyhow!("{e}"))?);
            let code = self.tok.decode(&[lang], false).unwrap_or_default().trim_matches(|c| c == '<' || c == '>' || c == '|').to_string();
            Ok((!text.is_empty()).then_some((text, code)))
        }
        /// Everything said in the first ten minutes.
        pub fn listen(&mut self, a: &[f32]) -> Result<(String, String)> {
            let (mut text, mut lang) = (vec![], String::new());
            for piece in a.chunks(CHUNK) {
                if piece.len() < RATE / 2 {
                    break;
                }
                if let Some((t, l)) = self.piece(piece)? {
                    if lang.is_empty() {
                        lang = l;
                    }
                    text.push(t);
                }
            }
            Ok((text.join(" "), lang))
        }
    }
    fn softmax(v: &[f32]) -> Vec<f32> {
        let m = v.iter().cloned().fold(f32::MIN, f32::max);
        let e: Vec<f32> = v.iter().map(|x| (x - m).exp()).collect();
        let s: f32 = e.iter().sum();
        e.into_iter().map(|x| x / s).collect()
    }
    /// The last few tokens repeat over and over (a known Whisper failure).
    fn looping(out: &[u32]) -> bool {
        (1..=8).any(|n| out.len() >= 4 * n && (1..4).all(|k| out[out.len() - n..] == out[out.len() - (k + 1) * n..out.len() - k * n]))
    }
}
#[cfg(feature = "ai")]
pub use native::Listener;
#[cfg(not(feature = "ai"))]
pub struct Listener;
#[cfg(not(feature = "ai"))]
impl Listener {
    pub fn new(_: &Path) -> Result<Self> {
        Err(anyhow::anyhow!("Built without AI feature"))
    }
    pub fn listen(&mut self, _: &[f32]) -> Result<(String, String)> {
        Ok(Default::default())
    }
}

/// Write down what's said in the next video. Returns its hash, or None when every video is done.
pub fn next(c: &Connection, l: &mut Listener, assets: &Path) -> Result<Option<String>> {
    let h: Option<String> = c
        .query_row(
            "SELECT a.hash FROM assets a LEFT JOIN speech s ON s.hash=a.hash
             WHERE a.kind='video' AND a.copies>0 AND a.ai_state IN ('done','error') AND (s.v IS NULL OR s.v<?1) AND NOT EXISTS(SELECT 1 FROM stage_retry r WHERE r.hash=a.hash AND r.stage='speech' AND r.due>unixepoch())
             ORDER BY a.capture_ts DESC LIMIT 1",
            [VERSION],
            |r| r.get(0),
        )
        .optional()?;
    let Some(h) = h else { return Ok(None) };
    let (text, lang) = match crate::db::best_path(c, &h)
        .and_then(|p| crate::media::audio(Path::new(&p), assets, LISTEN))
        .and_then(|a| l.listen(&a))
    {
        Ok(value) => value,
        Err(e) => {
            crate::db::defer(c, &h, "speech", &e)?;
            return Ok(Some(h));
        }
    };
    let tx = c.unchecked_transaction()?;
    tx.execute("DELETE FROM stage_retry WHERE hash=?1 AND stage='speech'", [&h])?;
    tx.execute(
        "INSERT INTO speech(hash,text,lang,v) VALUES(?1,?2,?3,?4) ON CONFLICT(hash) DO UPDATE SET text=excluded.text, lang=excluded.lang, v=excluded.v",
        params![h, text, lang, VERSION],
    )?;
    crate::db::refresh(&tx, &h)?;
    tx.commit()?;
    Ok(Some(h))
}

/// Videos still to listen to.
pub fn left(c: &Connection) -> Result<i64> {
    Ok(c.query_row(
        "SELECT count(*) FROM assets a LEFT JOIN speech s ON s.hash=a.hash
         WHERE a.kind='video' AND a.copies>0 AND a.ai_state IN ('done','error') AND (s.v IS NULL OR s.v<?1) AND NOT EXISTS(SELECT 1 FROM stage_retry r WHERE r.hash=a.hash AND r.stage='speech' AND r.due>unixepoch())",
        [VERSION],
        |r| r.get(0),
    )?)
}
pub fn pending(c: &Connection) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM assets a LEFT JOIN speech s ON s.hash=a.hash
         WHERE a.kind='video' AND a.copies>0 AND a.ai_state IN ('done','error') AND (s.v IS NULL OR s.v<?1) AND NOT EXISTS(SELECT 1 FROM stage_retry r WHERE r.hash=a.hash AND r.stage='speech' AND r.due>unixepoch()))",
        [VERSION],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sound_notes_are_dropped() {
        assert_eq!(without_notes("[Music]"), "");
        assert_eq!(without_notes(" ♪ la la ♪ (applause) Happy birthday!"), "la la Happy birthday!");
    }
    #[test]
    fn mel_of_a_tone_peaks_in_the_right_band() {
        // 1 kHz: Slaney mel 15, band (15 / 45.25) * 81 - 1 ≈ 26.
        let a: Vec<f32> = (0..RATE).map(|i| (2. * std::f32::consts::PI * 1000. * i as f32 / RATE as f32).sin() * 0.5).collect();
        let m = log_mel(&a);
        let band = (0..80).max_by(|&x, &y| m[x * 3000 + 50].total_cmp(&m[y * 3000 + 50])).unwrap();
        assert!((24..=28).contains(&band), "peak in band {band}");
        // After the second of tone: the floor.
        assert!(m[band * 3000 + 2000] < m[band * 3000 + 50] - 1.);
    }

    /// Transcribe TAGS_PROBE's 16 kHz float files with the pack in TAGS_DATA/models.
    #[cfg(feature = "ai")]
    #[test]
    #[ignore]
    fn probe_speech() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        crate::ai::THREADS.store(4, std::sync::atomic::Ordering::Relaxed);
        let mut l = Listener::new(&assets).unwrap();
        for p in std::env::var("TAGS_PROBE").unwrap().lines() {
            let b = std::fs::read(p).unwrap();
            let a: Vec<f32> = b.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect();
            let t = std::time::Instant::now();
            let r = l.listen(&a).unwrap();
            println!("{:.2}s {p}: {r:?}", t.elapsed().as_secs_f64());
        }
    }
}
