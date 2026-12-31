use crate::error::{AppError, AppResult};
use std::collections::HashMap;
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
}
