//! Google & Microsoft Calendar OAuth 2.0 Authorization Code + PKCE sync (W3-10).
//!
//! Tokens live exclusively in the OS keychain (`security.rs`), never in SQLite or logs.
//! Every outbound HTTP/HTTPS call honors `security::enforce_network_policy`.

use crate::commands::system::open_external_url_impl;
use crate::db::{CalendarEventInput, Database};
use crate::error::{AppError, AppResult};
use crate::security::{enforce_network_policy, get_api_key, set_api_key};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::Duration;
use tauri::Url;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

pub const GOOGLE_TOKENS_SLOT: &str = "calendar_google_tokens";
pub const GOOGLE_SECRET_SLOT: &str = "calendar_google_client_secret";
pub const MS_TOKENS_SLOT: &str = "calendar_ms_tokens";

const SYNC_PAST_DAYS: i64 = 30;
const SYNC_FUTURE_DAYS: i64 = 180;
const MAX_PAGES: usize = 10;
const OAUTH_TIMEOUT_SECS: u64 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthProvider {
    Google,
    Microsoft,
}

impl OAuthProvider {
    pub fn parse(raw: &str) -> AppResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "google" => Ok(Self::Google),
            "microsoft" | "ms" | "outlook" => Ok(Self::Microsoft),
            other => Err(AppError::InvalidState(format!(
                "Unsupported calendar OAuth provider '{other}'."
            ))),
        }
    }

    pub fn source_name(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
        }
    }

    pub fn token_slot(self) -> &'static str {
        match self {
            Self::Google => GOOGLE_TOKENS_SLOT,
            Self::Microsoft => MS_TOKENS_SLOT,
        }
    }

    pub fn account_setting_key(self) -> &'static str {
        match self {
            Self::Google => "calendar_google_account",
            Self::Microsoft => "calendar_ms_account",
        }
    }

    pub fn client_id_setting_key(self) -> &'static str {
        match self {
            Self::Google => "calendar_google_client_id",
            Self::Microsoft => "calendar_ms_client_id",
        }
    }

    pub fn token_url(self) -> &'static str {
        match self {
            Self::Google => "https://oauth2.googleapis.com/token",
            Self::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        }
    }

    pub fn authorize_endpoint(self) -> &'static str {
        match self {
            Self::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            Self::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        }
    }

    pub fn scopes(self) -> &'static str {
        match self {
            Self::Google => "https://www.googleapis.com/auth/calendar.readonly openid email",
            Self::Microsoft => "offline_access Calendars.Read User.Read",
        }
    }

    pub fn compile_time_client_id(self) -> Option<&'static str> {
        match self {
            Self::Google => option_env!("FOLIO_GOOGLE_CLIENT_ID").filter(|s| !s.trim().is_empty()),
            Self::Microsoft => option_env!("FOLIO_MS_CLIENT_ID").filter(|s| !s.trim().is_empty()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OAuthTokenBundle {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: i64,
    scope: Option<String>,
    account_email: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthConnectResult {
    pub provider: String,
    pub account: Option<String>,
    pub synced_events: usize,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    scope: Option<String>,
}

pub fn compute_pkce_s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn generate_pkce_pair() -> AppResult<(String, String)> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| AppError::InvalidState(format!("OS randomness failed: {e}")))?;
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = compute_pkce_s256_challenge(&verifier);
    Ok((verifier, challenge))
}

pub fn generate_state_nonce() -> AppResult<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes)
        .map_err(|e| AppError::InvalidState(format!("OS randomness failed: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn build_authorize_url(
    provider: OAuthProvider,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> AppResult<String> {
    let mut url = Url::parse(provider.authorize_endpoint())?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", client_id.trim());
        q.append_pair("redirect_uri", redirect_uri);
        q.append_pair("response_type", "code");
        q.append_pair("scope", provider.scopes());
        q.append_pair("state", state);
        q.append_pair("code_challenge", code_challenge);
        q.append_pair("code_challenge_method", "S256");
        match provider {
            OAuthProvider::Google => {
                q.append_pair("access_type", "offline");
                q.append_pair("prompt", "consent");
            }
            OAuthProvider::Microsoft => {
                q.append_pair("response_mode", "query");
            }
        }
    }
    Ok(url.to_string())
}

/// Parses an HTTP request line received on the loopback OAuth listener.
/// Returns `Ok(None)` for unrelated paths (e.g. `/favicon.ico`) so the listener
/// keeps waiting, `Ok(Some(code))` on valid callback, or `Err(msg)` on mismatch/error.
pub fn parse_oauth_callback_request(
    request_line: &str,
    expected_state: &str,
) -> Result<Option<String>, String> {
    let mut parts = request_line.split_whitespace();
    let _method = parts
        .next()
        .ok_or_else(|| "Malformed HTTP request".to_string())?;
    let target = parts
        .next()
        .ok_or_else(|| "Missing request target".to_string())?;
    let parsed = Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| "Invalid callback URL".to_string())?;
    if parsed.path() != "/oauth/callback" {
        return Ok(None);
    }

    let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
    if let Some(err) = params.get("error") {
        let desc = params
            .get("error_description")
            .map(String::as_str)
            .unwrap_or(err.as_str());
        return Err(format!("Authorization declined: {desc}"));
    }
    let state = params
        .get("state")
        .ok_or_else(|| "OAuth callback missing state parameter.".to_string())?;
    if state != expected_state {
        return Err("OAuth state mismatch; possible CSRF attempt.".to_string());
    }
    let code = params
        .get("code")
        .filter(|c| !c.trim().is_empty())
        .ok_or_else(|| "OAuth callback missing authorization code.".to_string())?;
    Ok(Some(code.clone()))
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

async fn write_html_response(stream: &mut tokio::net::TcpStream, status: &str, body_text: &str) {
    let safe = escape_html(body_text);
    let html = format!(
        "<!doctype html><html><head><meta charset='utf-8'><title>Folio Calendar</title>\
         <style>body{{font-family:system-ui,sans-serif;background:#FAF9F6;color:#1C2120;\
         display:flex;align-items:center;justify-content:center;min-height:90vh;margin:0}}\
         .card{{max-width:420px;padding:28px;border:1px solid #E3E0D8;border-radius:14px;background:#fff}}\
         h1{{font-size:19px;margin:0 0 8px;color:#1F5E4B}}p{{font-size:14px;line-height:1.5;margin:0}}</style>\
         </head><body><div class='card'><h1>Folio Calendar Sync</h1><p>{safe}</p></div></body></html>"
    );
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
}

async fn await_oauth_callback(listener: TcpListener, expected_state: &str) -> AppResult<String> {
    tokio::time::timeout(Duration::from_secs(OAUTH_TIMEOUT_SECS), async {
        loop {
            let (mut stream, _) = listener.accept().await?;
            let mut reader = BufReader::new(&mut stream);
            let mut request_line = String::new();
            let read_bytes = reader.read_line(&mut request_line).await?;
            if read_bytes == 0 {
                continue;
            }
            match parse_oauth_callback_request(&request_line, expected_state) {
                Ok(None) => {
                    write_html_response(&mut stream, "404 Not Found", "Not found.").await;
                }
                Ok(Some(code)) => {
                    write_html_response(
                        &mut stream,
                        "200 OK",
                        "Calendar connected. You can close this browser tab and return to Folio.",
                    )
                    .await;
                    return Ok(code);
                }
                Err(msg) => {
                    write_html_response(&mut stream, "400 Bad Request", &msg).await;
                    return Err(AppError::InvalidState(msg));
                }
            }
        }
    })
    .await
    .map_err(|_| AppError::InvalidState("Timed out waiting for browser authorization.".into()))?
}

fn load_token_bundle(provider: OAuthProvider) -> AppResult<Option<OAuthTokenBundle>> {
    let Some(raw) = get_api_key(provider.token_slot())? else {
        return Ok(None);
    };
    let parsed: OAuthTokenBundle = serde_json::from_str(&raw)
        .map_err(|_| AppError::InvalidState("Stored OAuth token data is invalid.".into()))?;
    Ok(Some(parsed))
}

fn save_token_bundle(provider: OAuthProvider, bundle: &OAuthTokenBundle) -> AppResult<()> {
    let json = serde_json::to_string(bundle)
        .map_err(|e| AppError::InvalidState(format!("Failed to serialize OAuth tokens: {e}")))?;
    set_api_key(provider.token_slot(), &json)
}

fn resolve_client_id(
    db: &Database,
    provider: OAuthProvider,
    override_id: Option<&str>,
) -> AppResult<String> {
    if let Some(val) = override_id.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(val.to_string());
    }
    let settings = db.get_settings()?;
    let configured = match provider {
        OAuthProvider::Google => settings.calendar_google_client_id,
        OAuthProvider::Microsoft => settings.calendar_ms_client_id,
    };
    if !configured.trim().is_empty() {
        return Ok(configured.trim().to_string());
    }
    if let Some(builtin) = provider.compile_time_client_id() {
        return Ok(builtin.to_string());
    }
    Err(AppError::InvalidState(format!(
        "Enter your {} OAuth Client ID before connecting.",
        match provider {
            OAuthProvider::Google => "Google",
            OAuthProvider::Microsoft => "Microsoft",
        }
    )))
}

async fn exchange_code_for_tokens(
    provider: OAuthProvider,
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    strict_local_only: bool,
) -> AppResult<OAuthTokenBundle> {
    let token_url = provider.token_url();
    enforce_network_policy(token_url, strict_local_only)?;

    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect_uri),
    ];
    let secret_owned;
    if provider == OAuthProvider::Google {
        if let Some(s) = client_secret.map(str::trim).filter(|s| !s.is_empty()) {
            secret_owned = s.to_string();
            form.push(("client_secret", &secret_owned));
        }
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;
    let resp = client.post(token_url).form(&form).send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(AppError::InvalidState(format!(
            "OAuth token exchange failed ({status}): {}",
            text.chars().take(240).collect::<String>()
        )));
    }
    let parsed: TokenEndpointResponse = resp.json().await?;
    let expires_at = Utc::now().timestamp() + parsed.expires_in.unwrap_or(3600).max(60);
    Ok(OAuthTokenBundle {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        expires_at,
        scope: parsed.scope,
        account_email: None,
    })
}

