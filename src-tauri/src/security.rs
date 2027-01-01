use crate::error::{AppError, AppResult};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use url::Url;

#[cfg(not(test))]
const KEYRING_SERVICE: &str = "folio-meeting-notes";

#[derive(Debug, Clone)]
enum CachedKey {
    Value(Option<String>),
    #[cfg_attr(test, allow(dead_code))]
    KeychainError(String),
}

fn api_key_cache() -> &'static Mutex<HashMap<String, CachedKey>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedKey>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Trims whitespace and strips an accidental leading `Bearer ` prefix from an API key.
pub fn normalize_api_key(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("bearer "))
    {
        trimmed[7..].trim()
    } else {
        trimmed
    }
}

pub fn set_api_key(slot: &str, value: &str) -> AppResult<()> {
    let normalized = normalize_api_key(value);
    #[cfg(not(test))]
    {
        let entry = keyring::Entry::new(KEYRING_SERVICE, slot)
            .map_err(|e| AppError::Keychain(e.to_string()))?;
        if normalized.is_empty() {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(e) => return Err(AppError::Keychain(e.to_string())),
            }
        } else {
            entry
                .set_password(normalized)
                .map_err(|e| AppError::Keychain(e.to_string()))?;
        }
    }

    let cached = if normalized.is_empty() {
        CachedKey::Value(None)
    } else {
        CachedKey::Value(Some(normalized.to_string()))
    };
    api_key_cache()
        .lock()
        .unwrap()
        .insert(slot.to_string(), cached);
    Ok(())
}

pub fn get_api_key(slot: &str) -> AppResult<Option<String>> {
    if let Some(cached) = api_key_cache().lock().unwrap().get(slot).cloned() {
        return match cached {
            CachedKey::Value(v) => Ok(v),
            CachedKey::KeychainError(msg) => Err(AppError::Keychain(msg)),
        };
    }

    #[cfg(test)]
    {
        Ok(None)
    }

    #[cfg(not(test))]
    {
        let entry = keyring::Entry::new(KEYRING_SERVICE, slot)
            .map_err(|e| AppError::Keychain(e.to_string()))?;
        let res = match entry.get_password() {
            Ok(val) => {
                let normalized = normalize_api_key(&val);
                if normalized.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(normalized.to_string()))
                }
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        };

        match res {
            Ok(val) => {
                api_key_cache()
                    .lock()
                    .unwrap()
                    .insert(slot.to_string(), CachedKey::Value(val.clone()));
                Ok(val)
            }
            Err(msg) => {
                api_key_cache()
                    .lock()
                    .unwrap()
                    .insert(slot.to_string(), CachedKey::KeychainError(msg.clone()));
                Err(AppError::Keychain(msg))
            }
        }
    }
}

pub fn has_api_key(slot: &str) -> bool {
    matches!(get_api_key(slot), Ok(Some(_)))
}

/// Enforces Strict Local-Only Mode by blocking all non-loopback network destinations.
pub fn enforce_network_policy(url_str: &str, strict_local_only: bool) -> AppResult<()> {
    let parsed = Url::parse(url_str)?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(AppError::LocalOnlyBlocked(format!(
            "Unsupported URL scheme '{scheme}'"
        )));
    }

    if !strict_local_only {
        return Ok(());
    }

    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let is_loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");

    if !is_loopback {
        return Err(AppError::LocalOnlyBlocked(format!(
            "Destination '{host}' is blocked because Strict Local-Only Mode is enabled. Only localhost, 127.0.0.1, or ::1 are permitted."
        )));
    }

    Ok(())
}

/// Validates a user-chosen readable input file before opening it:
/// rejects empty paths, parent traversal (`..`), disallowed extensions,
/// symlinks, non-regular files, empty files, and files exceeding `max_bytes`.
pub fn validate_readable_import_path(
    path: &Path,
    allowed_exts: &[&str],
    max_bytes: Option<u64>,
) -> AppResult<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(AppError::InvalidState(
            "Selected file path cannot be empty.".into(),
        ));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(AppError::InvalidState(
            "Selected file path cannot contain parent traversal ('..').".into(),
        ));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| !e.is_empty())
        .ok_or_else(|| {
            AppError::InvalidState("Selected file must have a supported extension.".into())
        })?;
    if !allowed_exts
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(&ext))
    {
        return Err(AppError::InvalidState(format!(
            "Unsupported file extension '.{ext}' (expected: {}).",
            allowed_exts.join(", ")
        )));
    }
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| AppError::NotFound("Selected file does not exist.".into()))?;
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        return Err(AppError::InvalidState(
            "Refusing to read from a symbolic link.".into(),
        ));
    }
    if !file_type.is_file() {
        return Err(AppError::InvalidState(
            "Selected path must be a regular file.".into(),
        ));
    }
    if meta.len() == 0 {
        return Err(AppError::InvalidState("Selected file is empty.".into()));
    }
    if let Some(limit) = max_bytes {
        if meta.len() > limit {
            return Err(AppError::InvalidState(format!(
                "Selected file exceeds maximum allowed size ({limit} bytes)."
            )));
        }
    }
    std::fs::canonicalize(path).map_err(Into::into)
}

fn is_macos_system_symlink(path: &Path) -> bool {
    cfg!(target_os = "macos") && matches!(path.to_str(), Some("/var" | "/tmp" | "/etc"))
}

