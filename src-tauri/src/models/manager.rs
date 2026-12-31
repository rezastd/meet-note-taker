use crate::error::{AppError, AppResult};
use crate::models::catalog::{catalog_artifacts, ModelStatus};
use crate::security::enforce_network_policy;
use bzip2::read::BzDecoder;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use tar::Archive;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub stage: String, // "downloading" | "extracting" | "completed" | "error"
    pub error: Option<String>,
}

pub fn models_root(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("models")
}

pub fn resolve_whisper_model_path(app_data_dir: &Path, model_id_or_path: &str) -> Option<PathBuf> {
    let direct = PathBuf::from(model_id_or_path);
    if direct.is_file() {
        return Some(direct);
    }
    let root = models_root(app_data_dir);
    for art in catalog_artifacts() {
        if art.kind == "whisper"
            && (art.id == model_id_or_path || model_id_or_path.ends_with(&art.id))
        {
            let p = root.join(&art.relative_path);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // Also check whisper/<name>.bin
    let candidate = root.join("whisper").join(format!("{model_id_or_path}.bin"));
    if candidate.is_file() {
        return Some(candidate);
    }
    None
}

/// Picks the best installed local Whisper model for live streaming:
/// tries `preferred_live`, then `fallback_final`, then any installed catalog Whisper model.
pub fn resolve_best_live_whisper_model(
    app_data_dir: &Path,
    preferred_live: &str,
    fallback_final: &str,
) -> Option<String> {
    if resolve_whisper_model_path(app_data_dir, preferred_live).is_some() {
        return Some(preferred_live.to_string());
    }
    if resolve_whisper_model_path(app_data_dir, fallback_final).is_some() {
        return Some(fallback_final.to_string());
    }
    let candidates = if is_whisper_gpu_runtime_installed(app_data_dir) {
        [
            "whisper-large-v3-turbo-q5_0",
            "whisper-large-v3-turbo-q8_0",
            "whisper-small",
            "whisper-medium",
        ]
    } else {
        [
            "whisper-small",
            "whisper-large-v3-turbo-q5_0",
            "whisper-large-v3-turbo-q8_0",
            "whisper-medium",
        ]
    };
    for id in candidates {
        if resolve_whisper_model_path(app_data_dir, id).is_some() {
            return Some(id.to_string());
        }
    }
    None
}

pub fn find_executable_in_dir(dir: &Path, candidates: &[&str]) -> Option<PathBuf> {
    if !dir.exists() {
        return None;
    }
    let mut best: Option<(usize, PathBuf)> = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&cur) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                    let lower = fname.to_ascii_lowercase();
                    for (idx, c) in candidates.iter().enumerate() {
                        if lower == c.to_ascii_lowercase()
                            && best.as_ref().is_none_or(|(best_idx, _)| idx < *best_idx)
                        {
                            best = Some((idx, path.clone()));
                            if idx == 0 {
                                return Some(path);
                            }
                        }
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

pub fn resolve_whisper_cli(app_data_dir: &Path) -> Option<PathBuf> {
    let root = models_root(app_data_dir).join("bin").join("whisper");
    let names = if cfg!(target_os = "windows") {
        &["whisper-cli.exe"][..]
    } else {
        &["whisper-cli"][..]
    };
    if let Some(p) = find_executable_in_dir(&root, names) {
        return Some(p);
    }
    // Check system PATH
    for n in names {
        if let Ok(path) = which_in_path(n) {
            return Some(path);
        }
    }
    None
}

pub fn resolve_whisper_server(app_data_dir: &Path) -> Option<PathBuf> {
    let root = models_root(app_data_dir).join("bin").join("whisper");
    let names = if cfg!(target_os = "windows") {
        &["whisper-server.exe"][..]
    } else {
        &["whisper-server"][..]
    };
    if let Some(p) = find_executable_in_dir(&root, names) {
        return Some(p);
    }
    for n in names {
        if let Ok(path) = which_in_path(n) {
            return Some(path);
        }
    }
    None
}

pub fn is_whisper_gpu_runtime_installed(app_data_dir: &Path) -> bool {
    if cfg!(target_os = "macos") {
        return resolve_whisper_cli(app_data_dir).is_some();
    }
    let root = models_root(app_data_dir).join("bin").join("whisper");
    if !root.exists() {
        return false;
    }
    let mut stack = vec![root];
    while let Some(cur) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&cur) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                    let lower = fname.to_ascii_lowercase();
                    if lower == "ggml-cuda.dll"
                        || lower == "ggml-vulkan.dll"
                        || lower.starts_with("cublas64_")
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn resolve_sherpa_diarize_cli(app_data_dir: &Path) -> Option<PathBuf> {
    let root = models_root(app_data_dir).join("bin").join("sherpa");
    let names = if cfg!(target_os = "windows") {
        &["sherpa-onnx-offline-speaker-diarization.exe"][..]
    } else {
        &["sherpa-onnx-offline-speaker-diarization"][..]
    };
    if let Some(p) = find_executable_in_dir(&root, names) {
        return Some(p);
    }
    for n in names {
        if let Ok(path) = which_in_path(n) {
            return Some(path);
        }
    }
    None
}

pub fn resolve_diarization_models(app_data_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let root = models_root(app_data_dir);
    let seg = root.join("diarization/sherpa-onnx-pyannote-segmentation-3-0/model.onnx");
    let emb = root.join("diarization/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx");
    if seg.is_file() && emb.is_file() {
        Some((seg, emb))
    } else {
        None
    }
}

pub fn resolve_speaker_embedding_model(app_data_dir: &Path) -> Option<PathBuf> {
    let emb = models_root(app_data_dir)
        .join("diarization/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx");
    emb.is_file().then_some(emb)
}

pub fn resolve_sherpa_c_api_lib(app_data_dir: &Path) -> Option<PathBuf> {
    let root = models_root(app_data_dir).join("bin").join("sherpa");
    let names = if cfg!(target_os = "windows") {
        &["sherpa-onnx-c-api.dll"][..]
    } else if cfg!(target_os = "macos") {
        &["libsherpa-onnx-c-api.dylib"][..]
    } else {
        &["libsherpa-onnx-c-api.so"][..]
    };
    find_executable_in_dir(&root, names)
}

pub fn is_voiceprint_extraction_ready(app_data_dir: &Path) -> bool {
    resolve_sherpa_c_api_lib(app_data_dir).is_some()
        && resolve_speaker_embedding_model(app_data_dir).is_some()
}

pub fn resolve_local_embedding_dir(app_data_dir: &Path) -> Option<PathBuf> {
    let dir = models_root(app_data_dir)
        .join("embeddings")
        .join("multilingual-e5-small");
    if dir.join("config.json").is_file()
        && dir.join("tokenizer.json").is_file()
        && dir.join("model.safetensors").is_file()
    {
        Some(dir)
    } else {
        None
    }
}

fn which_in_path(bin: &str) -> Result<PathBuf, ()> {
    #[cfg(target_os = "macos")]
    {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let candidate = Path::new(dir).join(bin);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    let paths = std::env::var_os("PATH").ok_or(())?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(())
}

pub fn list_model_statuses(app_data_dir: &Path) -> Vec<ModelStatus> {
    let root = models_root(app_data_dir);
    catalog_artifacts()
        .into_iter()
        .map(|artifact| {
            let (installed, local_path, runtime_variant) = match artifact.id.as_str() {
                "runtime-whisper-cli" => {
                    let p = resolve_whisper_cli(app_data_dir);
                    let ok = p.is_some();
                    let variant = if ok {
                        if cfg!(target_os = "macos") {
                            Some("Metal GPU".to_string())
                        } else if is_whisper_gpu_runtime_installed(app_data_dir) {
                            Some("CUDA GPU".to_string())
                        } else {
                            Some("CPU".to_string())
                        }
                    } else {
                        None
                    };
                    (ok, p.map(|x| x.to_string_lossy().to_string()), variant)
                }
                "runtime-sherpa-onnx" => {
                    let p = resolve_sherpa_diarize_cli(app_data_dir);
                    (
                        p.is_some(),
                        p.map(|x| x.to_string_lossy().to_string()),
                        None,
                    )
                }
                "embed-multilingual-e5-small" => {
                    let p = resolve_local_embedding_dir(app_data_dir);
                    let ok = p.is_some();
                    (
                        ok,
                        p.map(|x| x.to_string_lossy().to_string()),
                        ok.then_some("CPU (384-d)".to_string()),
                    )
                }
                _ => {
                    let p = root.join(&artifact.relative_path);
                    let ok = p.is_file();
                    (
                        ok,
                        if ok {
                            Some(p.to_string_lossy().to_string())
                        } else {
                            None
                        },
                        None,
                    )
                }
            };
            ModelStatus {
                artifact,
                installed,
                local_path,
                runtime_variant,
            }
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<GitHubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubAsset {
    pub name: String,
    pub browser_download_url: String,
}

fn archive_type_for_name(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".tar.bz2") {
        Some("tar.bz2")
    } else if lower.ends_with(".zip") {
        Some("zip")
    } else {
        None
    }
}

/// Selects the best archive `(download_url, archive_type)` from GitHub releases for the current OS.
pub fn select_release_asset(
    artifact_id: &str,
    releases: &[GitHubRelease],
) -> Option<(String, String)> {
    let prefer_gpu = crate::models::catalog::detect_hardware().gpu_name.is_some();
    select_release_asset_for_os_with_gpu(artifact_id, releases, std::env::consts::OS, prefer_gpu)
}

/// Selects the best archive `(download_url, archive_type)` from GitHub releases for `target_os` (CPU default).
pub fn select_release_asset_for_os(
    artifact_id: &str,
    releases: &[GitHubRelease],
    target_os: &str,
) -> Option<(String, String)> {
    select_release_asset_for_os_with_gpu(artifact_id, releases, target_os, false)
}

/// Selects the best archive `(download_url, archive_type)` from GitHub releases for `target_os`.
pub fn select_release_asset_for_os_with_gpu(
    artifact_id: &str,
    releases: &[GitHubRelease],
    target_os: &str,
    prefer_gpu: bool,
) -> Option<(String, String)> {
    match artifact_id {
        "runtime-whisper-cli" => {
            if prefer_gpu && target_os == "windows" {
                for rel in releases.iter().filter(|r| !r.draft) {
                    if let Some(cuda12) = rel.assets.iter().find(|a| {
                        let n = a.name.to_ascii_lowercase();
                        n.ends_with(".zip")
                            && n.contains("whisper")
                            && n.contains("cublas")
                            && n.contains("12")
                            && n.contains("x64")
                            && !n.contains("arm")
                            && !n.contains("win32")
                    }) {
                        return Some((cuda12.browser_download_url.clone(), "zip".to_string()));
                    }
                    if let Some(cuda_any) = rel.assets.iter().find(|a| {
                        let n = a.name.to_ascii_lowercase();
                        n.ends_with(".zip")
                            && n.contains("whisper")
                            && (n.contains("cublas") || n.contains("cuda"))
                            && n.contains("x64")
                            && !n.contains("arm")
                            && !n.contains("win32")
                    }) {
                        return Some((cuda_any.browser_download_url.clone(), "zip".to_string()));
                    }
                }
            }

            for rel in releases.iter().filter(|r| !r.draft) {
                if let Some(exact) = rel
                    .assets
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case("whisper-bin-x64.zip"))
                {
                    return Some((exact.browser_download_url.clone(), "zip".to_string()));
                }
                if let Some(preferred) = rel.assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    n.ends_with(".zip")
                        && n.contains("whisper")
                        && n.contains("bin")
                        && n.contains("x64")
                        && !n.contains("arm")
                        && !n.contains("win32")
                        && !n.contains("cuda")
                        && !n.contains("cublas")
                        && !n.contains("xcframework")
                }) {
                    return Some((preferred.browser_download_url.clone(), "zip".to_string()));
                }
                if let Some(fallback) = rel.assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    n.ends_with(".zip")
                        && n.contains("whisper")
                        && n.contains("x64")
                        && !n.contains("arm")
                        && !n.contains("xcframework")
                }) {
                    return Some((fallback.browser_download_url.clone(), "zip".to_string()));
                }
            }
            None
        }
        "runtime-sherpa-onnx" => {
            let platform_needle = if target_os == "macos" {
                "osx-universal2"
            } else {
                "win-x64"
            };
            for rel in releases
                .iter()
                .filter(|r| !r.draft && r.tag_name.starts_with('v'))
            {
                if let Some(release_pkg) = rel.assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    archive_type_for_name(&n).is_some()
                        && n.contains(platform_needle)
                        && n.contains("shared")
                        && !n.contains("cuda")
                        && !n.contains("directml")
                        && !n.contains("no-tts")
                        && !n.contains("-lib.")
                        && !n.contains("debug")
                        && !n.contains("minsizerel")
                        && !n.contains("relwithdebinfo")
                }) {
                    if let Some(kind) = archive_type_for_name(&release_pkg.name) {
                        return Some((release_pkg.browser_download_url.clone(), kind.to_string()));
                    }
                }
                if let Some(preferred) = rel.assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    archive_type_for_name(&n).is_some()
                        && n.contains(platform_needle)
                        && n.contains("shared")
                        && !n.contains("cuda")
                        && !n.contains("directml")
                        && !n.contains("no-tts")
                }) {
                    if let Some(kind) = archive_type_for_name(&preferred.name) {
                        return Some((preferred.browser_download_url.clone(), kind.to_string()));
                    }
                }
                if let Some(shared) = rel.assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    archive_type_for_name(&n).is_some()
                        && n.contains(platform_needle)
                        && n.contains("shared")
                        && !n.contains("cuda")
                        && !n.contains("directml")
                }) {
                    if let Some(kind) = archive_type_for_name(&shared.name) {
                        return Some((shared.browser_download_url.clone(), kind.to_string()));
                    }
                }
                if let Some(fallback) = rel.assets.iter().find(|a| {
                    let n = a.name.to_ascii_lowercase();
                    archive_type_for_name(&n).is_some()
                        && (n.contains(platform_needle)
                            || (target_os == "macos" && n.contains("osx-arm64")))
                }) {
                    if let Some(kind) = archive_type_for_name(&fallback.name) {
                        return Some((fallback.browser_download_url.clone(), kind.to_string()));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

pub async fn download_artifact(
    app: AppHandle,
    app_data_dir: &Path,
    artifact_id: &str,
    strict_local_only: bool,
) -> AppResult<ModelStatus> {
    let artifact = catalog_artifacts()
        .into_iter()
        .find(|a| a.id == artifact_id)
        .ok_or_else(|| AppError::NotFound(format!("Unknown model/runtime '{artifact_id}'")))?;

    enforce_network_policy(&artifact.url, strict_local_only)?;

    let root = models_root(app_data_dir);
    std::fs::create_dir_all(&root)?;

    let emit = |downloaded: u64, total: Option<u64>, stage: &str, err: Option<String>| {
        let _ = app.emit(
            "model-download-progress",
            ModelDownloadProgress {
                id: artifact.id.clone(),
                downloaded_bytes: downloaded,
                total_bytes: total,
                stage: stage.to_string(),
                error: err,
            },
        );
    };

    emit(0, None, "downloading", None);

    if artifact.archive_type == "homebrew_whisper" {
        let brew = which_in_path("brew").map_err(|_| {
            let msg = "Homebrew not found. Install Homebrew (https://brew.sh) or run 'brew install whisper-cpp' in Terminal.".to_string();
            emit(0, None, "error", Some(msg.clone()));
            AppError::NotFound(msg)
        })?;
        let out = tokio::task::spawn_blocking(move || {
            std::process::Command::new(brew)
                .args(["install", "whisper-cpp"])
                .output()
        })
        .await
        .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))??;

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let msg = format!("brew install whisper-cpp failed: {}", stderr.trim());
            emit(0, None, "error", Some(msg.clone()));
            return Err(AppError::Io(std::io::Error::other(msg)));
        }

        emit(1, Some(1), "completed", None);
        return list_model_statuses(app_data_dir)
            .into_iter()
            .find(|s| s.artifact.id == artifact_id)
            .ok_or_else(|| AppError::NotFound(artifact_id.to_string()));
    }

    let client = reqwest::Client::builder()
        .user_agent("Folio-MeetNoteTaker/0.1")
        .build()?;

    if artifact.archive_type == "hf_e5_bundle" {
        let dest_dir = root.join(&artifact.relative_path);
        std::fs::create_dir_all(&dest_dir)?;
        let bases = [
            "https://huggingface.co/hale03/multilingual-e5-small-f16/resolve/main",
            "https://huggingface.co/intfloat/multilingual-e5-small/resolve/main",
        ];
        let files = ["config.json", "tokenizer.json", "model.safetensors"];
        let mut last_err = None;
        let mut succeeded = false;

        for base in bases {
            let mut bundle_ok = true;
            for file_name in files {
                let url = format!("{base}/{file_name}");
                enforce_network_policy(&url, strict_local_only)?;
                let resp = match client.get(&url).send().await {
                    Ok(r) if r.status().is_success() => r,
                    Ok(r) => {
                        last_err = Some(format!("HTTP {} downloading {url}", r.status()));
                        bundle_ok = false;
                        break;
                    }
                    Err(e) => {
                        last_err = Some(format!("Failed downloading {url}: {e}"));
                        bundle_ok = false;
                        break;
                    }
                };

                let total_bytes = resp.content_length();
                let target_file = dest_dir.join(file_name);
                let tmp_part = target_file.with_extension("part");
                let mut file = File::create(&tmp_part)?;
                let mut downloaded: u64 = 0;
                let mut stream = resp.bytes_stream();
                let mut last_reported: u64 = 0;
                let report_stream = file_name == "model.safetensors";

                while let Some(chunk) = stream.next().await {
                    let bytes = chunk?;
                    file.write_all(&bytes)?;
                    downloaded += bytes.len() as u64;
                    if report_stream && downloaded - last_reported >= 262_144 {
                        last_reported = downloaded;
                        emit(downloaded, total_bytes, "downloading", None);
                    }
                }
                file.flush()?;
                drop(file);
                if target_file.exists() {
                    let _ = std::fs::remove_file(&target_file);
                }
                std::fs::rename(&tmp_part, &target_file)?;
                if report_stream {
                    emit(downloaded, total_bytes, "completed", None);
                }
            }
            if bundle_ok {
                succeeded = true;
                break;
            }
        }

        if !succeeded {
            let msg = last_err
                .unwrap_or_else(|| "Failed to download Multilingual E5 Small model files.".into());
            emit(0, None, "error", Some(msg.clone()));
            return Err(AppError::Io(std::io::Error::other(msg)));
        }

        crate::llm::local_embed::invalidate_cached_embedder();
        return list_model_statuses(app_data_dir)
            .into_iter()
            .find(|s| s.artifact.id == artifact_id)
            .ok_or_else(|| AppError::NotFound(artifact_id.to_string()));
    }

    let (download_url, resolved_archive_type) = if artifact.archive_type == "github_release" {
        let meta_resp = client
            .get(&artifact.url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await?;
        if !meta_resp.status().is_success() {
            let msg = format!(
                "Failed to query GitHub releases ({}) for {}",
                meta_resp.status(),
                artifact.url
            );
            emit(0, None, "error", Some(msg.clone()));
            return Err(AppError::Io(std::io::Error::other(msg)));
        }
        let releases: Vec<GitHubRelease> = meta_resp.json().await?;
        let Some((resolved_url, resolved_kind)) = select_release_asset(&artifact.id, &releases)
        else {
            let msg = format!(
                "No compatible Windows x64 release asset found for {}",
                artifact.name
            );
            emit(0, None, "error", Some(msg.clone()));
            return Err(AppError::NotFound(msg));
        };
        enforce_network_policy(&resolved_url, strict_local_only)?;
        (resolved_url, resolved_kind)
    } else {
        (artifact.url.clone(), artifact.archive_type.clone())
    };

    let resp = client.get(&download_url).send().await?;
    if !resp.status().is_success() {
        let msg = format!(
            "Download failed with HTTP {} for {}",
            resp.status(),
            download_url
        );
        emit(0, None, "error", Some(msg.clone()));
        return Err(AppError::Io(std::io::Error::other(msg)));
    }

    let total_bytes = resp.content_length();
    let target_file = match resolved_archive_type.as_str() {
        "none" => root.join(&artifact.relative_path),
        "zip" => root.join(format!("tmp_{}.zip", artifact.id)),
        "tar.bz2" => root.join(format!("tmp_{}.tar.bz2", artifact.id)),
        _ => root.join(&artifact.relative_path),
    };
    if let Some(parent) = target_file.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let tmp_part = target_file.with_extension("part");
    let mut file = File::create(&tmp_part)?;
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    let mut last_reported: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        if downloaded - last_reported >= 262_144 {
            last_reported = downloaded;
            emit(downloaded, total_bytes, "downloading", None);
        }
    }
    file.flush()?;
    drop(file);
    std::fs::rename(&tmp_part, &target_file)?;

    if resolved_archive_type != "none" {
        emit(downloaded, total_bytes, "extracting", None);
        let extract_dest = match artifact.id.as_str() {
            "diarization-seg" => root.join("diarization"),
            "runtime-whisper-cli" => root.join("bin").join("whisper"),
            "runtime-sherpa-onnx" => root.join("bin").join("sherpa"),
            _ => root.clone(),
        };
        if artifact.id == "runtime-whisper-cli" && extract_dest.is_dir() {
            let _ = std::fs::remove_dir_all(&extract_dest);
        }
        std::fs::create_dir_all(&extract_dest)?;

        if resolved_archive_type == "zip" {
            let f = File::open(&target_file)?;
            let mut archive = zip::ZipArchive::new(f)
                .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))?;
            archive
                .extract(&extract_dest)
                .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))?;
        } else if resolved_archive_type == "tar.bz2" {
            let f = File::open(&target_file)?;
            let decompressor = BzDecoder::new(f);
            let mut archive = Archive::new(decompressor);
            archive.unpack(&extract_dest)?;
        }
        #[cfg(unix)]
        {
            ensure_unix_executables(&extract_dest);
        }
        let _ = std::fs::remove_file(&target_file);
    }

    emit(downloaded, total_bytes, "completed", None);

    list_model_statuses(app_data_dir)
        .into_iter()
        .find(|s| s.artifact.id == artifact_id)
        .ok_or_else(|| AppError::NotFound(artifact_id.to_string()))
}