async fn fetch_account_email(
    provider: OAuthProvider,
    access_token: &str,
    strict_local_only: bool,
) -> Option<String> {
    let url = match provider {
        OAuthProvider::Google => "https://www.googleapis.com/oauth2/v3/userinfo",
        OAuthProvider::Microsoft => {
            "https://graph.microsoft.com/v1.0/me?$select=mail,userPrincipalName"
        }
    };
    enforce_network_policy(url, strict_local_only).ok()?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let resp = client
        .get(url)
        .bearer_auth(access_token)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    match provider {
        OAuthProvider::Google => json
            .get("email")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        OAuthProvider::Microsoft => json
            .get("mail")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| json.get("userPrincipalName").and_then(|v| v.as_str()))
            .map(str::to_string),
    }
}

async fn ensure_fresh_access_token(
    db: &Database,
    provider: OAuthProvider,
    strict_local_only: bool,
) -> AppResult<String> {
    let mut bundle = load_token_bundle(provider)?.ok_or_else(|| {
        AppError::InvalidState(format!(
            "{} Calendar is not connected.",
            provider.source_name()
        ))
    })?;
    if bundle.expires_at > Utc::now().timestamp() + 120 {
        return Ok(bundle.access_token);
    }
    let Some(refresh_token) = bundle.refresh_token.clone() else {
        return Err(AppError::InvalidState(
            "OAuth session expired. Please reconnect your calendar.".into(),
        ));
    };

    let client_id = resolve_client_id(db, provider, None)?;
    let token_url = provider.token_url();
    enforce_network_policy(token_url, strict_local_only)?;

    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("client_id", &client_id),
        ("refresh_token", &refresh_token),
    ];
    let secret_opt = if provider == OAuthProvider::Google {
        get_api_key(GOOGLE_SECRET_SLOT).ok().flatten()
    } else {
        None
    };
    if let Some(ref s) = secret_opt {
        form.push(("client_secret", s));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;
    let resp = client.post(token_url).form(&form).send().await?;
    if !resp.status().is_success() {
        return Err(AppError::InvalidState(format!(
            "Failed to refresh calendar token ({}). Please reconnect.",
            resp.status()
        )));
    }
    let parsed: TokenEndpointResponse = resp.json().await?;
    bundle.access_token = parsed.access_token;
    if parsed.refresh_token.is_some() {
        bundle.refresh_token = parsed.refresh_token;
    }
    bundle.expires_at = Utc::now().timestamp() + parsed.expires_in.unwrap_or(3600).max(60);
    if parsed.scope.is_some() {
        bundle.scope = parsed.scope;
    }
    save_token_bundle(provider, &bundle)?;
    Ok(bundle.access_token)
}

