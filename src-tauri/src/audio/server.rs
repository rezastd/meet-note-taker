use crate::db::Database;
use crate::error::AppResult;
use std::io::SeekFrom;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AudioServerInfo {
    pub port: u16,
    pub token: String,
}

/// Parses a single RFC 7233 byte range (`bytes=start-end`, `bytes=start-`, `bytes=-suffix`).
pub fn parse_byte_range(header: &str, file_len: u64) -> Option<(u64, u64)> {
    if file_len == 0 {
        return None;
    }
    let val = header.trim();
    let rest = val.strip_prefix("bytes=")?;
    // Handle single range only; ignore multi-range lists gracefully
    let first_range = rest.split(',').next()?.trim();
    let (start_str, end_str) = first_range.split_once('-')?;

    if start_str.is_empty() {
        // Suffix byte range: "-N"
        let suffix: u64 = end_str.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = file_len.saturating_sub(suffix);
        return Some((start, file_len - 1));
    }

    let start: u64 = start_str.trim().parse().ok()?;
    if start >= file_len {
        return None;
    }

    let end = if end_str.trim().is_empty() {
        file_len - 1
    } else {
        let parsed_end: u64 = end_str.trim().parse().ok()?;
        if parsed_end < start {
            return None;
        }
        parsed_end.min(file_len - 1)
    };

    Some((start, end))
}

async fn write_simple_response<W: AsyncWriteExt + Unpin>(
    stream: &mut W,
    status: &str,
    body: &str,
) -> std::io::Result<()> {
    let resp = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await
}

async fn handle_connection<S>(
    stream: S,
    db: Arc<Database>,
    expected_token: String,
) -> std::io::Result<()>
where
    S: AsyncReadExt + AsyncWriteExt + Unpin,
{
    let (read_half, write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(());
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("");

    let mut range_header: Option<String> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range_header = Some(v.trim().to_string());
            }
        }
    }

    // Recombine stream for writing
    let read_half = reader.into_inner();
    let mut stream = read_half.unsplit(write_half);

    if method != "GET" && method != "HEAD" && method != "OPTIONS" {
        return write_simple_response(&mut stream, "405 Method Not Allowed", "Method Not Allowed")
            .await;
    }

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\n\
             Access-Control-Allow-Origin: *\r\n\
             Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
             Access-Control-Allow-Headers: Range\r\n\
             Connection: close\r\n\r\n";
        stream.write_all(resp.as_bytes()).await?;
        return stream.flush().await;
    }

    let path_only = raw_target.split('?').next().unwrap_or("");
    let segments: Vec<&str> = path_only.trim_start_matches('/').split('/').collect();
    if segments.len() != 3 || segments[0] != "audio" {
        return write_simple_response(&mut stream, "404 Not Found", "Not Found").await;
    }

    let req_token = segments[1];
    if req_token != expected_token {
        return write_simple_response(&mut stream, "403 Forbidden", "Forbidden").await;
    }

    let meeting_id = segments[2].trim_end_matches(".wav");
    if meeting_id.is_empty() {
        return write_simple_response(&mut stream, "404 Not Found", "Not Found").await;
    }

    let Ok(meeting) = db.get_meeting(meeting_id) else {
        return write_simple_response(&mut stream, "404 Not Found", "Meeting Not Found").await;
    };

    let Some(audio_path_str) = meeting.audio_path else {
        return write_simple_response(&mut stream, "404 Not Found", "No Audio").await;
    };
    let audio_path = PathBuf::from(&audio_path_str);
    if !audio_path.is_file() {
        return write_simple_response(&mut stream, "404 Not Found", "Audio Missing").await;
    }

    let mut file = tokio::fs::File::open(&audio_path).await?;
    let total_len = file.metadata().await?.len();

    let (status_line, start, length, content_range_header) = match range_header {
        Some(ref rh) => match parse_byte_range(rh, total_len) {
            Some((s, e)) => (
                "HTTP/1.1 206 Partial Content",
                s,
                e - s + 1,
                format!("Content-Range: bytes {s}-{e}/{total_len}\r\n"),
            ),
            None => {
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\n\
                     Content-Range: bytes */{total_len}\r\n\
                     Access-Control-Allow-Origin: *\r\n\
                     Connection: close\r\n\r\n"
                );
                stream.write_all(resp.as_bytes()).await?;
                return stream.flush().await;
            }
        },
        None => ("HTTP/1.1 200 OK", 0, total_len, String::new()),
    };

    let headers = format!(
        "{status_line}\r\n\
         Content-Type: audio/wav\r\n\
         Accept-Ranges: bytes\r\n\
         {content_range_header}\
         Content-Length: {length}\r\n\
         Cache-Control: no-store\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n"
    );
    stream.write_all(headers.as_bytes()).await?;

    if method == "GET" && length > 0 {
        file.seek(SeekFrom::Start(start)).await?;
        let mut remaining = length;
        let mut buf = vec![0u8; 65_536];
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            let n = file.read(&mut buf[..to_read]).await?;
            if n == 0 {
                break;
            }
            stream.write_all(&buf[..n]).await?;
            remaining -= n as u64;
        }
    }

    stream.flush().await
}

