use crate::error::{AppError, AppResult};
use url::Url;

const KEYRING_SERVICE: &str = "folio-meeting-notes";

pub fn set_api_key(slot: &str, value: &str) -> AppResult<()> {
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, slot).map_err(|e| AppError::Keychain(e.to_string()))?;
    if value.trim().is_empty() {
        let _ = entry.delete_credential();
        return Ok(());
    }
    entry
        .set_password(value.trim())
        .map_err(|e| AppError::Keychain(e.to_string()))
}

pub fn get_api_key(slot: &str) -> AppResult<Option<String>> {
    let entry =
        keyring::Entry::new(KEYRING_SERVICE, slot).map_err(|e| AppError::Keychain(e.to_string()))?;
    match entry.get_password() {
        Ok(val) if !val.trim().is_empty() => Ok(Some(val)),
        Ok(_) => Ok(None),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AppError::Keychain(e.to_string())),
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
        assert!(enforce_network_policy("https://api.openai.com/v1/chat/completions", false).is_ok());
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
}
