//! Portable library backup: a zip archive (`manifest.json`, a `VACUUM INTO`
//! snapshot of `folio.db`, redacted `settings.json`, and `recordings/`).
//! With a passphrase the archive is encrypted as `FOLIOENC1`:
//! magic + 16-byte salt, then 1 MiB chunks, each chunk encrypted with
//! XChaCha20-Poly1305 under an Argon2id-derived key with a random nonce;
//! the chunk index and final-chunk flag are bound as AEAD associated data
//! so truncation/reordering is detected. All I/O is streamed chunk-by-chunk.

use crate::db::{Database, SCHEMA_VERSION};
use crate::error::{AppError, AppResult};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::XChaCha20Poly1305;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use zip::write::SimpleFileOptions;

const ENC_MAGIC: &[u8] = b"FOLIOENC1\n";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const CHUNK_SIZE: usize = 1024 * 1024;
const CHUNK_HEADER_LEN: usize = 8 + NONCE_LEN + 4 + 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub app_version: String,
    pub schema_version: i64,
    pub created_at: String,
    pub meeting_count: usize,
    pub recording_count: usize,
    pub has_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub manifest: BackupManifest,
    /// Where the previous library was moved aside (`pre-restore-<ts>/`).
    pub pre_restore_path: String,
}

fn invalid_state(message: impl Into<String>) -> AppError {
    AppError::InvalidState(message.into())
}

struct StagingDir(PathBuf);

impl StagingDir {
    fn new(parent: &Path, prefix: &str) -> AppResult<Self> {
        let path = parent.join(format!("{prefix}-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn unique_tmp_path(dest: &Path, suffix: &str) -> PathBuf {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "backup".to_string());
    parent.join(format!(".{stem}.tmp-{}{suffix}", Uuid::new_v4().simple()))
}

fn ensure_safe_backup_target_entry(path: &Path) -> AppResult<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            let ft = meta.file_type();
            if ft.is_symlink() {
                return Err(invalid_state(
                    "Refusing to write backup to a symbolic link.",
                ));
            }
            if !ft.is_file() {
                return Err(invalid_state("Backup destination must be a regular file."));
            }
            Ok(())
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn validate_backup_write_path(dest: &Path) -> AppResult<PathBuf> {
    if dest.as_os_str().is_empty() {
        return Err(invalid_state("Backup destination path cannot be empty."));
    }
    if dest.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid_state(
            "Backup destination cannot contain parent traversal ('..').",
        ));
    }
    let file_name = dest
        .file_name()
        .filter(|n| !n.is_empty())
        .ok_or_else(|| invalid_state("Backup destination needs a file name."))?;
    let ext = dest
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| !e.is_empty())
        .ok_or_else(|| invalid_state("Backup destination must include a valid extension."))?;
    if !matches!(ext.as_str(), "folio-backup" | "enc") {
        return Err(invalid_state(format!(
            "Unsupported backup extension '.{ext}' (expected: folio-backup, enc)."
        )));
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| invalid_state("Backup destination must include a directory."))?;
    let validated_parent =
        crate::security::validate_directory_setting(&parent.to_string_lossy(), "backup_folder")?;
    let canonical_parent = std::fs::canonicalize(&validated_parent)
        .map_err(|_| invalid_state("Backup destination directory does not exist."))?;
    if !canonical_parent.is_dir() {
        return Err(invalid_state(
            "Backup destination parent is not a directory.",
        ));
    }
    let validated = canonical_parent.join(file_name);
    if validated.parent() != Some(canonical_parent.as_path()) {
        return Err(invalid_state(
            "Backup destination escaped its selected directory.",
        ));
    }
    ensure_safe_backup_target_entry(&validated)?;
    Ok(validated)
}

