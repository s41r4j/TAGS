//! Step-by-step text generation with an encoder-decoder model exported for ONNX Runtime with a
//! "merged" decoder (one graph for the first step and for the steps that reuse the cache):
//! Florence-2 (describe.rs) and Whisper (speech.rs). Greedy: the likeliest token each step.
use anyhow::{anyhow, Result};
use ort::{
    session::{Session, SessionInputValue},
    value::{DynValue, Tensor},
};
use std::borrow::Cow;

/// The decoder's key/value cache between steps.
pub struct Cache {
    /// Input names of the cache ("past_key_values.N.decoder.key", …) and their shapes' heads.
    names: Vec<String>,
    heads: usize,
    values: Vec<Option<DynValue>>,
}
impl Cache {
    pub fn new(decoder: &Session, heads: usize) -> Self {
        let names: Vec<String> = decoder
            .inputs
            .iter()
            .map(|i| i.name.clone())
            .filter(|n| n.starts_with("past_key_values."))
            .collect();
        let values = names.iter().map(|_| None).collect();
        Self { names, heads, values }
    }
    /// Run one decoder step. `inputs` are the step's other inputs (token ids or embeddings,
    /// encoder states, masks); `first` says whether the cache is still empty. Returns the
    /// scores for the next token after the last position.
    pub fn step(&mut self, decoder: &mut Session, given: Vec<(Cow<'static, str>, SessionInputValue<'_>)>, first: bool) -> Result<Vec<f32>> {
        let empty: Vec<DynValue> = if first {
            {
                // An empty cache: zero steps so far. (Tensors built from data must not be empty.)
                let a = ort::memory::Allocator::default();
                self.names.iter().map(|_| Tensor::<f32>::new(&a, [1usize, self.heads, 0, 64]).map(|t| t.into_dyn())).collect::<ort::Result<_>>()?
            }
        } else {
            vec![]
        };
        let mut inputs: Vec<(Cow<'static, str>, SessionInputValue<'_>)> = Vec::with_capacity(given.len() + self.names.len() + 1);
        inputs.extend(given);
        inputs.push(("use_cache_branch".into(), Tensor::from_array(([1usize], vec![!first]))?.into()));
        for (i, n) in self.names.iter().enumerate() {
            let v: SessionInputValue = if first {
                (&empty[i]).into()
            } else {
                self.values[i].as_ref().ok_or_else(|| anyhow!("Decoder cache missing {n}"))?.into()
            };
            inputs.push((Cow::Owned(n.clone()), v));
        }
        let out = decoder.run(inputs)?;
        let mut logits = None;
        let mut fresh = vec![];
        for (name, value) in out {
            if name == "logits" {
                let (shape, v) = value.try_extract_tensor::<f32>()?;
                let vocab = *shape.last().unwrap_or(&0) as usize;
                if vocab == 0 || v.len() < vocab {
                    return Err(anyhow!("Unexpected decoder output"));
                }
                logits = Some(v[v.len() - vocab..].to_vec());
            } else if let Some(k) = name.strip_prefix("present.") {
                fresh.push((format!("past_key_values.{k}"), value));
            }
        }
        for (k, value) in fresh {
            // The encoder half of the cache is computed once, at the first step.
            if first || k.contains(".decoder.") {
                if let Some(i) = self.names.iter().position(|n| *n == k) {
                    self.values[i] = Some(value);
                }
            }
        }
        logits.ok_or_else(|| anyhow!("Decoder gave no scores"))
    }
}

/// The highest-scoring token.
pub fn argmax(v: &[f32]) -> u32 {
    v.iter().enumerate().fold((0, f32::MIN), |b, (i, &x)| if x > b.1 { (i, x) } else { b }).0 as u32
}

/// Forbid any token that would repeat a 3-token sequence already generated.
pub fn no_repeat_3(out: &[u32], logits: &mut [f32]) {
    let n = out.len();
    if n < 3 {
        return;
    }
    for i in 0..n - 2 {
        if out[i] == out[n - 2] && out[i + 1] == out[n - 1] {
            if let Some(x) = logits.get_mut(out[i + 2] as usize) {
                *x = f32::MIN;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeats_are_blocked() {
        let mut l = vec![0., 0., 0., 0., 5.];
        no_repeat_3(&[1, 2, 4, 1, 2], &mut l);
        assert_eq!(argmax(&l), 0);
        assert_eq!(argmax(&[0.1, 0.9, 0.3]), 1);
    }
}