fn parse_rfc3339_or_date(dt: Option<&str>, date: Option<&str>) -> Option<String> {
    if let Some(raw) = dt.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
            return Some(parsed.with_timezone(&Utc).to_rfc3339());
        }
        // Microsoft Graph returns naive ISO timestamps when Prefer: outlook.timezone="UTC" is sent.
        let with_z = if raw.ends_with('Z') || raw.contains('+') {
            raw.to_string()
        } else {
            format!("{raw}Z")
        };
        if let Ok(parsed) = DateTime::parse_from_rfc3339(&with_z) {
            return Some(parsed.with_timezone(&Utc).to_rfc3339());
        }
    }
    if let Some(d_raw) = date.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(d) = NaiveDate::parse_from_str(d_raw, "%Y-%m-%d") {
            let utc = Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0)?);
            return Some(utc.to_rfc3339());
        }
    }
    None
}

/// Maps a Google Calendar API v3 `events.list` JSON payload into
/// `(active_events, cancelled_external_ids, next_page_token)`.
pub fn parse_google_events_json(
    body: &str,
) -> AppResult<(Vec<CalendarEventInput>, Vec<String>, Option<String>)> {
    let root: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| AppError::InvalidState(format!("Invalid Google Calendar JSON: {e}")))?;
    let next_token = root
        .get("nextPageToken")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let mut events = Vec::new();
    let mut cancelled = Vec::new();

    if let Some(items) = root.get("items").and_then(|v| v.as_array()) {
        for item in items {
            let Some(ext_id) = item
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if item.get("status").and_then(|v| v.as_str()) == Some("cancelled") {
                cancelled.push(ext_id.to_string());
                continue;
            }
            let start_obj = item.get("start");
            let end_obj = item.get("end");
            let Some(start_at) = parse_rfc3339_or_date(
                start_obj
                    .and_then(|o| o.get("dateTime"))
                    .and_then(|v| v.as_str()),
                start_obj
                    .and_then(|o| o.get("date"))
                    .and_then(|v| v.as_str()),
            ) else {
                continue;
            };
            let end_at = parse_rfc3339_or_date(
                end_obj
                    .and_then(|o| o.get("dateTime"))
                    .and_then(|v| v.as_str()),
                end_obj.and_then(|o| o.get("date")).and_then(|v| v.as_str()),
            )
            .unwrap_or_else(|| start_at.clone());
            let title = item
                .get("summary")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("(No title)")
                .to_string();
            let attendees = item
                .get("attendees")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter(|a| !a.get("resource").and_then(|v| v.as_bool()).unwrap_or(false))
                        .filter_map(|a| {
                            a.get("displayName")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .or_else(|| a.get("email").and_then(|v| v.as_str()).map(str::trim))
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let location = item
                .get("location")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let url = item
                .get("hangoutLink")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| item.get("htmlLink").and_then(|v| v.as_str()))
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            events.push(CalendarEventInput {
                title,
                start_at,
                end_at,
                attendees,
                location,
                url,
                source: "google".into(),
                external_id: ext_id.to_string(),
            });
        }
    }

    Ok((events, cancelled, next_token))
}