/// Validates a readable backup archive path before inspecting or restoring.
pub fn validate_backup_read_path(path: &Path) -> AppResult<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(invalid_state("Backup path cannot be empty."));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid_state(
            "Backup path cannot contain parent traversal ('..').",
        ));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| !e.is_empty())
        .ok_or_else(|| invalid_state("Backup file must include a valid extension."))?;
    if !matches!(ext.as_str(), "folio-backup" | "enc" | "zip") {
        return Err(invalid_state(format!(
            "Unsupported backup extension '.{ext}' (expected: folio-backup, enc, zip)."
        )));
    }
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| AppError::NotFound("Backup file does not exist.".into()))?;
    let ft = meta.file_type();
    if ft.is_symlink() {
        return Err(invalid_state(
            "Refusing to read backup from a symbolic link.",
        ));
    }
    if !ft.is_file() {
        return Err(invalid_state("Backup path must be a regular file."));
    }
    std::fs::canonicalize(path).map_err(Into::into)
}

/// Creates a backup archive at `dest`. Refused while recording because the
/// WAV being written (and its in-flight DB state) cannot be snapshotted
/// coherently. Updates `backup_last_at` on success.
pub fn create_backup(
    db: &Database,
    app_data_dir: &Path,
    dest: &Path,
    passphrase: Option<&str>,
    app_version: &str,
    is_recording: bool,
) -> AppResult<BackupManifest> {
    if is_recording {
        return Err(invalid_state(
            "Cannot create a backup while recording. Stop the recording first.",
        ));
    }
    let validated_dest = validate_backup_write_path(dest)?;

    let staging = StagingDir::new(app_data_dir, ".backup")?;
    let stage = staging.path();

    // Database snapshot (WAL-safe single file).
    db.snapshot_to(&stage.join("folio.db"))?;

    // Copy every recording file actually referenced by a meeting.
    let summaries = db.list_meetings(None)?;
    let recordings_dir = stage.join("recordings");
    std::fs::create_dir_all(&recordings_dir)?;
    let mut recording_count = 0usize;
    for summary in &summaries {
        let meeting = db.get_meeting(&summary.id)?;
        if let Some(audio_path) = meeting.audio_path.as_deref() {
            let src = Path::new(audio_path);
            if src.is_file() {
                if let Some(file_name) = src.file_name() {
                    std::fs::copy(src, recordings_dir.join(file_name))?;
                    recording_count += 1;
                }
            }
        }
    }

    // Redacted settings: AppSettings carries only `*_has_api_key` booleans;
    // key material itself lives in the OS keychain and is never exported.
    let settings = db.get_settings()?;
    let settings_file = File::create(stage.join("settings.json"))?;
    serde_json::to_writer_pretty(settings_file, &settings)?;

    let manifest = BackupManifest {
        app_version: app_version.to_string(),
        schema_version: SCHEMA_VERSION,
        created_at: chrono::Utc::now().to_rfc3339(),
        meeting_count: summaries.len(),
        recording_count,
        has_audio: recording_count > 0,
    };
    let manifest_file = File::create(stage.join("manifest.json"))?;
    serde_json::to_writer_pretty(manifest_file, &manifest)?;

    // Zip the staging directory to an exclusively created temp file beside the destination.
    let tmp_zip = unique_tmp_path(&validated_dest, ".zip");
    let zip_result = (|| -> AppResult<()> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_zip)?;
        let mut writer = zip::ZipWriter::new(file);
        zip_directory(stage, &mut writer)?;
        writer
            .finish()
            .map_err(|e| AppError::Io(io::Error::other(e.to_string())))?;
        Ok(())
    })();
    if let Err(error) = zip_result {
        let _ = std::fs::remove_file(&tmp_zip);
        return Err(error);
    }

    // Encrypt (streaming) or plain-move the archive into place.
    let move_result = (|| -> AppResult<()> {
        match passphrase {
            Some(passphrase) => {
                let tmp_enc = unique_tmp_path(&validated_dest, ".enc");
                let enc_result = encrypt_file(&tmp_zip, &tmp_enc, passphrase);
                let _ = std::fs::remove_file(&tmp_zip);
                if let Err(err) = enc_result {
                    let _ = std::fs::remove_file(&tmp_enc);
                    return Err(err);
                }
                replace_file(&tmp_enc, &validated_dest)
            }
            None => replace_file(&tmp_zip, &validated_dest),
        }
    })();
    move_result?;

    let mut patch = std::collections::HashMap::new();
    patch.insert(
        "backup_last_at".to_string(),
        chrono::Utc::now().to_rfc3339(),
    );
    let _ = db.update_settings(patch);

    Ok(manifest)
}

