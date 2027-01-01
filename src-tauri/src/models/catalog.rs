use serde::{Deserialize, Serialize};
use std::process::Command;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelArtifact {
    pub id: String,
    pub name: String,
    pub kind: String, // "whisper" | "diarization" | "runtime"
    pub description: String,
    pub size_mb: u64,
    pub url: String,
    pub archive_type: String, // "none" | "zip" | "tar.bz2"
    pub relative_path: String,
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub artifact: ModelArtifact,
    pub installed: bool,
    pub local_path: Option<String>,
    pub runtime_variant: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub os: String,
    pub arch: String,
    pub gpu_name: Option<String>,
    pub vram_mb: Option<u64>,
    pub recommended_backend: String,
    pub recommended_whisper_model: String,
}

static HARDWARE_CACHE: OnceLock<HardwareInfo> = OnceLock::new();

pub fn detect_hardware() -> HardwareInfo {
    HARDWARE_CACHE
        .get_or_init(|| {
            let os = std::env::consts::OS.to_string();
            let arch = std::env::consts::ARCH.to_string();

            let mut gpu_name: Option<String> = None;
            let mut vram_mb: Option<u64> = None;

            if let Ok(output) = Command::new("nvidia-smi")
                .args([
                    "--query-gpu=name,memory.total",
                    "--format=csv,noheader,nounits",
                ])
                .output()
            {
                if output.status.success() {
                    let text = String::from_utf8_lossy(&output.stdout);
                    if let Some(first_line) = text.lines().next() {
                        let parts: Vec<&str> = first_line.split(',').map(|s| s.trim()).collect();
                        if !parts.is_empty() && !parts[0].is_empty() {
                            gpu_name = Some(parts[0].to_string());
                        }
                        if parts.len() >= 2 {
                            vram_mb = parts[1].parse::<u64>().ok();
                        }
                    }
                }
            }

            let (recommended_backend, recommended_whisper_model) = match vram_mb {
                Some(v) if v >= 4000 => (
                    "NVIDIA CUDA / Vulkan GPU acceleration".to_string(),
                    "whisper-large-v3-turbo-q5_0".to_string(),
                ),
                Some(_) => (
                    "GPU-assisted (medium/small)".to_string(),
                    "whisper-small".to_string(),
                ),
                None if os == "macos" && arch == "aarch64" => (
                    "Apple Silicon Metal".to_string(),
                    "whisper-large-v3-turbo-q5_0".to_string(),
                ),
                None => ("CPU".to_string(), "whisper-small".to_string()),
            };

            HardwareInfo {
                os,
                arch,
                gpu_name,
                vram_mb,
                recommended_backend,
                recommended_whisper_model,
            }
        })
        .clone()
}