/// Starts a loopback-only HTTP/1.1 Range server for WKWebView/WebView2 `<audio>` playback.
pub fn start_audio_server(db: Arc<Database>) -> AppResult<AudioServerInfo> {
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let port = std_listener.local_addr()?.port();
    let token = Uuid::new_v4().to_string();

    let token_clone = token.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(listener) = TcpListener::from_std(std_listener) else {
            return;
        };
        loop {
            let Ok((stream, _addr)) = listener.accept().await else {
                continue;
            };
            let db_conn = db.clone();
            let tok = token_clone.clone();
            tauri::async_runtime::spawn(async move {
                let _ = handle_connection(stream, db_conn, tok).await;
            });
        }
    });

    Ok(AudioServerInfo { port, token })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};

    #[test]
    fn parses_http_byte_ranges() {
        assert_eq!(parse_byte_range("bytes=0-15", 100), Some((0, 15)));
        assert_eq!(parse_byte_range("bytes=10-", 100), Some((10, 99)));
        assert_eq!(parse_byte_range("bytes=-20", 100), Some((80, 99)));
        assert_eq!(parse_byte_range("bytes=0-500", 100), Some((0, 99)));
        assert_eq!(parse_byte_range("bytes=100-120", 100), None);
        assert_eq!(parse_byte_range("bytes=50-10", 100), None);
    }

    #[tokio::test]
    async fn serves_wav_with_206_partial_content_and_rejects_bad_token() {
        let tmp = std::env::temp_dir().join("folio_test_audio_server");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let wav_path = tmp.join("sample.wav");

        let spec = WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        {
            let mut w = WavWriter::create(&wav_path, spec).unwrap();
            for i in 0..800i16 {
                w.write_sample(i).unwrap();
            }
            w.finalize().unwrap();
        }
        let expected_bytes = std::fs::read(&wav_path).unwrap();

        let db = Arc::new(Database::open_in_memory().unwrap());
        let meeting = db
            .create_meeting(Some("Playback Test".into()), "live", true, None, None, None)
            .unwrap();
        db.set_meeting_audio_and_status(
            &meeting.id,
            Some(&wav_path.to_string_lossy()),
            Some(1),
            "ready",
        )
        .unwrap();

        let token = "secret-test-token".to_string();

        async fn run_raw_http(db: Arc<Database>, token: String, req: &str) -> (String, Vec<u8>) {
            let (mut client, server) = tokio::io::duplex(65_536);
            let srv = tokio::spawn(async move {
                handle_connection(server, db, token).await.unwrap();
            });
            client.write_all(req.as_bytes()).await.unwrap();
            client.shutdown().await.unwrap();
            let mut raw = Vec::new();
            client.read_to_end(&mut raw).await.unwrap();
            srv.await.unwrap();
            let sep = raw
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .expect("HTTP header separator");
            let head = String::from_utf8_lossy(&raw[..sep]).to_string();
            let body = raw[sep + 4..].to_vec();
            (head, body)
        }

        // 1. Bad token -> 403
        let (head, _) = run_raw_http(
            db.clone(),
            token.clone(),
            &format!(
                "GET /audio/wrong/{}.wav HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                meeting.id
            ),
        )
        .await;
        assert!(head.starts_with("HTTP/1.1 403 Forbidden"));

        // 2. Full GET -> 200 OK
        let (head, body) = run_raw_http(
            db.clone(),
            token.clone(),
            &format!(
                "GET /audio/{token}/{}.wav?v=1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                meeting.id
            ),
        )
        .await;
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(body, expected_bytes);

        // 3. Range GET -> 206 Partial Content with exact Content-Range & bytes
        let (head, body) = run_raw_http(
            db.clone(),
            token.clone(),
            &format!(
                "GET /audio/{token}/{}.wav HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=0-15\r\n\r\n",
                meeting.id
            ),
        )
        .await;
        assert!(head.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(head.contains(&format!(
            "Content-Range: bytes 0-15/{}",
            expected_bytes.len()
        )));
        assert_eq!(body, expected_bytes[0..16]);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