fn replace_file(src: &Path, dest: &Path) -> AppResult<()> {
    ensure_safe_backup_target_entry(dest)?;
    #[cfg(windows)]
    if matches!(std::fs::symlink_metadata(dest), Ok(meta) if meta.file_type().is_file()) {
        std::fs::remove_file(dest)?;
    }
    if let Err(err) = std::fs::rename(src, dest) {
        let _ = std::fs::remove_file(src);
        return Err(err.into());
    }
    Ok(())
}

fn zip_directory<W: Write + Seek>(root: &Path, writer: &mut zip::ZipWriter<W>) -> AppResult<()> {
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    let mut files: Vec<PathBuf> = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    for file in files {
        let relative = file.strip_prefix(root).unwrap_or(&file);
        let name = relative.to_string_lossy().replace('\\', "/");
        writer
            .start_file(&name, options)
            .map_err(|e| AppError::Io(io::Error::other(e.to_string())))?;
        let mut source = File::open(&file)?;
        io::copy(&mut source, writer)?;
    }
    Ok(())
}

fn derive_key(passphrase: &str, salt: &[u8]) -> AppResult<[u8; 32]> {
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default());
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|_| invalid_state("Failed to derive encryption key from passphrase."))?;
    Ok(key)
}

fn random_bytes<const N: usize>() -> AppResult<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf)
        .map_err(|_| invalid_state("Failed to generate randomness for backup encryption."))?;
    Ok(buf)
}

fn chunk_aad(index: u64, last: bool) -> [u8; 9] {
    let mut aad = [0u8; 9];
    aad[..8].copy_from_slice(&index.to_be_bytes());
    aad[8] = u8::from(last);
    aad
}

fn encrypt_file(src: &Path, dest: &Path, passphrase: &str) -> AppResult<()> {
    let salt = random_bytes::<SALT_LEN>()?;
    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());

    let mut input = File::open(src)?;
    let mut out = OpenOptions::new().write(true).create_new(true).open(dest)?;
    out.write_all(ENC_MAGIC)?;
    out.write_all(&salt)?;

    let mut index: u64 = 0;
    let mut pending: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    loop {
        let mut filled = pending.len();
        buf[..filled].copy_from_slice(&pending);
        while filled < CHUNK_SIZE {
            let read = input.read(&mut buf[filled..CHUNK_SIZE])?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        let mut extra = [0u8; 1];
        let extra_read = input.read(&mut extra)?;
        let last = extra_read == 0;

        let nonce_bytes = random_bytes::<NONCE_LEN>()?;
        let nonce = chacha20poly1305::XNonce::try_from(&nonce_bytes[..])
            .map_err(|_| invalid_state("Backup encryption failed."))?;
        let aad = chunk_aad(index, last);
        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: &buf[..filled],
                    aad: &aad,
                },
            )
            .map_err(|_| invalid_state("Backup encryption failed."))?;

        out.write_all(&index.to_le_bytes())?;
        out.write_all(&nonce_bytes)?;
        out.write_all(&(ciphertext.len() as u32).to_le_bytes())?;
        out.write_all(&[u8::from(last)])?;
        out.write_all(&ciphertext)?;

        index += 1;
        if last {
            break;
        }
        pending = vec![extra[0]];
    }
    Ok(())
}