/// Validates and normalizes a user-configured directory setting (`backup_folder`,
/// `obsidian_vault_path`). Rejects parent traversal (`..`), symlinks (except
/// macOS root aliases `/var`, `/tmp`, `/etc`), and existing non-directory paths.
pub fn validate_directory_setting(raw: &str, label: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let path = Path::new(trimmed);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(AppError::InvalidState(format!(
            "{label} cannot contain parent traversal ('..')."
        )));
    }

    for ancestor in path.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match std::fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                let ft = meta.file_type();
                if ft.is_symlink() && !is_macos_system_symlink(ancestor) {
                    return Err(AppError::InvalidState(format!(
                        "{label} cannot be or traverse a symbolic link."
                    )));
                }
                if !ft.is_dir() && !(ft.is_symlink() && is_macos_system_symlink(ancestor)) {
                    return Err(AppError::InvalidState(format!(
                        "{label} must be a directory path."
                    )));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        }
    }

    if path.exists() {
        Ok(std::fs::canonicalize(path)?.to_string_lossy().into_owned())
    } else {
        Ok(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_external_when_not_strict() {
        assert!(
            enforce_network_policy("https://api.openai.com/v1/chat/completions", false).is_ok()
        );
    }

    #[test]
    fn allows_loopback_hosts_when_strict() {
        assert!(enforce_network_policy("http://localhost:11434/v1/chat/completions", true).is_ok());
        assert!(enforce_network_policy("http://127.0.0.1:8080/v1/models", true).is_ok());
        assert!(enforce_network_policy("http://[::1]:1234/v1/models", true).is_ok());
    }

    #[test]
    fn blocks_external_hosts_when_strict() {
        let err = enforce_network_policy("https://api.openai.com/v1/audio/transcriptions", true)
            .unwrap_err();
        assert!(matches!(err, AppError::LocalOnlyBlocked(_)));
        assert!(enforce_network_policy("https://openrouter.ai/api/v1", true).is_err());
        assert!(enforce_network_policy("http://192.168.1.50:11434/v1", true).is_err());
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[test]
    fn compiled_keyring_backend_is_persistent() {
        assert!(matches!(
            keyring::default::default_credential_builder().persistence(),
            keyring::credential::CredentialPersistence::UntilDelete
        ));
    }

    #[test]
    fn api_key_roundtrip_normalizes_and_clears() {
        let slot = "test_llm_api_key_roundtrip";
        assert_eq!(get_api_key(slot).unwrap(), None);
        assert!(!has_api_key(slot));

        set_api_key(slot, "  Bearer sk-test-123  ").unwrap();
        assert_eq!(get_api_key(slot).unwrap().as_deref(), Some("sk-test-123"));
        assert!(has_api_key(slot));

        set_api_key(slot, "sk-updated-456").unwrap();
        assert_eq!(
            get_api_key(slot).unwrap().as_deref(),
            Some("sk-updated-456")
        );

        set_api_key(slot, "   ").unwrap();
        assert_eq!(get_api_key(slot).unwrap(), None);
        assert!(!has_api_key(slot));
    }

    #[test]
    fn validates_import_paths_and_directory_settings() {
        let dir =
            std::env::temp_dir().join(format!("folio-security-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let ics = dir.join("events.ICS");
        std::fs::write(&ics, "BEGIN:VCALENDAR\nEND:VCALENDAR\n").unwrap();
        let ok = validate_readable_import_path(&ics, &["ics"], Some(1024)).unwrap();
        assert!(ok.is_file());

        // Size limit exceeded
        assert!(validate_readable_import_path(&ics, &["ics"], Some(5)).is_err());
        // Disallowed extension
        let txt = dir.join("notes.txt");
        std::fs::write(&txt, "hi").unwrap();
        assert!(validate_readable_import_path(&txt, &["ics"], None).is_err());
        // Traversal rejected
        assert!(validate_readable_import_path(
            &dir.join("sub").join("..").join("events.ICS"),
            &["ics"],
            None
        )
        .is_err());
        // Empty file rejected
        let empty = dir.join("empty.ics");
        std::fs::write(&empty, b"").unwrap();
        assert!(validate_readable_import_path(&empty, &["ics"], None).is_err());

        // Directory validation
        assert_eq!(validate_directory_setting("   ", "vault").unwrap(), "");
        assert!(validate_directory_setting(&dir.to_string_lossy(), "vault").is_ok());
        assert!(validate_directory_setting(&txt.to_string_lossy(), "vault").is_err());
        assert!(
            validate_directory_setting(&dir.join("sub").join("..").to_string_lossy(), "vault")
                .is_err()
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let file_link = dir.join("link.ics");
            symlink(&ics, &file_link).unwrap();
            assert!(validate_readable_import_path(&file_link, &["ics"], None).is_err());

            let real_sub = dir.join("real_sub");
            std::fs::create_dir_all(&real_sub).unwrap();
            let dir_link = dir.join("dir_link");
            symlink(&real_sub, &dir_link).unwrap();
            assert!(validate_directory_setting(&dir_link.to_string_lossy(), "vault").is_err());
            assert!(validate_directory_setting(
                &dir_link.join("nested").to_string_lossy(),
                "vault"
            )
            .is_err());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