pub fn catalog_artifacts() -> Vec<ModelArtifact> {
    vec![
        ModelArtifact {
            id: "whisper-small".into(),
            name: "Whisper Small (Multilingual)".into(),
            kind: "whisper".into(),
            description: "Fast live-streaming transcription model (~466 MB). Ideal for real-time capture.".into(),
            size_mb: 466,
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin".into(),
            archive_type: "none".into(),
            relative_path: "whisper/ggml-small.bin".into(),
            recommended: true,
        },
        ModelArtifact {
            id: "whisper-medium".into(),
            name: "Whisper Medium (Multilingual)".into(),
            kind: "whisper".into(),
            description: "Balanced accuracy and memory footprint (~1.5 GB).".into(),
            size_mb: 1460,
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium.bin".into(),
            archive_type: "none".into(),
            relative_path: "whisper/ggml-medium.bin".into(),
            recommended: false,
        },
        ModelArtifact {
            id: "whisper-large-v3-turbo-q5_0".into(),
            name: "Whisper Large v3 Turbo (Q5_0)".into(),
            kind: "whisper".into(),
            description: "High-accuracy multilingual & code-switching model quantized for 6 GB GPUs (~574 MB).".into(),
            size_mb: 574,
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin".into(),
            archive_type: "none".into(),
            relative_path: "whisper/ggml-large-v3-turbo-q5_0.bin".into(),
            recommended: true,
        },
        ModelArtifact {
            id: "whisper-large-v3-turbo-q8_0".into(),
            name: "Whisper Large v3 Turbo (Q8_0)".into(),
            kind: "whisper".into(),
            description: "Highest-precision fast multilingual & Bahasa Indonesia/English code-switching model (~874 MB). Best for 6 GB+ GPUs.".into(),
            size_mb: 874,
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin".into(),
            archive_type: "none".into(),
            relative_path: "whisper/ggml-large-v3-turbo-q8_0.bin".into(),
            recommended: false,
        },
        ModelArtifact {
            id: "whisper-large-v3-q5_0".into(),
            name: "Whisper Large v3 (Q5_0)".into(),
            kind: "whisper".into(),
            description: "Full 32-layer decoder quantized to Q5_0 (~1.1 GB). Stronger post-meeting Bahasa Indonesia + English accuracy than Turbo.".into(),
            size_mb: 1081,
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-q5_0.bin".into(),
            archive_type: "none".into(),
            relative_path: "whisper/ggml-large-v3-q5_0.bin".into(),
            recommended: false,
        },
        ModelArtifact {
            id: "whisper-large-v3".into(),
            name: "Whisper Large v3 (FP16 Full)".into(),
            kind: "whisper".into(),
            description: "Unquantized full 32-layer Whisper Large v3 (~3.1 GB). Maximum local accuracy for post-meeting transcripts on 16–24 GB Apple Silicon (M4 Pro) or high-VRAM GPUs.".into(),
            size_mb: 3095,
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3.bin".into(),
            archive_type: "none".into(),
            relative_path: "whisper/ggml-large-v3.bin".into(),
            recommended: false,
        },
        ModelArtifact {
            id: "diarization-seg".into(),
            name: "Pyannote Segmentation 3.0 (ONNX)".into(),
            kind: "diarization".into(),
            description: "Local speaker turn segmentation model (no Hugging Face token required).".into(),
            size_mb: 6,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2".into(),
            archive_type: "tar.bz2".into(),
            relative_path: "diarization/sherpa-onnx-pyannote-segmentation-3-0/model.onnx".into(),
            recommended: true,
        },
        ModelArtifact {
            id: "diarization-emb".into(),
            name: "3D-Speaker Embedding (ONNX)".into(),
            kind: "diarization".into(),
            description: "Speaker voiceprint embedding model for multi-speaker clustering.".into(),
            size_mb: 28,
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx".into(),
            archive_type: "none".into(),
            relative_path: "diarization/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx".into(),
            recommended: true,
        },
        ModelArtifact {
            id: "embed-multilingual-e5-small".into(),
            name: "Multilingual E5 Small (Offline Embeddings, F16)".into(),
            kind: "embedding".into(),
            description: "Built-in pure-Rust Candle semantic search model supporting Bahasa Indonesia, English, and 90+ languages (~236 MB, 384-d).".into(),
            size_mb: 236,
            url: "https://huggingface.co/hale03/multilingual-e5-small-f16/resolve/main/model.safetensors".into(),
            archive_type: "hf_e5_bundle".into(),
            relative_path: "embeddings/multilingual-e5-small".into(),
            recommended: true,
        },
        ModelArtifact {
            id: "runtime-whisper-cli".into(),
            name: if cfg!(target_os = "macos") {
                "whisper.cpp CLI Runtime (macOS Metal via Homebrew)".into()
            } else {
                "whisper.cpp CLI Runtime (Windows x64)".into()
            },
            kind: "runtime".into(),
            description: if cfg!(target_os = "macos") {
                "Installs whisper-cli and whisper-server with Apple Silicon Metal support via Homebrew (brew install whisper-cpp).".into()
            } else {
                "Prebuilt native whisper.cpp runtime (whisper-cli + whisper-server) with automatic NVIDIA CUDA GPU acceleration and CPU fallback.".into()
            },
            size_mb: 12,
            url: if cfg!(target_os = "macos") {
                "https://formulae.brew.sh/formula/whisper-cpp".into()
            } else {
                "https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=10".into()
            },
            archive_type: if cfg!(target_os = "macos") {
                "homebrew_whisper".into()
            } else {
                "github_release".into()
            },
            relative_path: "bin/whisper".into(),
            recommended: true,
        },
        ModelArtifact {
            id: "runtime-sherpa-onnx".into(),
            name: if cfg!(target_os = "macos") {
                "sherpa-onnx Diarization Runtime (macOS Universal2)".into()
            } else {
                "sherpa-onnx Diarization Runtime (Windows x64)".into()
            },
            kind: "runtime".into(),
            description: if cfg!(target_os = "macos") {
                "Prebuilt sherpa-onnx offline speaker diarization binary for Apple Silicon & Intel Macs.".into()
            } else {
                "Prebuilt sherpa-onnx offline speaker diarization CLI binary.".into()
            },
            size_mb: 35,
            url: "https://api.github.com/repos/k2-fsa/sherpa-onnx/releases?per_page=10".into(),
            archive_type: "github_release".into(),
            relative_path: "bin/sherpa".into(),
            recommended: true,
        },
    ]
}