fn decrypt_file(src: &Path, dest: &Path, passphrase: &str) -> AppResult<()> {
    let mut input = File::open(src)?;
    let mut magic = vec![0u8; ENC_MAGIC.len()];
    input.read_exact(&mut magic)?;
    if magic != ENC_MAGIC {
        return Err(invalid_state("Not an encrypted Folio backup."));
    }
    let mut salt = [0u8; SALT_LEN];
    input.read_exact(&mut salt)?;
    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new((&key).into());

    let mut out = File::create(dest)?;
    let mut index: u64 = 0;
    loop {
        let mut header = [0u8; CHUNK_HEADER_LEN];
        input
            .read_exact(&mut header)
            .map_err(|_| invalid_state("Backup is truncated or corrupted."))?;
        let stored_index = u64::from_le_bytes(header[..8].try_into().unwrap());
        let nonce = chacha20poly1305::XNonce::try_from(&header[8..8 + NONCE_LEN])
            .map_err(|_| invalid_state("Backup is truncated or corrupted."))?;
        let ct_len =
            u32::from_le_bytes(header[8 + NONCE_LEN..8 + NONCE_LEN + 4].try_into().unwrap())
                as usize;
        let last = header[8 + NONCE_LEN + 4] != 0;
        if stored_index != index {
            return Err(invalid_state(
                "Backup is truncated or corrupted (chunk order).",
            ));
        }
        let mut ciphertext = vec![0u8; ct_len];
        input
            .read_exact(&mut ciphertext)
            .map_err(|_| invalid_state("Backup is truncated or corrupted."))?;
        let aad = chunk_aad(index, last);
        let plaintext = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| invalid_state("Incorrect passphrase or corrupted backup."))?;
        out.write_all(&plaintext)?;

        index += 1;
        if last {
            break;
        }
    }
    // Nothing may follow the final chunk.
    let mut trailing = [0u8; 1];
    if input.read(&mut trailing)? != 0 {
        return Err(invalid_state(
            "Backup is truncated or corrupted (trailing data).",
        ));
    }
    Ok(())
}

fn is_encrypted(path: &Path) -> AppResult<bool> {
    let mut file = File::open(path)?;
    let mut magic = vec![0u8; ENC_MAGIC.len()];
    let read = file.read(&mut magic)?;
    Ok(read == ENC_MAGIC.len() && magic == ENC_MAGIC)
}

/// Returns a plain zip file path for `path`, decrypting into `work_dir`
/// first when the backup is passphrase-encrypted.
fn materialize_zip(path: &Path, passphrase: Option<&str>, work_dir: &Path) -> AppResult<PathBuf> {
    if !is_encrypted(path)? {
        return Ok(path.to_path_buf());
    }
    let Some(passphrase) = passphrase.filter(|p| !p.is_empty()) else {
        return Err(invalid_state(
            "This backup is encrypted; a passphrase is required.",
        ));
    };
    let decrypted = work_dir.join("decrypted.zip");
    decrypt_file(path, &decrypted, passphrase)?;
    Ok(decrypted)
}

fn read_manifest(zip_path: &Path) -> AppResult<BackupManifest> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|_| invalid_state("Not a readable Folio backup archive."))?;
    let mut entry = archive
        .by_name("manifest.json")
        .map_err(|_| invalid_state("Backup archive is missing manifest.json."))?;
    let mut raw = String::new();
    entry.read_to_string(&mut raw)?;
    let manifest: BackupManifest =
        serde_json::from_str(&raw).map_err(|_| invalid_state("Backup manifest is corrupted."))?;
    Ok(manifest)
}

/// Reads only the manifest, decrypting with `passphrase` when required.
pub fn inspect_backup(path: &Path, passphrase: Option<&str>) -> AppResult<BackupManifest> {
    let validated = validate_backup_read_path(path)?;
    let work = StagingDir::new(
        validated.parent().unwrap_or_else(|| Path::new(".")),
        ".backup-inspect",
    )?;
    let zip_path = materialize_zip(&validated, passphrase, work.path())?;
    let manifest = read_manifest(&zip_path)?;
    if manifest.schema_version > SCHEMA_VERSION {
        return Err(invalid_state(format!(
            "Backup schema v{} is newer than this app supports (v{}).",
            manifest.schema_version, SCHEMA_VERSION
        )));
    }
    Ok(manifest)
}