/// Maps a Microsoft Graph `/me/calendarView` JSON payload into
/// `(active_events, cancelled_external_ids, next_link)`.
pub fn parse_microsoft_events_json(
    body: &str,
) -> AppResult<(Vec<CalendarEventInput>, Vec<String>, Option<String>)> {
    let root: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| AppError::InvalidState(format!("Invalid Microsoft Graph JSON: {e}")))?;
    let next_link = root
        .get("@odata.nextLink")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let mut events = Vec::new();
    let mut cancelled = Vec::new();

    if let Some(items) = root.get("value").and_then(|v| v.as_array()) {
        for item in items {
            let Some(ext_id) = item
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if item
                .get("isCancelled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                cancelled.push(ext_id.to_string());
                continue;
            }
            let Some(start_at) = parse_rfc3339_or_date(
                item.get("start")
                    .and_then(|o| o.get("dateTime"))
                    .and_then(|v| v.as_str()),
                None,
            ) else {
                continue;
            };
            let end_at = parse_rfc3339_or_date(
                item.get("end")
                    .and_then(|o| o.get("dateTime"))
                    .and_then(|v| v.as_str()),
                None,
            )
            .unwrap_or_else(|| start_at.clone());
            let title = item
                .get("subject")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("(No title)")
                .to_string();
            let attendees = item
                .get("attendees")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| {
                            let email_obj = a.get("emailAddress")?;
                            email_obj
                                .get("name")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .or_else(|| {
                                    email_obj
                                        .get("address")
                                        .and_then(|v| v.as_str())
                                        .map(str::trim)
                                })
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let location = item
                .get("location")
                .and_then(|o| o.get("displayName"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let url = item
                .get("onlineMeeting")
                .and_then(|o| o.get("joinUrl"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| item.get("webLink").and_then(|v| v.as_str()))
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            events.push(CalendarEventInput {
                title,
                start_at,
                end_at,
                attendees,
                location,
                url,
                source: "microsoft".into(),
                external_id: ext_id.to_string(),
            });
        }
    }

    Ok((events, cancelled, next_link))
}

pub async fn connect_oauth_calendar(
    db: &Database,
    provider: OAuthProvider,
    client_id_override: Option<String>,
    client_secret_override: Option<String>,
) -> AppResult<OAuthConnectResult> {
    let settings = db.get_settings()?;
    enforce_network_policy(provider.authorize_endpoint(), settings.strict_local_only)?;

    let client_id = resolve_client_id(db, provider, client_id_override.as_deref())?;
    let mut patch = HashMap::new();
    patch.insert(
        provider.client_id_setting_key().to_string(),
        client_id.clone(),
    );
    if provider == OAuthProvider::Google {
        if let Some(secret) = client_secret_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            set_api_key(GOOGLE_SECRET_SLOT, secret)?;
        }
    }
    let _ = db.update_settings(patch)?;

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/oauth/callback");
    let (verifier, challenge) = generate_pkce_pair()?;
    let state_nonce = generate_state_nonce()?;
    let auth_url = build_authorize_url(
        provider,
        &client_id,
        &redirect_uri,
        &state_nonce,
        &challenge,
    )?;

    open_external_url_impl(&auth_url)?;
    let code = await_oauth_callback(listener, &state_nonce).await?;

    let google_secret = if provider == OAuthProvider::Google {
        get_api_key(GOOGLE_SECRET_SLOT).ok().flatten()
    } else {
        None
    };
    let mut bundle = exchange_code_for_tokens(
        provider,
        &client_id,
        google_secret.as_deref(),
        &code,
        &verifier,
        &redirect_uri,
        settings.strict_local_only,
    )
    .await?;

    bundle.account_email =
        fetch_account_email(provider, &bundle.access_token, settings.strict_local_only).await;
    let account = bundle.account_email.clone();
    save_token_bundle(provider, &bundle)?;

    let mut acct_patch = HashMap::new();
    acct_patch.insert(
        provider.account_setting_key().to_string(),
        account.clone().unwrap_or_default(),
    );
    let _ = db.update_settings(acct_patch)?;

    let synced_events = sync_oauth_calendar(db, provider).await.unwrap_or(0);
    Ok(OAuthConnectResult {
        provider: provider.source_name().to_string(),
        account,
        synced_events,
    })
}

pub async fn sync_oauth_calendar(db: &Database, provider: OAuthProvider) -> AppResult<usize> {
    let settings = db.get_settings()?;
    enforce_network_policy(provider.token_url(), settings.strict_local_only)?;
    let access_token = ensure_fresh_access_token(db, provider, settings.strict_local_only).await?;

    let now = Utc::now();
    let window_start = (now - chrono::Duration::days(SYNC_PAST_DAYS)).to_rfc3339();
    let window_end = (now + chrono::Duration::days(SYNC_FUTURE_DAYS)).to_rfc3339();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()?;

    let mut active_ids = Vec::new();
    let mut upserted = 0usize;

    match provider {
        OAuthProvider::Google => {
            let mut page_token: Option<String> = None;
            for _ in 0..MAX_PAGES {
                let mut url =
                    Url::parse("https://www.googleapis.com/calendar/v3/calendars/primary/events")?;
                {
                    let mut q = url.query_pairs_mut();
                    q.append_pair("singleEvents", "true");
                    q.append_pair("orderBy", "startTime");
                    q.append_pair("timeMin", &window_start);
                    q.append_pair("timeMax", &window_end);
                    q.append_pair("maxResults", "250");
                    if let Some(ref tok) = page_token {
                        q.append_pair("pageToken", tok);
                    }
                }
                enforce_network_policy(url.as_str(), settings.strict_local_only)?;
                let resp = client.get(url).bearer_auth(&access_token).send().await?;
                if !resp.status().is_success() {
                    return Err(AppError::InvalidState(format!(
                        "Google Calendar sync failed ({}).",
                        resp.status()
                    )));
                }
                let body = resp.text().await?;
                let (events, _cancelled, next) = parse_google_events_json(&body)?;
                for ev in events {
                    active_ids.push(ev.external_id.clone());
                    db.upsert_calendar_event(&ev)?;
                    upserted += 1;
                }
                page_token = next;
                if page_token.is_none() {
                    break;
                }
            }
        }
        OAuthProvider::Microsoft => {
            let mut next_url = {
                let mut url = Url::parse("https://graph.microsoft.com/v1.0/me/calendarView")?;
                {
                    let mut q = url.query_pairs_mut();
                    q.append_pair("startDateTime", &window_start);
                    q.append_pair("endDateTime", &window_end);
                    q.append_pair("$top", "250");
                    q.append_pair(
                        "$select",
                        "id,subject,start,end,attendees,location,onlineMeeting,webLink,isCancelled",
                    );
                }
                Some(url.to_string())
            };
            for _ in 0..MAX_PAGES {
                let Some(url_str) = next_url.take() else {
                    break;
                };
                enforce_network_policy(&url_str, settings.strict_local_only)?;
                let resp = client
                    .get(&url_str)
                    .bearer_auth(&access_token)
                    .header("Prefer", "outlook.timezone=\"UTC\"")
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    return Err(AppError::InvalidState(format!(
                        "Microsoft Calendar sync failed ({}).",
                        resp.status()
                    )));
                }
                let body = resp.text().await?;
                let (events, _cancelled, next) = parse_microsoft_events_json(&body)?;
                for ev in events {
                    active_ids.push(ev.external_id.clone());
                    db.upsert_calendar_event(&ev)?;
                    upserted += 1;
                }
                next_url = next;
            }
        }
    }

    let _ = db.reconcile_calendar_events_for_source(
        provider.source_name(),
        &window_start,
        &window_end,
        &active_ids,
    )?;
    Ok(upserted)
}

pub async fn sync_all_connected_calendars(db: &Database) -> AppResult<usize> {
    let settings = db.get_settings()?;
    if settings.strict_local_only {
        return Ok(0);
    }
    let mut total = 0usize;
    if settings.calendar_google_connected {
        total += sync_oauth_calendar(db, OAuthProvider::Google)
            .await
            .unwrap_or(0);
    }
    if settings.calendar_ms_connected {
        total += sync_oauth_calendar(db, OAuthProvider::Microsoft)
            .await
            .unwrap_or(0);
    }
    Ok(total)
}

pub async fn disconnect_oauth_calendar(
    db: &Database,
    provider: OAuthProvider,
    clear_events: bool,
) -> AppResult<usize> {
    let settings = db.get_settings()?;
    if provider == OAuthProvider::Google && !settings.strict_local_only {
        if let Ok(Some(bundle)) = load_token_bundle(provider) {
            let revoke_token = bundle.refresh_token.unwrap_or(bundle.access_token);
            let revoke_url = "https://oauth2.googleapis.com/revoke";
            if enforce_network_policy(revoke_url, false).is_ok() {
                if let Ok(client) = reqwest::Client::builder()
                    .timeout(Duration::from_secs(10))
                    .build()
                {
                    let _ = client
                        .post(revoke_url)
                        .form(&[("token", revoke_token.as_str())])
                        .send()
                        .await;
                }
            }
        }
    }

    set_api_key(provider.token_slot(), "")?;
    let mut patch = HashMap::new();
    patch.insert(provider.account_setting_key().to_string(), String::new());
    let _ = db.update_settings(patch)?;

    if clear_events {
        db.delete_calendar_events_by_source(provider.source_name())
    } else {
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_challenge_matches_rfc7636_vector() {
        // RFC 7636 Appendix B test vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(compute_pkce_s256_challenge(verifier), expected);

        let (v, c) = generate_pkce_pair().unwrap();
        assert!(v.len() >= 43);
        assert_eq!(compute_pkce_s256_challenge(&v), c);
    }

    #[test]
    fn loopback_callback_validates_state_and_ignores_favicon() {
        assert_eq!(
            parse_oauth_callback_request("GET /favicon.ico HTTP/1.1\r\n", "nonce123"),
            Ok(None)
        );
        assert_eq!(
            parse_oauth_callback_request(
                "GET /oauth/callback?code=abc123&state=nonce123 HTTP/1.1\r\n",
                "nonce123"
            ),
            Ok(Some("abc123".into()))
        );
        assert!(parse_oauth_callback_request(
            "GET /oauth/callback?code=abc123&state=wrong HTTP/1.1\r\n",
            "nonce123"
        )
        .is_err());
        assert!(parse_oauth_callback_request(
            "GET /oauth/callback?error=access_denied&state=nonce123 HTTP/1.1\r\n",
            "nonce123"
        )
        .is_err());
        assert!(parse_oauth_callback_request(
            "GET /oauth/callback?state=nonce123 HTTP/1.1\r\n",
            "nonce123"
        )
        .is_err());
    }

    #[test]
    fn parses_google_and_microsoft_events_including_cancellations() {
        let google_json = r#"{
            "nextPageToken": "tok-2",
            "items": [
                {
                    "id": "g-1",
                    "summary": "Design Sync",
                    "start": {"dateTime": "2026-12-31T10:00:00Z"},
                    "end": {"dateTime": "2026-12-31T11:00:00Z"},
                    "attendees": [
                        {"displayName": "Elena Park", "email": "elena@example.com"},
                        {"email": "room@resource.calendar.google.com", "resource": true},
                        {"email": "budi@example.com"}
                    ],
                    "location": "Room A",
                    "hangoutLink": "https://meet.google.com/abc-def"
                },
                {
                    "id": "g-2",
                    "status": "cancelled"
                }
            ]
        }"#;
        let (g_events, g_cancelled, g_next) = parse_google_events_json(google_json).unwrap();
        assert_eq!(g_next.as_deref(), Some("tok-2"));
        assert_eq!(g_cancelled, vec!["g-2".to_string()]);
        assert_eq!(g_events.len(), 1);
        assert_eq!(g_events[0].title, "Design Sync");
        assert_eq!(g_events[0].source, "google");
        assert_eq!(
            g_events[0].attendees,
            vec!["Elena Park", "budi@example.com"]
        );
        assert_eq!(
            g_events[0].url.as_deref(),
            Some("https://meet.google.com/abc-def")
        );

        let ms_json = r#"{
            "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/calendarView?$skip=250",
            "value": [
                {
                    "id": "m-1",
                    "subject": "Quarterly Review",
                    "start": {"dateTime": "2026-12-31T14:00:00.0000000", "timeZone": "UTC"},
                    "end": {"dateTime": "2026-12-31T15:00:00.0000000", "timeZone": "UTC"},
                    "attendees": [
                        {"emailAddress": {"name": "Sam Ortiz", "address": "sam@contoso.com"}}
                    ],
                    "location": {"displayName": "Teams"},
                    "onlineMeeting": {"joinUrl": "https://teams.microsoft.com/l/meetup-join/xyz"},
                    "isCancelled": false
                },
                {
                    "id": "m-2",
                    "isCancelled": true
                }
            ]
        }"#;
        let (m_events, m_cancelled, m_next) = parse_microsoft_events_json(ms_json).unwrap();
        assert!(m_next.unwrap().contains("$skip=250"));
        assert_eq!(m_cancelled, vec!["m-2".to_string()]);
        assert_eq!(m_events.len(), 1);
        assert_eq!(m_events[0].title, "Quarterly Review");
        assert_eq!(m_events[0].source, "microsoft");
        assert_eq!(m_events[0].attendees, vec!["Sam Ortiz"]);
        assert_eq!(
            m_events[0].url.as_deref(),
            Some("https://teams.microsoft.com/l/meetup-join/xyz")
        );
    }

    #[tokio::test]
    async fn strict_local_only_blocks_oauth_sync_and_skips_background() {
        let db = Database::open_in_memory().unwrap();
        let mut patch = HashMap::new();
        patch.insert("strict_local_only".into(), "true".into());
        db.update_settings(patch).unwrap();

        let err = sync_oauth_calendar(&db, OAuthProvider::Google)
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::LocalOnlyBlocked(_)));
        assert_eq!(sync_all_connected_calendars(&db).await.unwrap(), 0);
    }
}
