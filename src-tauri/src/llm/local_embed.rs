//! Built-in offline multilingual text embeddings via pure-Rust Candle (W3-9).
//!
//! Runs `intfloat/multilingual-e5-small` (F16 or F32 safetensors, 384-d) on CPU
//! with zero Python/ONNX dependencies. Queries are prefixed with `"query: "` and
//! passages with `"passage: "` per the E5 specification, then attention-masked
//! mean pooled and L2-normalized.

use crate::error::{AppError, AppResult};
use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::bert::{BertModel, Config};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokenizers::{EncodeOptions, PaddingParams, Tokenizer, TruncationParams};

pub const LOCAL_EMBED_MODEL_ID: &str = "embed-multilingual-e5-small";
pub const LOCAL_EMBED_TAG: &str = "local:embed-multilingual-e5-small";
const BATCH_SIZE: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedKind {
    Query,
    Passage,
}

impl EmbedKind {
    fn prefix(self) -> &'static str {
        match self {
            EmbedKind::Query => "query: ",
            EmbedKind::Passage => "passage: ",
        }
    }
}

pub struct LocalEmbedder {
    model: BertModel,
    tokenizer: Tokenizer,
    device: Device,
    max_seq_len: usize,
    pad_id: u32,
}

impl LocalEmbedder {
    pub fn load_from_dir(dir: &Path) -> AppResult<Self> {
        let config_path = dir.join("config.json");
        let tokenizer_path = dir.join("tokenizer.json");
        let weights_path = dir.join("model.safetensors");

        let config_bytes = std::fs::read(&config_path).map_err(|e| {
            AppError::Llm(format!(
                "Failed to read embedding config {}: {e}",
                config_path.display()
            ))
        })?;
        let config: Config = serde_json::from_slice(&config_bytes)
            .map_err(|e| AppError::Llm(format!("Invalid embedding config.json: {e}")))?;

        let tokenizer = tokenizers::from_file(&tokenizer_path).map_err(|e| {
            AppError::Llm(format!(
                "Failed to load tokenizer {}: {e}",
                tokenizer_path.display()
            ))
        })?;
        let pad_id = tokenizer
            .token_to_id("<pad>")
            .or_else(|| tokenizer.token_to_id("[PAD]"))
            .unwrap_or(config.pad_token_id as u32);

        // Read into memory instead of mmap so Windows can delete/replace the model cleanly.
        let weights_bytes = std::fs::read(&weights_path).map_err(|e| {
            AppError::Llm(format!(
                "Failed to read embedding weights {}: {e}",
                weights_path.display()
            ))
        })?;
        let device = Device::Cpu;
        let vb = VarBuilder::from_buffered_safetensors(weights_bytes, DType::F32, &device)
            .map_err(|e| AppError::Llm(format!("Failed to load safetensors weights: {e}")))?;
        let model = BertModel::load(vb, &config)
            .map_err(|e| AppError::Llm(format!("Failed to initialize BertModel: {e}")))?;

        let max_seq_len = config.max_position_embeddings.clamp(16, 512);
        Ok(Self {
            model,
            tokenizer,
            device,
            max_seq_len,
            pad_id,
        })
    }

    pub fn embed_batch(&self, texts: &[String], kind: EmbedKind) -> AppResult<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let prefix = kind.prefix();
        let mut results = Vec::with_capacity(texts.len());

        for chunk in texts.chunks(BATCH_SIZE) {
            let prefixed: Vec<String> = chunk.iter().map(|t| format!("{prefix}{t}")).collect();
            let options = EncodeOptions::default()
                .with_add_special_tokens(true)
                .with_truncation(TruncationParams::new(self.max_seq_len))
                .with_padding(PaddingParams::batch_longest().with_pad_id(self.pad_id));
            let encodings = self
                .tokenizer
                .encode(prefixed, &options)
                .wait()
                .map_err(|e| AppError::Llm(format!("Tokenization failed: {e}")))?;

            let batch_len = encodings.len();
            let seq_len = encodings.first().map(|e| e.len()).unwrap_or(0);
            if batch_len == 0 || seq_len == 0 {
                return Err(AppError::Llm("Tokenizer produced empty sequence.".into()));
            }

            let mut input_ids_flat = Vec::with_capacity(batch_len * seq_len);
            let mut type_ids_flat = Vec::with_capacity(batch_len * seq_len);
            let mut mask_flat = Vec::with_capacity(batch_len * seq_len);

            for enc in &encodings {
                input_ids_flat.extend_from_slice(enc.ids());
                if let Some(tids) = enc.type_ids() {
                    type_ids_flat.extend(tids.iter().map(|&v| v as u32));
                } else {
                    type_ids_flat.extend(std::iter::repeat_n(0_u32, enc.len()));
                }
                if let Some(mask) = enc.attention_mask() {
                    mask_flat.extend(mask.iter().map(|&v| v as u32));
                } else {
                    mask_flat.extend(std::iter::repeat_n(1_u32, enc.len()));
                }
            }

            let input_ids = Tensor::from_vec(input_ids_flat, (batch_len, seq_len), &self.device)
                .map_err(|e| AppError::Llm(format!("input_ids tensor failed: {e}")))?;
            let token_type_ids =
                Tensor::from_vec(type_ids_flat, (batch_len, seq_len), &self.device)
                    .map_err(|e| AppError::Llm(format!("token_type_ids tensor failed: {e}")))?;
            let attention_mask = Tensor::from_vec(mask_flat, (batch_len, seq_len), &self.device)
                .map_err(|e| AppError::Llm(format!("attention_mask tensor failed: {e}")))?;

            let hidden = self
                .model
                .forward(&input_ids, &token_type_ids, Some(&attention_mask))
                .map_err(|e| AppError::Llm(format!("Embedding forward pass failed: {e}")))?;

            let pooled = masked_mean_pool_l2(&hidden, &attention_mask)?;
            let rows = pooled
                .to_vec2::<f32>()
                .map_err(|e| AppError::Llm(format!("Failed to read pooled embeddings: {e}")))?;
            results.extend(rows);
        }