fn extract_backup(zip_path: &Path, dest_dir: &Path) -> AppResult<()> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|_| invalid_state("Not a readable Folio backup archive."))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| invalid_state("Backup archive is corrupted."))?;
        let Some(enclosed) = entry.enclosed_name() else {
            return Err(invalid_state("Backup archive contains an unsafe path."));
        };
        let components: Vec<String> = enclosed
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let allowed = match components.as_slice() {
            [single]
                if matches!(
                    single.as_str(),
                    "manifest.json" | "folio.db" | "settings.json"
                ) =>
            {
                true
            }
            [first, _second] if first == "recordings" => true,
            _ => false,
        };
        if !allowed {
            return Err(invalid_state(format!(
                "Backup archive contains an unexpected entry: {}",
                enclosed.display()
            )));
        }
        let target = dest_dir.join(&enclosed);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

fn apply_settings_backup(db: &Database, staging_dir: &Path) -> AppResult<()> {
    let settings_path = staging_dir.join("settings.json");
    if !settings_path.is_file() {
        return Ok(());
    }
    let raw = std::fs::read_to_string(&settings_path)?;
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Ok(());
    };
    let mut patch = std::collections::HashMap::new();
    for (key, value) in map {
        // `*_has_api_key` flags describe keychain state on the source
        // machine; they must never overwrite this machine's real state.
        if key.ends_with("HasApiKey") {
            continue;
        }
        let text = match value {
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) => s,
            _ => continue,
        };
        patch.insert(key, text);
    }
    db.update_settings(patch)?;
    Ok(())
}