pub fn delete_artifact(app_data_dir: &Path, artifact_id: &str) -> AppResult<()> {
    let artifact = catalog_artifacts()
        .into_iter()
        .find(|a| a.id == artifact_id)
        .ok_or_else(|| AppError::NotFound(format!("Unknown model/runtime '{artifact_id}'")))?;
    let root = models_root(app_data_dir);
    let target = root.join(&artifact.relative_path);
    if target.is_file() {
        std::fs::remove_file(&target)?;
    } else if target.is_dir() {
        std::fs::remove_dir_all(&target)?;
    } else if artifact_id == "diarization-seg" {
        if let Some(parent) = target.parent() {
            if parent.is_dir() {
                std::fs::remove_dir_all(parent)?;
            }
        }
    }
    if artifact_id == "embed-multilingual-e5-small" {
        crate::llm::local_embed::invalidate_cached_embedder();
    }
    Ok(())
}

#[cfg(unix)]
fn ensure_unix_executables(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&cur) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p
                    .parent()
                    .and_then(|par| par.file_name())
                    .and_then(|s| s.to_str())
                    == Some("bin")
                {
                    if let Ok(meta) = std::fs::metadata(&p) {
                        let mut perms = meta.permissions();
                        perms.set_mode(perms.mode() | 0o755);
                        let _ = std::fs::set_permissions(&p, perms);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_whisper_win_x64_across_releases() {
        let releases = vec![
            GitHubRelease {
                tag_name: "v1.8.0".into(),
                draft: false,
                prerelease: false,
                assets: vec![GitHubAsset {
                    name: "whisper-v1.8.0-xcframework.zip".into(),
                    browser_download_url: "https://example.com/xc.zip".into(),
                }],
            },
            GitHubRelease {
                tag_name: "v1.7.6".into(),
                draft: false,
                prerelease: false,
                assets: vec![
                    GitHubAsset {
                        name: "whisper-cublas-12.4-bin-x64.zip".into(),
                        browser_download_url: "https://example.com/cuda.zip".into(),
                    },
                    GitHubAsset {
                        name: "whisper-bin-x64.zip".into(),
                        browser_download_url: "https://example.com/whisper-bin-x64.zip".into(),
                    },
                ],
            },
        ];

        let picked =
            select_release_asset_for_os("runtime-whisper-cli", &releases, "windows").unwrap();
        assert_eq!(picked.0, "https://example.com/whisper-bin-x64.zip");
        assert_eq!(picked.1, "zip");
    }

    #[test]
    fn selects_whisper_cuda_on_windows_when_gpu_preferred() {
        let releases = vec![GitHubRelease {
            tag_name: "v1.7.6".into(),
            draft: false,
            prerelease: false,
            assets: vec![
                GitHubAsset {
                    name: "whisper-bin-x64.zip".into(),
                    browser_download_url: "https://example.com/whisper-bin-x64.zip".into(),
                },
                GitHubAsset {
                    name: "whisper-cublas-12.4.0-bin-x64.zip".into(),
                    browser_download_url: "https://example.com/whisper-cublas-12.4.0-bin-x64.zip"
                        .into(),
                },
            ],
        }];

        let picked_gpu =
            select_release_asset_for_os_with_gpu("runtime-whisper-cli", &releases, "windows", true)
                .unwrap();
        assert_eq!(
            picked_gpu.0,
            "https://example.com/whisper-cublas-12.4.0-bin-x64.zip"
        );

        let picked_cpu = select_release_asset_for_os_with_gpu(
            "runtime-whisper-cli",
            &releases,
            "windows",
            false,
        )
        .unwrap();
        assert_eq!(picked_cpu.0, "https://example.com/whisper-bin-x64.zip");
    }

    #[test]
    fn selects_sherpa_win_x64_skipping_model_tags() {
        let releases = vec![
            GitHubRelease {
                tag_name: "speaker-segmentation-models".into(),
                draft: false,
                prerelease: false,
                assets: vec![GitHubAsset {
                    name: "sherpa-onnx-pyannote-segmentation-3-0.tar.bz2".into(),
                    browser_download_url: "https://example.com/model.tar.bz2".into(),
                }],
            },
            GitHubRelease {
                tag_name: "v1.12.23".into(),
                draft: false,
                prerelease: false,
                assets: vec![
                    GitHubAsset {
                        name: "sherpa-onnx-v1.12.23-win-x64-cuda.tar.bz2".into(),
                        browser_download_url: "https://example.com/cuda.tar.bz2".into(),
                    },
                    GitHubAsset {
                        name: "sherpa-onnx-v1.12.23-win-x64-shared.tar.bz2".into(),
                        browser_download_url: "https://example.com/win-x64-shared.tar.bz2".into(),
                    },
                ],
            },
        ];

        let picked =
            select_release_asset_for_os("runtime-sherpa-onnx", &releases, "windows").unwrap();
        assert_eq!(picked.0, "https://example.com/win-x64-shared.tar.bz2");
        assert_eq!(picked.1, "tar.bz2");
    }

    // `resolve_whisper_cli` only looks for `whisper-cli.exe` on Windows
    // (and otherwise falls back to PATH), so this scenario is Windows-only.
    #[cfg(windows)]
    #[test]
    fn resolves_whisper_cli_ignoring_deprecated_main_exe() {
        let tmp = std::env::temp_dir().join("folio_test_whisper_cli_priority");
        let _ = std::fs::remove_dir_all(&tmp);
        let release_dir = tmp
            .join("models")
            .join("bin")
            .join("whisper")
            .join("Release");
        std::fs::create_dir_all(&release_dir).unwrap();
        std::fs::write(release_dir.join("main.exe"), b"stub").unwrap();
        std::fs::write(release_dir.join("whisper-cli.exe"), b"real").unwrap();

        let prioritized = find_executable_in_dir(&tmp, &["whisper-cli.exe", "main.exe"]).unwrap();
        assert_eq!(
            prioritized.file_name().unwrap().to_string_lossy(),
            "whisper-cli.exe"
        );

        let resolved = resolve_whisper_cli(&tmp).unwrap();
        assert_eq!(
            resolved.file_name().unwrap().to_string_lossy(),
            "whisper-cli.exe"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn selects_sherpa_macos_universal2() {
        let releases = vec![
            GitHubRelease {
                tag_name: "speaker-segmentation-models".into(),
                draft: false,
                prerelease: false,
                assets: vec![GitHubAsset {
                    name: "sherpa-onnx-pyannote-segmentation-3-0.tar.bz2".into(),
                    browser_download_url: "https://example.com/model.tar.bz2".into(),
                }],
            },
            GitHubRelease {
                tag_name: "v1.12.23".into(),
                draft: false,
                prerelease: false,
                assets: vec![
                    GitHubAsset {
                        name: "sherpa-onnx-v1.12.23-win-x64-shared.tar.bz2".into(),
                        browser_download_url: "https://example.com/win.tar.bz2".into(),
                    },
                    GitHubAsset {
                        name: "sherpa-onnx-v1.12.23-osx-universal2-shared.tar.bz2".into(),
                        browser_download_url: "https://example.com/osx-universal2-shared.tar.bz2"
                            .into(),
                    },
                ],
            },
        ];

        let picked =
            select_release_asset_for_os("runtime-sherpa-onnx", &releases, "macos").unwrap();
        assert_eq!(
            picked.0,
            "https://example.com/osx-universal2-shared.tar.bz2"
        );
        assert_eq!(picked.1, "tar.bz2");
    }
}