        Ok(results)
    }
}

fn masked_mean_pool_l2(hidden: &Tensor, attention_mask: &Tensor) -> AppResult<Tensor> {
    let mask_f32 = attention_mask
        .to_dtype(hidden.dtype())
        .map_err(|e| AppError::Llm(e.to_string()))?
        .unsqueeze(2)
        .map_err(|e| AppError::Llm(e.to_string()))?;
    let summed = hidden
        .broadcast_mul(&mask_f32)
        .and_then(|t| t.sum(1))
        .map_err(|e| AppError::Llm(e.to_string()))?;
    let counts = mask_f32
        .sum(1)
        .and_then(|t| t.clamp(1e-12_f64, f64::MAX))
        .map_err(|e| AppError::Llm(e.to_string()))?;
    let mean = summed
        .broadcast_div(&counts)
        .map_err(|e| AppError::Llm(e.to_string()))?;
    let norms = mean
        .sqr()
        .and_then(|t| t.sum_keepdim(1))
        .and_then(|t| t.sqrt())
        .and_then(|t| t.clamp(1e-12_f64, f64::MAX))
        .map_err(|e| AppError::Llm(e.to_string()))?;
    mean.broadcast_div(&norms)
        .map_err(|e| AppError::Llm(e.to_string()))
}

struct CachedEmbedder {
    model_dir: PathBuf,
    embedder: LocalEmbedder,
}

fn embedder_cache() -> &'static Mutex<Option<CachedEmbedder>> {
    static CACHE: OnceLock<Mutex<Option<CachedEmbedder>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

pub fn invalidate_cached_embedder() {
    *embedder_cache().lock().unwrap() = None;
}

pub fn embed_with_local_model(
    model_dir: &Path,
    texts: &[String],
    kind: EmbedKind,
) -> AppResult<Vec<Vec<f32>>> {
    let mut guard = embedder_cache().lock().unwrap();
    let needs_reload = guard
        .as_ref()
        .is_none_or(|cached| cached.model_dir != model_dir);
    if needs_reload {
        let embedder = LocalEmbedder::load_from_dir(model_dir)?;
        *guard = Some(CachedEmbedder {
            model_dir: model_dir.to_path_buf(),
            embedder,
        });
    }
    guard
        .as_ref()
        .expect("cached embedder just initialized")
        .embedder
        .embed_batch(texts, kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use candle_nn::VarMap;

    #[test]
    fn tiny_candle_bert_produces_l2_normalized_multilingual_embeddings() {
        let device = Device::Cpu;
        let cfg = Config {
            vocab_size: 16,
            hidden_size: 8,
            num_hidden_layers: 1,
            num_attention_heads: 2,
            intermediate_size: 16,
            max_position_embeddings: 32,
            type_vocab_size: 2,
            pad_token_id: 0,
            ..Default::default()
        };

        let varmap = VarMap::new();
        let vb = VarBuilder::from_varmap(&varmap, DType::F32, &device);
        let model = BertModel::load(vb, &cfg).unwrap();

        let tok_json = r#"{
            "version": "2.0",
            "truncation": null,
            "padding": null,
            "added_tokens": [
                {"id": 0, "content": "<pad>", "single_word": false, "lstrip": false, "rstrip": false, "normalized": false, "special": true},
                {"id": 1, "content": "<unk>", "single_word": false, "lstrip": false, "rstrip": false, "normalized": false, "special": true}
            ],
            "normalizer": null,
            "pre_tokenizer": {"type": "Whitespace"},
            "post_processor": null,
            "decoder": null,
            "model": {
                "type": "WordLevel",
                "vocab": {"<pad>": 0, "<unk>": 1, "query:": 2, "passage:": 3, "rapat": 4, "anggaran": 5, "budget": 6, "meeting": 7},
                "unk_token": "<unk>"
            }
        }"#;
        let tokenizer = tokenizers::from_str(tok_json).unwrap();
        let embedder = LocalEmbedder {
            model,
            tokenizer,
            device,
            max_seq_len: 16,
            pad_id: 0,
        };

        let texts = vec!["rapat anggaran".to_string(), "budget meeting".to_string()];
        let vecs = embedder.embed_batch(&texts, EmbedKind::Passage).unwrap();
        assert_eq!(vecs.len(), 2);
        for v in &vecs {
            assert_eq!(v.len(), 8);
            let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            assert!((norm - 1.0).abs() < 1e-4, "expected unit norm, got {norm}");
            assert!(v.iter().all(|x| x.is_finite()));
        }
    }
}