fn move_if_exists(src: &Path, dest: &Path) -> AppResult<bool> {
    if !src.exists() {
        return Ok(false);
    }
    if dest.exists() {
        if dest.is_dir() {
            std::fs::remove_dir_all(dest)?;
        } else {
            std::fs::remove_file(dest)?;
        }
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(src, dest)?;
    Ok(true)
}

fn db_sidecar_paths(db_path: &Path) -> [PathBuf; 3] {
    [
        db_path.to_path_buf(),
        db_path.with_extension("db-wal"),
        db_path.with_extension("db-shm"),
    ]
}

/// Restores a backup over the current library. The previous database and
/// recordings are moved aside to `pre-restore-<timestamp>/` first; any
/// failure during the swap rolls them back. Refused while recording or
/// while any meeting is transcribing.
pub fn restore_backup(
    db: &Database,
    app_data_dir: &Path,
    src: &Path,
    passphrase: Option<&str>,
    is_recording: bool,
) -> AppResult<RestoreReport> {
    if is_recording {
        return Err(invalid_state(
            "Cannot restore a backup while recording. Stop the recording first.",
        ));
    }
    if db.has_transcribing_meetings()? {
        return Err(invalid_state(
            "Cannot restore a backup while a meeting is transcribing.",
        ));
    }
    let validated_src = validate_backup_read_path(src)?;

    let staging = StagingDir::new(app_data_dir, ".restore")?;
    let stage = staging.path();
    let zip_path = materialize_zip(&validated_src, passphrase, stage)?;
    let manifest = read_manifest(&zip_path)?;
    if manifest.schema_version > SCHEMA_VERSION {
        return Err(invalid_state(format!(
            "Backup schema v{} is newer than this app supports (v{}).",
            manifest.schema_version, SCHEMA_VERSION
        )));
    }
    extract_backup(&zip_path, stage)?;
    let staged_db = stage.join("folio.db");
    if !staged_db.is_file() {
        return Err(invalid_state("Backup archive is missing folio.db."));
    }

    let bundled_recordings: std::collections::HashSet<String> = {
        let mut names = std::collections::HashSet::new();
        let recordings = stage.join("recordings");
        if recordings.is_dir() {
            for entry in std::fs::read_dir(&recordings)? {
                names.insert(entry?.file_name().to_string_lossy().into_owned());
            }
        }
        names
    };

    let timestamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let pre_restore_dir = app_data_dir.join(format!("pre-restore-{timestamp}"));
    std::fs::create_dir_all(&pre_restore_dir)?;
    let db_path = app_data_dir.join("folio.db");
    let recordings_dir = app_data_dir.join("recordings");

    // Release the live file handle before swapping files underneath it.
    db.detach_file();

    let swap_result = (|| -> AppResult<()> {
        for sidecar in db_sidecar_paths(&db_path) {
            if let Some(name) = sidecar.file_name() {
                move_if_exists(&sidecar, &pre_restore_dir.join(name))?;
            }
        }
        if recordings_dir.exists() {
            std::fs::rename(&recordings_dir, pre_restore_dir.join("recordings"))?;
        }
        std::fs::rename(&staged_db, &db_path)?;
        let staged_recordings = stage.join("recordings");
        if staged_recordings.exists() {
            std::fs::rename(&staged_recordings, &recordings_dir)?;
        } else {
            std::fs::create_dir_all(&recordings_dir)?;
        }

        db.reattach_file(&db_path)?;

        // Point every meeting at the restored recordings directory (or
        // clear the path when its file was not part of the backup).
        let summaries = db.list_meetings(None)?;
        let mut updates: Vec<(String, Option<String>)> = Vec::new();
        for summary in &summaries {
            let file_name = format!("{}.wav", summary.id);
            let target = if bundled_recordings.contains(&file_name) {
                Some(
                    recordings_dir
                        .join(&file_name)
                        .to_string_lossy()
                        .into_owned(),
                )
            } else {
                None
            };
            updates.push((summary.id.clone(), target));
        }
        db.set_audio_paths(&updates)?;
        apply_settings_backup(db, stage)?;
        Ok(())
    })();

    if let Err(error) = swap_result {
        // Roll back to the pre-restore library, best effort.
        db.detach_file();
        for sidecar in db_sidecar_paths(&db_path) {
            let _ = std::fs::remove_file(&sidecar);
        }
        for sidecar in db_sidecar_paths(&pre_restore_dir.join("folio.db")) {
            if let Some(name) = sidecar.file_name() {
                let _ = move_if_exists(&sidecar, &db_path.with_file_name(name));
            }
        }
        let _ = std::fs::remove_dir_all(&recordings_dir);
        let _ = move_if_exists(&pre_restore_dir.join("recordings"), &recordings_dir);
        let _ = db.reattach_file(&db_path);
        return Err(error);
    }

    Ok(RestoreReport {
        manifest,
        pre_restore_path: pre_restore_dir.to_string_lossy().into_owned(),
    })
}

/// Creates a scheduled backup when the configured interval has elapsed
/// since the last one. Returns whether a backup was created.
pub fn run_auto_backup_if_due(
    db: &Database,
    app_data_dir: &Path,
    app_version: &str,
    is_recording: bool,
) -> AppResult<bool> {
    let settings = db.get_settings()?;
    if settings.backup_folder.trim().is_empty() || settings.backup_interval == "manual" {
        return Ok(false);
    }
    let interval = match settings.backup_interval.as_str() {
        "daily" => chrono::Duration::hours(24),
        "weekly" => chrono::Duration::days(7),
        _ => return Ok(false),
    };
    let due = match chrono::DateTime::parse_from_rfc3339(&settings.backup_last_at) {
        Ok(last) => chrono::Utc::now() - last.with_timezone(&chrono::Utc) >= interval,
        Err(_) => true,
    };
    if !due || is_recording {
        return Ok(false);
    }
    let validated_dir =
        crate::security::validate_directory_setting(&settings.backup_folder, "backup_folder")?;
    let folder = PathBuf::from(&validated_dir);
    std::fs::create_dir_all(&folder)?;
    let canonical_folder = std::fs::canonicalize(&folder)?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let dest = canonical_folder.join(format!("folio-auto-backup-{stamp}.folio-backup"));
    create_backup(db, app_data_dir, &dest, None, app_version, false)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn temp_app_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_library(dir: &Path, title: &str, theme: &str) -> (Database, String) {
        let db = Database::open(&dir.join("folio.db")).unwrap();
        let meeting = db
            .create_meeting(Some(title.into()), "live", false, None, None, None)
            .unwrap();
        let recordings = dir.join("recordings");
        std::fs::create_dir_all(&recordings).unwrap();
        let wav = recordings.join(format!("{}.wav", meeting.id));
        std::fs::write(&wav, b"RIFF-fake-wav-bytes").unwrap();
        db.set_audio_paths(&[(meeting.id.clone(), Some(wav.to_string_lossy().into_owned()))])
            .unwrap();
        let mut patch = HashMap::new();
        patch.insert("theme".to_string(), theme.to_string());
        db.update_settings(patch).unwrap();
        (db, meeting.id)
    }

    #[test]
    fn round_trip_restores_meetings_audio_and_settings() {
        let src_dir = temp_app_dir("folio_test_backup_src");
        let (db_src, meeting_id) = make_library(&src_dir, "Round Trip Sync", "dark");
        let dest = src_dir.join("library.folio-backup");
        let manifest = create_backup(&db_src, &src_dir, &dest, None, "0.1.0", false).unwrap();
        assert_eq!(manifest.meeting_count, 1);
        assert_eq!(manifest.recording_count, 1);
        assert!(manifest.has_audio);

        let inspected = inspect_backup(&dest, None).unwrap();
        assert_eq!(inspected.meeting_count, 1);
        assert_eq!(inspected.schema_version, SCHEMA_VERSION);

        let dst_dir = temp_app_dir("folio_test_backup_dst");
        let (db_dst, _other_id) = make_library(&dst_dir, "To Be Replaced", "light");
        let report = restore_backup(&db_dst, &dst_dir, &dest, None, false).unwrap();
        assert_eq!(report.manifest.meeting_count, 1);
        assert!(Path::new(&report.pre_restore_path)
            .join("folio.db")
            .is_file());

        let meetings = db_dst.list_meetings(None).unwrap();
        assert_eq!(meetings.len(), 1);
        assert_eq!(meetings[0].title, "Round Trip Sync");
        let restored = db_dst.get_meeting(&meeting_id).unwrap();
        let expected_audio = dst_dir.join("recordings").join(format!("{meeting_id}.wav"));
        assert_eq!(
            restored.audio_path.as_deref(),
            Some(expected_audio.to_string_lossy().as_ref())
        );
        assert!(expected_audio.is_file());
        assert_eq!(db_dst.get_settings().unwrap().theme, "dark");
        assert_eq!(db_dst.get_settings().unwrap().backup_last_at, "");

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn encrypted_backup_requires_correct_passphrase() {
        let src_dir = temp_app_dir("folio_test_backup_enc_src");
        let (db_src, _id) = make_library(&src_dir, "Secret Sync", "system");
        let dest = src_dir.join("library.folio-backup.enc");
        create_backup(
            &db_src,
            &src_dir,
            &dest,
            Some("correct horse battery"),
            "0.1.0",
            false,
        )
        .unwrap();

        let raw = std::fs::read(&dest).unwrap();
        assert!(
            raw.starts_with(ENC_MAGIC),
            "backup must be encrypted, not a plain zip"
        );

        let no_pass = inspect_backup(&dest, None).unwrap_err();
        assert!(no_pass.to_string().to_lowercase().contains("passphrase"));
        let wrong = inspect_backup(&dest, Some("wrong passphrase")).unwrap_err();
        assert!(wrong.to_string().to_lowercase().contains("passphrase"));
        assert_eq!(
            inspect_backup(&dest, Some("correct horse battery"))
                .unwrap()
                .meeting_count,
            1
        );

        let dst_dir = temp_app_dir("folio_test_backup_enc_dst");
        let (db_dst, _keep_id) = make_library(&dst_dir, "Keep Me", "light");
        let wrong_restore = restore_backup(&db_dst, &dst_dir, &dest, Some("nope"), false);
        assert!(wrong_restore.is_err());
        assert_eq!(db_dst.list_meetings(None).unwrap().len(), 1);
        assert_eq!(db_dst.list_meetings(None).unwrap()[0].title, "Keep Me");

        restore_backup(
            &db_dst,
            &dst_dir,
            &dest,
            Some("correct horse battery"),
            false,
        )
        .unwrap();
        assert_eq!(db_dst.list_meetings(None).unwrap()[0].title, "Secret Sync");

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn create_is_refused_while_recording() {
        let dir = temp_app_dir("folio_test_backup_recording");
        let (db, _id) = make_library(&dir, "Live Sync", "system");
        let dest = dir.join("should-not-exist.folio-backup");
        let err = create_backup(&db, &dir, &dest, None, "0.1.0", true).unwrap_err();
        assert!(err.to_string().contains("recording"));
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_refuses_newer_schema_and_leaves_library_intact() {
        let src_dir = temp_app_dir("folio_test_backup_newer_src");
        let (db_src, _id) = make_library(&src_dir, "Future Sync", "system");
        let staging = src_dir.join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        db_src.snapshot_to(&staging.join("folio.db")).unwrap();
        let manifest = serde_json::json!({
            "appVersion": "99.0.0",
            "schemaVersion": SCHEMA_VERSION + 99,
            "createdAt": "2026-01-01T00:00:00Z",
            "meetingCount": 1,
            "recordingCount": 0,
            "hasAudio": false,
        });
        std::fs::write(
            staging.join("manifest.json"),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();
        let dest = src_dir.join("future.folio-backup");
        {
            let file = File::create(&dest).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            zip_directory(&staging, &mut writer).unwrap();
            writer.finish().unwrap();
        }

        let dst_dir = temp_app_dir("folio_test_backup_newer_dst");
        let (db_dst, _keep_id) = make_library(&dst_dir, "Keep Me Too", "light");
        let err = restore_backup(&db_dst, &dst_dir, &dest, None, false).unwrap_err();
        assert!(err.to_string().contains("newer"));
        assert_eq!(db_dst.list_meetings(None).unwrap().len(), 1);
        assert_eq!(db_dst.list_meetings(None).unwrap()[0].title, "Keep Me Too");

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn rejects_bad_extensions_traversal_and_symlinks() {
        let dir = temp_app_dir("folio_test_backup_sec");
        let (db, _id) = make_library(&dir, "Backup Security", "system");

        let bad_ext = dir.join("evil.sh");
        assert!(create_backup(&db, &dir, &bad_ext, None, "0.1.0", false).is_err());
        assert!(!bad_ext.exists());

        let traversal = dir.join("sub").join("..").join("escape.folio-backup");
        assert!(create_backup(&db, &dir, &traversal, None, "0.1.0", false).is_err());
        assert!(inspect_backup(&traversal, None).is_err());

        let bad_read = dir.join("notes.txt");
        std::fs::write(&bad_read, b"not a backup").unwrap();
        assert!(inspect_backup(&bad_read, None).is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let victim = dir.join("victim.txt");
            std::fs::write(&victim, "untouched").unwrap();
            let write_link = dir.join("link.folio-backup");
            symlink(&victim, &write_link).unwrap();
            assert!(create_backup(&db, &dir, &write_link, None, "0.1.0", false).is_err());
            assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");

            assert!(inspect_backup(&write_link, None).is_err());
            assert!(restore_backup(&db, &dir, &write_link, None, false).is_err());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
