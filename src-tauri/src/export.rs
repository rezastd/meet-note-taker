use crate::db::{ActionItem, MeetingDetail};
use crate::error::{AppError, AppResult};
use chrono::DateTime;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

pub fn format_timestamp_ms(ms: i64) -> String {
    let total_secs = (ms.max(0)) / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

pub fn format_duration(secs: i64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    if mins >= 60 {
        format!("{}h {}m", mins / 60, mins % 60)
    } else if mins > 0 {
        format!("{mins}m {rem}s")
    } else {
        format!("{rem}s")
    }
}

pub fn render_meeting_markdown(meeting: &MeetingDetail) -> String {
    let speaker_names: HashMap<&str, &str> = meeting
        .speakers
        .iter()
        .map(|s| (s.speaker_key.as_str(), s.display_name.as_str()))
        .collect();

    let speakers_yaml: Vec<String> = meeting
        .speakers
        .iter()
        .map(|s| format!("\"{}\"", s.display_name.replace('"', "\\\"")))
        .collect();

    let tags_yaml: Vec<String> = meeting
        .tags
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "\\\"")))
        .collect();

    let mut md = String::new();
    md.push_str("---\n");
    md.push_str(&format!(
        "title: \"{}\"\n",
        meeting.title.replace('"', "\\\"")
    ));
    md.push_str(&format!("date: {}\n", meeting.created_at));
    md.push_str(&format!(
        "duration: \"{}\"\n",
        format_duration(meeting.duration_secs)
    ));
    md.push_str(&format!("local_only: {}\n", meeting.local_only));
    md.push_str(&format!("speakers: [{}]\n", speakers_yaml.join(", ")));
    md.push_str(&format!("tags: [{}]\n", tags_yaml.join(", ")));
    md.push_str("---\n\n");

    md.push_str(&format!("# {}\n\n", meeting.title));

    if !meeting.enhanced_notes.trim().is_empty() {
        md.push_str(meeting.enhanced_notes.trim());
        md.push_str("\n\n");
    }

    let checklist = render_action_items_checklist(&meeting.action_items);
    if !checklist.is_empty() {
        md.push_str(&checklist);
    }

    if !meeting.manual_notes.trim().is_empty() {
        md.push_str("## My Rough Notes\n\n");
        md.push_str(meeting.manual_notes.trim());
        md.push_str("\n\n");
    }

    if !meeting.segments.is_empty() {
        md.push_str("## Transcript\n\n");
        for seg in &meeting.segments {
            let speaker = speaker_names
                .get(seg.speaker_key.as_str())
                .copied()
                .unwrap_or(seg.speaker_key.as_str());
            md.push_str(&format!(
                "- **[{}]** **{}:** {}\n",
                format_timestamp_ms(seg.start_ms),
                speaker,
                seg.text.trim()
            ));
        }
        md.push('\n');
    }

    md
}

/// Renders the structured action items as a Markdown checklist section.
/// Returns an empty string when there are no items.
pub fn render_action_items_checklist(items: &[ActionItem]) -> String {
    let active: Vec<&ActionItem> = items.iter().filter(|i| i.status != "dropped").collect();
    if active.is_empty() {
        return String::new();
    }
    let mut md = String::from("## Action Items\n\n");
    for item in active {
        let checkbox = if item.status == "done" { "x" } else { " " };
        md.push_str(&format!("- [{checkbox}] "));
        if let Some(owner) = item.owner_name.as_deref().map(str::trim) {
            if !owner.is_empty() {
                md.push_str(&format!("**{owner}:** "));
            }
        }
        md.push_str(item.title.trim());
        if let Some(due) = item.due_date.as_deref().map(str::trim) {
            if !due.is_empty() {
                md.push_str(&format!(" (due {due})"));
            }
        }
        if let Some(ms) = item.evidence_start_ms {
            md.push_str(&format!(" [{}]", format_timestamp_ms(ms)));
        }
        md.push('\n');
    }
    md.push('\n');
    md
}

fn format_hms_millis(ms: i64, decimal_sep: char) -> String {
    let clamped = ms.max(0);
    let hours = clamped / 3_600_000;
    let mins = (clamped % 3_600_000) / 60_000;
    let secs = (clamped % 60_000) / 1000;
    let millis = clamped % 1000;
    format!("{hours:02}:{mins:02}:{secs:02}{decimal_sep}{millis:03}")
}

pub fn format_srt_timestamp_ms(ms: i64) -> String {
    format_hms_millis(ms, ',')
}

pub fn format_vtt_timestamp_ms(ms: i64) -> String {
    format_hms_millis(ms, '.')
}

fn speaker_name_map(meeting: &MeetingDetail) -> HashMap<&str, &str> {
    meeting
        .speakers
        .iter()
        .map(|s| (s.speaker_key.as_str(), s.display_name.as_str()))
        .collect()
}

fn collapse_single_line(text: &str) -> String {
    text.replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_string()
}

pub fn render_transcript_srt(meeting: &MeetingDetail) -> String {
    let speakers = speaker_name_map(meeting);
    let mut out = String::new();
    let mut cue_idx = 1usize;

    for seg in &meeting.segments {
        let line = collapse_single_line(&seg.text);
        if line.is_empty() {
            continue;
        }
        let speaker = speakers
            .get(seg.speaker_key.as_str())
            .copied()
            .unwrap_or(seg.speaker_key.as_str());
        let start = seg.start_ms.max(0);
        let end = seg.end_ms.max(start + 500);
        out.push_str(&format!(
            "{cue_idx}\n{} --> {}\n{speaker}: {line}\n\n",
            format_srt_timestamp_ms(start),
            format_srt_timestamp_ms(end)
        ));
        cue_idx += 1;
    }

    out
}

pub fn render_transcript_vtt(meeting: &MeetingDetail) -> String {
    let speakers = speaker_name_map(meeting);
    let mut out = String::from("WEBVTT\n\n");

    for seg in &meeting.segments {
        let line = collapse_single_line(&seg.text).replace("-->", "->");
        if line.is_empty() {
            continue;
        }
        let speaker = speakers
            .get(seg.speaker_key.as_str())
            .copied()
            .unwrap_or(seg.speaker_key.as_str())
            .replace("-->", "->");
        let start = seg.start_ms.max(0);
        let end = seg.end_ms.max(start + 500);
        out.push_str(&format!(
            "{} --> {}\n{speaker}: {line}\n\n",
            format_vtt_timestamp_ms(start),
            format_vtt_timestamp_ms(end)
        ));
    }

    out
}

pub fn render_transcript_txt(meeting: &MeetingDetail) -> String {
    let speakers = speaker_name_map(meeting);
    let mut out = String::new();
    out.push_str(&format!("{}\n", meeting.title));
    out.push_str(&format!("Date: {}\n", meeting.created_at));
    out.push_str(&format!(
        "Duration: {}\n\n",
        format_duration(meeting.duration_secs)
    ));

    for seg in &meeting.segments {
        let line = collapse_single_line(&seg.text);
        if line.is_empty() {
            continue;
        }
        let speaker = speakers
            .get(seg.speaker_key.as_str())
            .copied()
            .unwrap_or(seg.speaker_key.as_str());
        out.push_str(&format!(
            "[{}] {speaker}: {line}\n",
            format_timestamp_ms(seg.start_ms)
        ));
    }

    out
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            _ if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty() {
        "Untitled Meeting".into()
    } else {
        trimmed.chars().take(80).collect()
    }
}

fn ensure_safe_export_target_entry(path: &Path) -> AppResult<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            let file_type = meta.file_type();
            if file_type.is_symlink() {
                return Err(AppError::InvalidState(
                    "Refusing to write export to a symbolic link.".into(),
                ));
            }
            if !file_type.is_file() {
                return Err(AppError::InvalidState(
                    "Export destination must be a regular file.".into(),
                ));
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

/// Validates an export destination path before writing:
/// rejects empty paths, parent traversal (`..`), missing/disallowed extensions,
/// missing or non-directory parents, symlinks, and non-regular existing entries.
pub fn validate_export_target_path(path: &Path, allowed_exts: &[&str]) -> AppResult<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(AppError::InvalidState(
            "Export destination path cannot be empty.".into(),
        ));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(AppError::InvalidState(
            "Export destination path cannot contain parent traversal ('..').".into(),
        ));
    }
    let file_name = path
        .file_name()
        .filter(|n| !n.is_empty())
        .ok_or_else(|| AppError::InvalidState("Export destination needs a file name.".into()))?;
    let file_stem = path
        .file_stem()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::InvalidState("Export destination needs a file stem.".into()))?;
    if file_stem == "." || file_stem == ".." {
        return Err(AppError::InvalidState(
            "Export destination file name is invalid.".into(),
        ));
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|e| !e.is_empty())
        .ok_or_else(|| {
            AppError::InvalidState("Export destination must include a valid file extension.".into())
        })?;
    if !allowed_exts
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(&ext))
    {
        return Err(AppError::InvalidState(format!(
            "Export extension '.{ext}' is not allowed (expected: {}).",
            allowed_exts.join(", ")
        )));
    }

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| {
            AppError::InvalidState("Export destination must include a directory.".into())
        })?;
    let canonical_parent = std::fs::canonicalize(parent).map_err(|_| {
        AppError::InvalidState("Export destination directory does not exist.".into())
    })?;
    if !canonical_parent.is_dir() {
        return Err(AppError::InvalidState(
            "Export destination parent is not a directory.".into(),
        ));
    }

    let validated = canonical_parent.join(file_name);
    if validated.parent() != Some(canonical_parent.as_path()) {
        return Err(AppError::InvalidState(
            "Export destination escaped its selected directory.".into(),
        ));
    }
    ensure_safe_export_target_entry(&validated)?;
    Ok(validated)
}

fn create_export_temp_file(parent: &Path) -> AppResult<(PathBuf, std::fs::File)> {
    let tmp_path = parent.join(format!(".folio-export-{}.tmp", Uuid::new_v4()));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)?;
    Ok((tmp_path, file))
}

fn rename_export_temp(tmp_path: &Path, validated: &Path) -> AppResult<()> {
    ensure_safe_export_target_entry(validated)?;
    #[cfg(windows)]
    if matches!(std::fs::symlink_metadata(validated), Ok(meta) if meta.file_type().is_file()) {
        std::fs::remove_file(validated)?;
    }
    std::fs::rename(tmp_path, validated)?;
    Ok(())
}

/// Validates `path` against `allowed_exts`, writes `bytes` to a sibling temp file
/// created with `create_new(true)`, re-checks the destination entry, and atomically renames.
pub fn write_validated_export_file(
    path: &Path,
    allowed_exts: &[&str],
    bytes: &[u8],
) -> AppResult<PathBuf> {
    let validated = validate_export_target_path(path, allowed_exts)?;
    let parent = validated.parent().ok_or_else(|| {
        AppError::InvalidState("Export destination must include a directory.".into())
    })?;
    let (tmp_path, mut tmp_file) = create_export_temp_file(parent)?;
    let write_res = (|| -> AppResult<()> {
        tmp_file.write_all(bytes)?;
        tmp_file.flush()?;
        drop(tmp_file);
        rename_export_temp(&tmp_path, &validated)?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(validated)
}

/// Validates `dest` against `allowed_exts`, handles same-file no-op safely,
/// stream-copies `src` into a sibling temp file created with `create_new(true)`,
/// re-checks the destination entry, and atomically renames.
pub fn copy_validated_export_file(
    src: &Path,
    dest: &Path,
    allowed_exts: &[&str],
) -> AppResult<PathBuf> {
    let validated = validate_export_target_path(dest, allowed_exts)?;
    if matches!(std::fs::symlink_metadata(&validated), Ok(meta) if meta.file_type().is_file()) {
        if let (Ok(c_src), Ok(c_dest)) = (src.canonicalize(), validated.canonicalize()) {
            if c_src == c_dest {
                return Ok(validated);
            }
        }
    }
    let parent = validated.parent().ok_or_else(|| {
        AppError::InvalidState("Export destination must include a directory.".into())
    })?;
    let (tmp_path, mut tmp_file) = create_export_temp_file(parent)?;
    let copy_res = (|| -> AppResult<()> {
        let mut reader = std::fs::File::open(src)?;
        std::io::copy(&mut reader, &mut tmp_file)?;
        tmp_file.flush()?;
        drop(tmp_file);
        rename_export_temp(&tmp_path, &validated)?;
        Ok(())
    })();
    if let Err(err) = copy_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(validated)
}

/// Writes a batch ZIP archive of Markdown or HTML meeting exports using a
/// validated destination path, exclusive temp file creation, and atomic rename.
pub fn write_validated_meetings_zip(
    meetings: &[MeetingDetail],
    dest: &Path,
    format: &str,
    include_transcript: bool,
) -> AppResult<usize> {
    if meetings.is_empty() {
        return Err(AppError::InvalidState(
            "Select at least one meeting to export.".into(),
        ));
    }
    let normalized = format.trim().to_ascii_lowercase();
    let ext = match normalized.as_str() {
        "markdown" | "md" => "md",
        "html" => "html",
        other => {
            return Err(AppError::InvalidState(format!(
                "Unsupported batch export format: {other}"
            )))
        }
    };
    let validated = validate_export_target_path(dest, &["zip"])?;
    let parent = validated.parent().ok_or_else(|| {
        AppError::InvalidState("Export destination must include a directory.".into())
    })?;
    let (tmp_path, tmp_file) = create_export_temp_file(parent)?;
    let zip_res = (|| -> AppResult<()> {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut writer = zip::ZipWriter::new(tmp_file);
        let mut used_names = std::collections::HashSet::<String>::new();
        for meeting in meetings {
            let date_prefix = DateTime::parse_from_rfc3339(&meeting.created_at)
                .map(|dt| dt.format("%Y-%m-%d").to_string())
                .unwrap_or_else(|_| chrono::Local::now().format("%Y-%m-%d").to_string());
            let base = format!("{date_prefix} {}", sanitize_filename(&meeting.title));
            let mut file_name = format!("{base}.{ext}");
            let mut counter = 2usize;
            while !used_names.insert(file_name.to_ascii_lowercase()) {
                file_name = format!("{base} ({counter}).{ext}");
                counter += 1;
            }
            let content = if ext == "html" {
                render_meeting_html(meeting, include_transcript)
            } else {
                render_meeting_markdown(meeting)
            };
            writer
                .start_file(&file_name, options)
                .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))?;
            writer.write_all(content.as_bytes())?;
        }
        writer
            .finish()
            .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))?;
        rename_export_temp(&tmp_path, &validated)?;
        Ok(())
    })();
    if let Err(err) = zip_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(meetings.len())
}

pub fn obsidian_note_path(created_at: &str, title: &str, vault_dir: &str) -> PathBuf {
    let dir = Path::new(vault_dir.trim());
    let date_prefix = DateTime::parse_from_rfc3339(created_at)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| chrono::Local::now().format("%Y-%m-%d").to_string());

    let filename = format!("{date_prefix} {}.md", sanitize_filename(title));
    dir.join(filename)
}

pub fn sync_to_obsidian_with_previous_title(
    meeting: &MeetingDetail,
    vault_dir: &str,
    previous_title: Option<&str>,
) -> AppResult<Option<PathBuf>> {
    let trimmed = vault_dir.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let validated_dir =
        crate::security::validate_directory_setting(trimmed, "obsidian_vault_path")?;
    let dir = Path::new(&validated_dir);
    std::fs::create_dir_all(dir)?;
    let canonical_vault = std::fs::canonicalize(dir)?;
    let vault_str = canonical_vault.to_string_lossy().into_owned();

    let target = obsidian_note_path(&meeting.created_at, &meeting.title, &vault_str);
    if target.parent() != Some(canonical_vault.as_path()) {
        return Err(AppError::InvalidState(
            "Obsidian export target escaped vault directory.".into(),
        ));
    }
    if let Some(old_title) = previous_title {
        let old_path = obsidian_note_path(&meeting.created_at, old_title, &vault_str);
        if old_path != target
            && old_path.parent() == Some(canonical_vault.as_path())
            && matches!(std::fs::symlink_metadata(&old_path), Ok(meta) if meta.file_type().is_file())
        {
            let _ = std::fs::remove_file(&old_path);
        }
    }

    let content = render_meeting_markdown(meeting);
    let written = write_validated_export_file(&target, &["md"], content.as_bytes())?;
    Ok(Some(written))
}

pub fn sync_to_obsidian(meeting: &MeetingDetail, vault_dir: &str) -> AppResult<Option<PathBuf>> {
    sync_to_obsidian_with_previous_title(meeting, vault_dir, None)
}

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn find_closing(s: &str, delim: &str) -> Option<usize> {
    let mut idx = 0usize;
    while idx < s.len() {
        if s[idx..].starts_with(delim) {
            return Some(idx);
        }
        let ch = s[idx..].chars().next()?;
        idx += ch.len_utf8();
    }
    None
}

fn is_safe_http_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return false;
    }
    url::Url::parse(trimmed)
        .map(|u| matches!(u.scheme(), "http" | "https"))
        .unwrap_or(false)
}

fn is_timestamp_token(raw: &str) -> bool {
    let parts: Vec<&str> = raw.split(':').collect();
    match parts.as_slice() {
        [m, s] => {
            (1..=2).contains(&m.len())
                && s.len() == 2
                && m.bytes().all(|b| b.is_ascii_digit())
                && s.bytes().all(|b| b.is_ascii_digit())
                && s.parse::<u32>().is_ok_and(|v| v < 60)
        }
        [h, m, s] => {
            (1..=2).contains(&h.len())
                && m.len() == 2
                && s.len() == 2
                && h.bytes().all(|b| b.is_ascii_digit())
                && m.bytes().all(|b| b.is_ascii_digit())
                && s.bytes().all(|b| b.is_ascii_digit())
                && m.parse::<u32>().is_ok_and(|v| v < 60)
                && s.parse::<u32>().is_ok_and(|v| v < 60)
        }
        _ => false,
    }
}

fn render_inline_html(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = find_closing(after, "`") {
                out.push_str("<code>");
                out.push_str(&escape_html(&after[..end]));
                out.push_str("</code>");
                rest = &after[end + 1..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = find_closing(after, "**") {
                if end > 0 {
                    out.push_str("<strong>");
                    out.push_str(&render_inline_html(&after[..end]));
                    out.push_str("</strong>");
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix("~~") {
            if let Some(end) = find_closing(after, "~~") {
                if end > 0 {
                    out.push_str("<del>");
                    out.push_str(&render_inline_html(&after[..end]));
                    out.push_str("</del>");
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }
        if rest.starts_with('[') {
            if let Some(close_bracket) = rest[1..].find(']') {
                let label = &rest[1..1 + close_bracket];
                let after_bracket = &rest[1 + close_bracket + 1..];
                if let Some(after_paren) = after_bracket.strip_prefix('(') {
                    if let Some(close_paren) = after_paren.find(')') {
                        let url = after_paren[..close_paren].trim();
                        if !label.is_empty() && is_safe_http_url(url) {
                            out.push_str("<a href=\"");
                            out.push_str(&escape_html(url));
                            out.push_str("\" rel=\"noopener noreferrer\">");
                            out.push_str(&render_inline_html(label));
                            out.push_str("</a>");
                            rest = &after_paren[close_paren + 1..];
                            continue;
                        }
                    }
                } else if is_timestamp_token(label) {
                    out.push_str("<span class=\"ts-chip\">[");
                    out.push_str(&escape_html(label));
                    out.push_str("]</span>");
                    rest = after_bracket;
                    continue;
                }
            }
        }
        if rest.starts_with('*') && !rest.starts_with("**") {
            let after = &rest[1..];
            if !after.starts_with(' ') {
                if let Some(end) = find_closing(after, "*") {
                    if end > 0 && !after[..end].ends_with(' ') {
                        out.push_str("<em>");
                        out.push_str(&render_inline_html(&after[..end]));
                        out.push_str("</em>");
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        let mut buf = [0u8; 4];
        out.push_str(&escape_html(ch.encode_utf8(&mut buf)));
        rest = &rest[ch.len_utf8()..];
    }

    out
}

fn parse_ordered_line(trimmed: &str) -> Option<&str> {
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let rest = &trimmed[digits..];
    rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))
}

fn is_hr(trimmed: &str) -> bool {
    let stripped: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    stripped.len() >= 3
        && (stripped.chars().all(|c| c == '-')
            || stripped.chars().all(|c| c == '*')
            || stripped.chars().all(|c| c == '_'))
}

fn is_table_sep(trimmed: &str) -> bool {
    if !trimmed.contains('-') {
        return false;
    }
    let inner = trimmed.trim().trim_matches('|');
    let cols: Vec<&str> = inner.split('|').collect();
    !cols.is_empty()
        && cols.iter().all(|c| {
            let t = c.trim().trim_matches(':');
            !t.is_empty() && t.chars().all(|ch| ch == '-')
        })
}

fn split_md_table_row(trimmed: &str) -> Vec<String> {
    trimmed
        .trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

pub fn markdown_to_safe_html(md: &str) -> String {
    let normalized = md.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut out = String::new();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block
        if let Some(lang) = trimmed.strip_prefix("```") {
            let lang_clean = lang.trim();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            if !lang_clean.is_empty() {
                out.push_str(&format!(
                    "<pre><code class=\"language-{}\">",
                    escape_html(lang_clean)
                ));
            } else {
                out.push_str("<pre><code>");
            }
            out.push_str(&escape_html(&code_lines.join("\n")));
            out.push_str("</code></pre>\n");
            continue;
        }

        // Headings h1..h4
        if trimmed.starts_with('#') {
            let level = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=4).contains(&level) && trimmed.as_bytes().get(level) == Some(&b' ') {
                let text = trimmed[level + 1..].trim();
                out.push_str(&format!(
                    "<h{level}>{}</h{level}>\n",
                    render_inline_html(text)
                ));
                i += 1;
                continue;
            }
        }

        if is_hr(trimmed) {
            out.push_str("<hr />\n");
            i += 1;
            continue;
        }

        // Blockquote
        if trimmed.starts_with("> ") || trimmed == ">" {
            let mut q_lines = Vec::new();
            while i < lines.len() {
                let qt = lines[i].trim();
                if let Some(body) = qt.strip_prefix("> ") {
                    q_lines.push(body);
                    i += 1;
                } else if qt == ">" {
                    q_lines.push("");
                    i += 1;
                } else {
                    break;
                }
            }
            out.push_str("<blockquote>");
            out.push_str(&render_inline_html(&q_lines.join(" ")));
            out.push_str("</blockquote>\n");
            continue;
        }

        // GFM pipe table
        if trimmed.contains('|') && i + 1 < lines.len() && is_table_sep(lines[i + 1].trim()) {
            let headers = split_md_table_row(trimmed);
            i += 2;
            out.push_str("<table><thead><tr>");
            for h in &headers {
                out.push_str("<th>");
                out.push_str(&render_inline_html(h));
                out.push_str("</th>");
            }
            out.push_str("</tr></thead><tbody>");
            while i < lines.len() {
                let rt = lines[i].trim();
                if rt.is_empty() || !rt.contains('|') {
                    break;
                }
                let cells = split_md_table_row(rt);
                out.push_str("<tr>");
                for col_idx in 0..headers.len() {
                    let cell = cells.get(col_idx).map(String::as_str).unwrap_or("");
                    out.push_str("<td>");
                    out.push_str(&render_inline_html(cell));
                    out.push_str("</td>");
                }
                out.push_str("</tr>");
                i += 1;
            }
            out.push_str("</tbody></table>\n");
            continue;
        }

        // Unordered / task list
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            out.push_str("<ul>\n");
            while i < lines.len() {
                let lt = lines[i].trim();
                let item = lt.strip_prefix("- ").or_else(|| lt.strip_prefix("* "));
                let Some(body) = item else {
                    break;
                };
                if let Some(rest) = body
                    .strip_prefix("[x] ")
                    .or_else(|| body.strip_prefix("[X] "))
                {
                    out.push_str(&format!(
                        "<li class=\"task-item\"><input type=\"checkbox\" checked disabled /> {}</li>\n",
                        render_inline_html(rest)
                    ));
                } else if let Some(rest) = body.strip_prefix("[ ] ") {
                    out.push_str(&format!(
                        "<li class=\"task-item\"><input type=\"checkbox\" disabled /> {}</li>\n",
                        render_inline_html(rest)
                    ));
                } else {
                    out.push_str(&format!("<li>{}</li>\n", render_inline_html(body)));
                }
                i += 1;
            }
            out.push_str("</ul>\n");
            continue;
        }

        // Ordered list
        if parse_ordered_line(trimmed).is_some() {
            out.push_str("<ol>\n");
            while i < lines.len() {
                let Some(body) = parse_ordered_line(lines[i].trim()) else {
                    break;
                };
                out.push_str(&format!("<li>{}</li>\n", render_inline_html(body)));
                i += 1;
            }
            out.push_str("</ol>\n");
            continue;
        }

        // Paragraph
        let mut p_lines = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let nt = lines[i].trim();
            if nt.is_empty()
                || nt.starts_with("```")
                || nt.starts_with('#')
                || nt.starts_with("- ")
                || nt.starts_with("* ")
                || nt.starts_with("> ")
                || is_hr(nt)
                || parse_ordered_line(nt).is_some()
                || (nt.contains('|') && i + 1 < lines.len() && is_table_sep(lines[i + 1].trim()))
            {
                break;
            }
            p_lines.push(nt);
            i += 1;
        }
        out.push_str(&format!(
            "<p>{}</p>\n",
            render_inline_html(&p_lines.join(" "))
        ));
    }

    out
}

pub fn render_meeting_html(meeting: &MeetingDetail, include_transcript: bool) -> String {
    let speaker_names: HashMap<&str, &str> = meeting
        .speakers
        .iter()
        .map(|s| (s.speaker_key.as_str(), s.display_name.as_str()))
        .collect();

    let date_human = DateTime::parse_from_rfc3339(&meeting.created_at)
        .map(|dt| dt.format("%B %d, %Y · %H:%M").to_string())
        .unwrap_or_else(|_| meeting.created_at.clone());

    let active_actions: Vec<&ActionItem> = meeting
        .action_items
        .iter()
        .filter(|i| i.status != "dropped")
        .collect();

    let enhanced_source = if !active_actions.is_empty() {
        crate::sync::notion_blocks::strip_markdown_action_items_section(&meeting.enhanced_notes)
    } else {
        meeting.enhanced_notes.clone()
    };

    let mut body = String::new();
    body.push_str("<header class=\"doc-header\">");
    body.push_str("<div class=\"brand\">Folio by Za-Labs</div>");
    body.push_str(&format!("<h1>{}</h1>", escape_html(&meeting.title)));
    body.push_str("<dl class=\"meta-grid\">");
    body.push_str(&format!(
        "<div><dt>Date</dt><dd>{}</dd></div>",
        escape_html(&date_human)
    ));
    body.push_str(&format!(
        "<div><dt>Duration</dt><dd class=\"mono\">{}</dd></div>",
        escape_html(&format_duration(meeting.duration_secs))
    ));
    if !meeting.speakers.is_empty() {
        let joined = meeting
            .speakers
            .iter()
            .map(|s| escape_html(&s.display_name))
            .collect::<Vec<_>>()
            .join(", ");
        body.push_str(&format!("<div><dt>Speakers</dt><dd>{joined}</dd></div>"));
    }
    if !meeting.tags.is_empty() {
        let tags_html = meeting
            .tags
            .iter()
            .map(|t| format!("<span class=\"tag\">#{}</span>", escape_html(t)))
            .collect::<Vec<_>>()
            .join(" ");
        body.push_str(&format!("<div><dt>Tags</dt><dd>{tags_html}</dd></div>"));
    }
    if meeting.local_only {
        body.push_str(
            "<div><dt>Privacy</dt><dd><span class=\"badge-local\">Local only</span></dd></div>",
        );
    }
    body.push_str("</dl></header>\n");

    if !enhanced_source.trim().is_empty() {
        body.push_str("<section class=\"doc-section\">");
        body.push_str(&markdown_to_safe_html(&enhanced_source));
        body.push_str("</section>\n");
    }

    if !active_actions.is_empty() {
        body.push_str(
            "<section class=\"doc-section\"><h2>Action Items</h2><ul class=\"checklist\">\n",
        );
        for item in active_actions {
            let checked = if item.status == "done" {
                " checked"
            } else {
                ""
            };
            let done_cls = if item.status == "done" {
                " is-done"
            } else {
                ""
            };
            body.push_str(&format!(
                "<li class=\"task-item{done_cls}\"><input type=\"checkbox\"{checked} disabled /><span>"
            ));
            if let Some(owner) = item.owner_name.as_deref().map(str::trim) {
                if !owner.is_empty() {
                    body.push_str(&format!("<strong>{}:</strong> ", escape_html(owner)));
                }
            }
            body.push_str(&escape_html(item.title.trim()));
            if let Some(due) = item.due_date.as_deref().map(str::trim) {
                if !due.is_empty() {
                    body.push_str(&format!(
                        " <span class=\"muted\">(due {})</span>",
                        escape_html(due)
                    ));
                }
            }
            if let Some(ms) = item.evidence_start_ms {
                body.push_str(&format!(
                    " <span class=\"ts-chip\">[{}]</span>",
                    format_timestamp_ms(ms)
                ));
            }
            body.push_str("</span></li>\n");
        }
        body.push_str("</ul></section>\n");
    }

    if !meeting.bookmarks.is_empty() {
        body.push_str("<section class=\"doc-section\"><h2>Bookmarked Key Moments</h2><ul class=\"bookmarks\">\n");
        for bm in &meeting.bookmarks {
            body.push_str(&format!(
                "<li><span class=\"ts-chip\">&#9733; [{}]</span>",
                format_timestamp_ms(bm.timestamp_ms)
            ));
            if !bm.label.trim().is_empty() {
                body.push_str(&format!(" {}", escape_html(bm.label.trim())));
            }
            body.push_str("</li>\n");
        }
        body.push_str("</ul></section>\n");
    }

    if !meeting.manual_notes.trim().is_empty() {
        body.push_str("<section class=\"doc-section\"><h2>My Rough Notes</h2>");
        body.push_str(&markdown_to_safe_html(&meeting.manual_notes));
        body.push_str("</section>\n");
    }

    if include_transcript && !meeting.segments.is_empty() {
        body.push_str(
            "<section class=\"doc-section\"><h2>Transcript</h2><ul class=\"transcript\">\n",
        );
        for seg in &meeting.segments {
            let speaker = speaker_names
                .get(seg.speaker_key.as_str())
                .copied()
                .unwrap_or(seg.speaker_key.as_str());
            body.push_str(&format!(
                "<li><span class=\"ts-chip\">[{}]</span> <strong>{}:</strong> {}</li>\n",
                format_timestamp_ms(seg.start_ms),
                escape_html(speaker),
                escape_html(seg.text.trim())
            ));
        }
        body.push_str("</ul></section>\n");
    }

    let safe_title = escape_html(&meeting.title);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{safe_title} — Folio</title>
  <style>
    :root {{
      --canvas: #FAF9F6;
      --surface: #FFFFFF;
      --ink: #1C2120;
      --ink-2: #5C6562;
      --muted: #848D8A;
      --border: #E3E0D8;
      --accent: #1F5E4B;
      --accent-soft: rgba(31, 94, 75, 0.1);
      --serif: Georgia, "Iowan Old Style", "Palatino Linotype", "Noto Serif CJK SC", "Hiragino Mincho ProN", serif;
      --sans: -apple-system, BlinkMacSystemFont, "Segoe UI Variable", "Segoe UI", "Noto Sans", "PingFang SC", "Hiragino Sans", sans-serif;
      --mono: ui-monospace, "Cascadia Code", "SFMono-Regular", Menlo, Consolas, monospace;
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      padding: 40px 20px 64px;
      background: var(--canvas);
      color: var(--ink);
      font-family: var(--sans);
      font-size: 15px;
      line-height: 1.7;
    }}
    main {{
      max-width: 68ch;
      margin: 0 auto;
    }}
    .doc-header {{
      border-bottom: 1px solid var(--border);
      padding-bottom: 20px;
      margin-bottom: 28px;
    }}
    .brand {{
      font-size: 12px;
      letter-spacing: 0.04em;
      text-transform: uppercase;
      color: var(--accent);
      font-weight: 600;
      margin-bottom: 8px;
    }}
    h1 {{
      font-family: var(--serif);
      font-size: 2rem;
      line-height: 1.2;
      font-weight: 500;
      margin: 0 0 16px;
      letter-spacing: -0.02em;
    }}
    h2 {{
      font-family: var(--serif);
      font-size: 1.3rem;
      font-weight: 500;
      margin: 28px 0 10px;
      padding-bottom: 4px;
      border-bottom: 1px solid var(--border);
    }}
    h3 {{
      font-family: var(--serif);
      font-size: 1.08rem;
      font-weight: 500;
      margin: 20px 0 8px;
    }}
    h4 {{
      font-size: 0.95rem;
      font-weight: 600;
      margin: 16px 0 6px;
    }}
    .meta-grid {{
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
      gap: 10px 18px;
      margin: 0;
      font-size: 13px;
    }}
    .meta-grid dt {{
      color: var(--muted);
      font-size: 11px;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      margin-bottom: 2px;
    }}
    .meta-grid dd {{
      margin: 0;
      color: var(--ink-2);
    }}
    .mono, .ts-chip, code {{
      font-family: var(--mono);
      font-variant-numeric: tabular-nums;
    }}
    .ts-chip {{
      display: inline-block;
      font-size: 0.8em;
      padding: 0 6px;
      border-radius: 999px;
      background: var(--accent-soft);
      color: var(--accent);
    }}
    .badge-local {{
      display: inline-block;
      padding: 1px 8px;
      border-radius: 999px;
      background: var(--accent-soft);
      color: var(--accent);
      font-size: 12px;
      font-weight: 500;
    }}
    .tag {{
      display: inline-block;
      padding: 0 7px;
      border-radius: 999px;
      border: 1px solid var(--border);
      font-size: 11.5px;
      background: var(--surface);
    }}
    p {{ margin: 0.65em 0; }}
    ul, ol {{ margin: 0.6em 0 0.9em; padding-left: 1.4em; }}
    li {{ margin: 0.3em 0; }}
    ul.checklist, ul.bookmarks, ul.transcript {{
      list-style: none;
      padding-left: 0;
    }}
    .task-item {{
      display: flex;
      align-items: flex-start;
      gap: 8px;
    }}
    .task-item input {{ margin-top: 5px; accent-color: var(--accent); }}
    .task-item.is-done span {{ color: var(--muted); text-decoration: line-through; }}
    .muted {{ color: var(--muted); font-size: 0.9em; }}
    a {{ color: var(--accent); text-decoration: underline; text-underline-offset: 2px; }}
    blockquote {{
      border-left: 2px solid var(--accent);
      margin: 0.9em 0;
      padding: 0.2em 0 0.2em 1em;
      color: var(--ink-2);
    }}
    code {{
      background: rgba(28, 33, 32, 0.06);
      padding: 0.1em 0.35em;
      border-radius: 4px;
      font-size: 0.88em;
    }}
    pre {{
      background: var(--surface);
      border: 1px solid var(--border);
      border-radius: 8px;
      padding: 12px 14px;
      overflow-x: auto;
    }}
    pre code {{ background: none; padding: 0; }}
    table {{
      width: 100%;
      border-collapse: collapse;
      margin: 12px 0;
      font-size: 14px;
    }}
    th, td {{
      border: 1px solid var(--border);
      padding: 6px 10px;
      text-align: left;
    }}
    th {{ background: var(--surface); font-weight: 600; }}
    hr {{ border: none; border-top: 1px solid var(--border); margin: 22px 0; }}
    @media print {{
      @page {{ margin: 16mm 18mm; }}
      body {{ background: #FFFFFF; padding: 0; }}
      h1, h2, h3 {{ break-after: avoid; page-break-after: avoid; }}
      section, li, blockquote, pre, tr {{ break-inside: avoid; page-break-inside: avoid; }}
    }}
  </style>
</head>
<body>
  <main>
    {body}
  </main>
</body>
</html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{MeetingBookmark, Speaker, TranscriptSegment};

    #[test]
    fn renders_markdown_with_frontmatter_and_speakers() {
        let detail = MeetingDetail {
            id: "m1".into(),
            title: "Architecture Sync".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 185,
            status: "ready".into(),
            audio_path: None,
            local_only: true,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "- Check latency".into(),
            enhanced_notes: "## Overview\nWe reviewed latency.".into(),
            source_type: "live".into(),
            tags: vec!["eng".into()],
            folder_id: None,
            is_pinned: false,
            speakers: vec![Speaker {
                id: "s1".into(),
                meeting_id: "m1".into(),
                speaker_key: "you".into(),
                display_name: "Alex".into(),
                color: "#1F5E4B".into(),
                suggested_speaker_name: None,
                suggested_confidence: None,
            }],
            segments: vec![TranscriptSegment {
                id: "seg1".into(),
                meeting_id: "m1".into(),
                channel: "mic".into(),
                speaker_key: "you".into(),
                start_ms: 65_000,
                end_ms: 68_000,
                text: "Latency looks good.".into(),
                is_final: true,
                pass: "final".into(),
            }],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };

        let md = render_meeting_markdown(&detail);
        assert!(md.contains("local_only: true"));
        assert!(md.contains("# Architecture Sync"));
        assert!(md.contains("**[01:05]** **Alex:** Latency looks good."));
    }

    #[test]
    fn obsidian_sync_removes_previous_file_on_title_rename() {
        let tmp = std::env::temp_dir().join("folio_test_obsidian_rename");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut detail = MeetingDetail {
            id: "m1".into(),
            title: "Meeting Dec 16, 10:00".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 60,
            status: "ready".into(),
            audio_path: None,
            local_only: true,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "".into(),
            enhanced_notes: "## Overview\nQuick sync.".into(),
            source_type: "live".into(),
            tags: vec![],
            folder_id: None,
            is_pinned: false,
            speakers: vec![],
            segments: vec![],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };

        let vault = tmp.to_string_lossy().to_string();
        let old_path = sync_to_obsidian(&detail, &vault).unwrap().unwrap();
        assert!(old_path.is_file());

        let prev_title = detail.title.clone();
        detail.title = "Release Readiness Sync".into();
        let new_path = sync_to_obsidian_with_previous_title(&detail, &vault, Some(&prev_title))
            .unwrap()
            .unwrap();

        assert!(!old_path.exists());
        assert!(new_path.is_file());
        let contents = std::fs::read_to_string(&new_path).unwrap();
        assert!(contents.contains("# Release Readiness Sync"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn obsidian_sync_rejects_symlink_target_and_traversal() {
        let tmp = std::env::temp_dir().join(format!("folio-obsidian-sec-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let detail = MeetingDetail {
            id: "m-sec".into(),
            title: "Vault Test".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 60,
            status: "ready".into(),
            audio_path: None,
            local_only: true,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "".into(),
            enhanced_notes: "Safe notes".into(),
            source_type: "live".into(),
            tags: vec![],
            folder_id: None,
            is_pinned: false,
            speakers: vec![],
            segments: vec![],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };

        let traversal = tmp.join("sub").join("..").to_string_lossy().to_string();
        assert!(sync_to_obsidian(&detail, &traversal).is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let victim = tmp.join("victim.txt");
            std::fs::write(&victim, "keep").unwrap();
            let note_target =
                obsidian_note_path(&detail.created_at, &detail.title, &tmp.to_string_lossy());
            symlink(&victim, &note_target).unwrap();
            assert!(sync_to_obsidian(&detail, &tmp.to_string_lossy()).is_err());
            assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn renders_action_items_checklist() {
        assert_eq!(render_action_items_checklist(&[]), "");

        let items = vec![
            ActionItem {
                id: "a1".into(),
                meeting_id: "m1".into(),
                title: "Send pricing page".into(),
                owner_speaker_key: Some("remote_0".into()),
                owner_name: Some("Elena".into()),
                due_date: Some("2026-12-24".into()),
                status: "open".into(),
                evidence_start_ms: Some(252_000),
                source: "llm".into(),
                created_at: "".into(),
                updated_at: "".into(),
            },
            ActionItem {
                id: "a2".into(),
                meeting_id: "m1".into(),
                title: "Book venue".into(),
                owner_speaker_key: None,
                owner_name: None,
                due_date: None,
                status: "done".into(),
                evidence_start_ms: None,
                source: "user".into(),
                created_at: "".into(),
                updated_at: "".into(),
            },
            ActionItem {
                id: "a3".into(),
                meeting_id: "m1".into(),
                title: "Dropped task".into(),
                owner_speaker_key: None,
                owner_name: None,
                due_date: None,
                status: "dropped".into(),
                evidence_start_ms: None,
                source: "user".into(),
                created_at: "".into(),
                updated_at: "".into(),
            },
        ];
        assert_eq!(
            render_action_items_checklist(&items),
            "## Action Items\n\n- [ ] **Elena:** Send pricing page (due 2026-12-24) [04:12]\n- [x] Book venue\n\n"
        );
    }

    #[test]
    fn renders_editorial_html_escaping_xss_and_excluding_dropped_items() {
        let detail = MeetingDetail {
            id: "m1".into(),
            title: "Sync <script>alert(1)</script>".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 185,
            status: "ready".into(),
            audio_path: None,
            local_only: true,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "- Rough note [00:42]".into(),
            enhanced_notes: "## Summary\nSee [bad](javascript:alert(1)) and [good](https://example.com) [01:05].\n\n## Action Items\n- Old prose bullet\n\n## Risks\nNone."
                .into(),
            source_type: "live".into(),
            tags: vec!["eng".into()],
            folder_id: None,
            is_pinned: false,
            speakers: vec![Speaker {
                id: "s1".into(),
                meeting_id: "m1".into(),
                speaker_key: "you".into(),
                display_name: "Alex".into(),
                color: "#1F5E4B".into(),
                suggested_speaker_name: None,
                suggested_confidence: None,
            }],
            segments: vec![TranscriptSegment {
                id: "seg1".into(),
                meeting_id: "m1".into(),
                channel: "mic".into(),
                speaker_key: "you".into(),
                start_ms: 65_000,
                end_ms: 68_000,
                text: "<img src=x onerror=alert(2)> Hello".into(),
                is_final: true,
                pass: "final".into(),
            }],
            qa_messages: vec![],
            action_items: vec![
                ActionItem {
                    id: "a1".into(),
                    meeting_id: "m1".into(),
                    title: "Keep task".into(),
                    owner_speaker_key: None,
                    owner_name: Some("Alex".into()),
                    due_date: Some("2026-12-31".into()),
                    status: "open".into(),
                    evidence_start_ms: Some(65_000),
                    source: "llm".into(),
                    created_at: "".into(),
                    updated_at: "".into(),
                },
                ActionItem {
                    id: "a2".into(),
                    meeting_id: "m1".into(),
                    title: "Dropped secret task".into(),
                    owner_speaker_key: None,
                    owner_name: None,
                    due_date: None,
                    status: "dropped".into(),
                    evidence_start_ms: None,
                    source: "user".into(),
                    created_at: "".into(),
                    updated_at: "".into(),
                },
            ],
            calendar_event_id: None,
            bookmarks: vec![MeetingBookmark {
                id: "b1".into(),
                meeting_id: "m1".into(),
                timestamp_ms: 42_000,
                label: "Pricing pivot".into(),
                created_at: "".into(),
            }],
        };

        let html = render_meeting_html(&detail, true);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("href=\"javascript:"));
        assert!(html.contains("href=\"https://example.com\""));
        assert!(!html.contains("<img src=x"));
        assert!(html.contains("&lt;img src=x onerror=alert(2)&gt;"));
        assert!(!html.contains("Old prose bullet"));
        assert!(html.contains("Keep task"));
        assert!(!html.contains("Dropped secret task"));
        assert!(html.contains("Pricing pivot"));
        assert!(html.contains("@media print"));
        assert!(html.contains("Local only"));
        assert!(!html.contains("fonts.googleapis.com"));

        let html_no_tx = render_meeting_html(&detail, false);
        assert!(!html_no_tx.contains("<h2>Transcript</h2>"));
        assert!(!html_no_tx.contains("onerror=alert(2)"));
    }

    #[test]
    fn renders_srt_vtt_and_txt_transcript_exports() {
        let detail = MeetingDetail {
            id: "m1".into(),
            title: "Subtitles Check".into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 3725,
            status: "ready".into(),
            audio_path: None,
            local_only: false,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: "".into(),
            enhanced_notes: "".into(),
            source_type: "live".into(),
            tags: vec![],
            folder_id: None,
            is_pinned: false,
            speakers: vec![Speaker {
                id: "s1".into(),
                meeting_id: "m1".into(),
                speaker_key: "remote_0".into(),
                display_name: "Elena".into(),
                color: "#3B6E8C".into(),
                suggested_speaker_name: None,
                suggested_confidence: None,
            }],
            segments: vec![
                TranscriptSegment {
                    id: "seg1".into(),
                    meeting_id: "m1".into(),
                    channel: "system".into(),
                    speaker_key: "remote_0".into(),
                    start_ms: 3_725_045,
                    end_ms: 3_725_100, // shorter than 500ms -> clamped to +500ms
                    text: "Line one\nline two --> arrow".into(),
                    is_final: true,
                    pass: "final".into(),
                },
                TranscriptSegment {
                    id: "seg2".into(),
                    meeting_id: "m1".into(),
                    channel: "mic".into(),
                    speaker_key: "you".into(),
                    start_ms: 3_726_000,
                    end_ms: 3_729_250,
                    text: "   ".into(), // empty skipped
                    is_final: true,
                    pass: "final".into(),
                },
                TranscriptSegment {
                    id: "seg3".into(),
                    meeting_id: "m1".into(),
                    channel: "mic".into(),
                    speaker_key: "you".into(),
                    start_ms: 3_730_000,
                    end_ms: 3_733_500,
                    text: "Got it.".into(),
                    is_final: true,
                    pass: "final".into(),
                },
            ],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };

        let srt = render_transcript_srt(&detail);
        assert_eq!(
            srt,
            "1\n01:02:05,045 --> 01:02:05,545\nElena: Line one line two --> arrow\n\n\
             2\n01:02:10,000 --> 01:02:13,500\nyou: Got it.\n\n"
        );

        let vtt = render_transcript_vtt(&detail);
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(
            vtt.contains("01:02:05.045 --> 01:02:05.545\nElena: Line one line two -> arrow\n\n")
        );
        assert!(vtt.contains("01:02:10.000 --> 01:02:13.500\nyou: Got it.\n\n"));

        let txt = render_transcript_txt(&detail);
        assert!(txt.starts_with("Subtitles Check\nDate: 2026-12-16T10:00:00Z\nDuration: 1h 2m\n\n"));
        assert!(txt.contains("[01:02:05] Elena: Line one line two --> arrow\n"));
        assert!(txt.contains("[01:02:10] you: Got it.\n"));
    }

    fn make_temp_export_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("folio-export-test-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validate_and_write_export_accepts_allowed_extensions_and_overwrites_regular_file() {
        let dir = make_temp_export_dir("valid");
        let srt = dir.join("notes.srt");
        let vtt = dir.join("CAPTIONS.VTT");

        let written_srt = write_validated_export_file(&srt, &["srt"], b"first").unwrap();
        assert_eq!(std::fs::read_to_string(&written_srt).unwrap(), "first");

        let overwritten = write_validated_export_file(&srt, &["srt"], b"second").unwrap();
        assert_eq!(std::fs::read_to_string(&overwritten).unwrap(), "second");

        let written_vtt = write_validated_export_file(&vtt, &["vtt"], b"WEBVTT\n\n").unwrap();
        assert_eq!(std::fs::read_to_string(&written_vtt).unwrap(), "WEBVTT\n\n");

        // No leftover temp files
        let entries: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!entries
            .iter()
            .any(|name| name.starts_with(".folio-export-")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_and_write_export_rejects_bad_extensions_traversal_and_dirs() {
        let dir = make_temp_export_dir("reject");
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let dir_as_srt = dir.join("dir.srt");
        std::fs::create_dir_all(&dir_as_srt).unwrap();

        let bad_paths = [
            dir.join(".zshrc"),
            dir.join("agent.plist"),
            dir.join("run.sh"),
            dir.join("noext"),
            dir.join(".srt"),
            dir.join("wrong.txt"),
            sub.join("..").join("escape.srt"),
            PathBuf::from("relative.srt"),
            dir.join("missing-parent").join("notes.srt"),
            dir_as_srt,
        ];

        for bad in &bad_paths {
            assert!(
                validate_export_target_path(bad, &["srt"]).is_err(),
                "expected rejection for {}",
                bad.display()
            );
            assert!(
                write_validated_export_file(bad, &["srt"], b"payload").is_err(),
                "expected write rejection for {}",
                bad.display()
            );
        }
        assert_eq!(sanitize_filename(".."), "Untitled Meeting");
        assert_eq!(sanitize_filename("  ...notes...  "), "notes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn validate_and_write_export_rejects_symlinks_including_dangling() {
        use std::os::unix::fs::symlink;

        let dir = make_temp_export_dir("symlink");
        let victim = dir.join("victim.txt");
        std::fs::write(&victim, "original").unwrap();

        let live_link = dir.join("live.srt");
        symlink(&victim, &live_link).unwrap();
        assert!(write_validated_export_file(&live_link, &["srt"], b"overwritten").is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "original");

        let dangling_target = dir.join("should-not-exist.txt");
        let dangling_link = dir.join("dangling.srt");
        symlink(&dangling_target, &dangling_link).unwrap();
        assert!(write_validated_export_file(&dangling_link, &["srt"], b"created").is_err());
        assert!(!dangling_target.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_validated_export_file_copies_wav_and_rejects_bad_targets() {
        let dir = make_temp_export_dir("copy");
        let src = dir.join("source.wav");
        let dst = dir.join("copied.wav");
        std::fs::write(&src, b"RIFFdemo").unwrap();

        let copied = copy_validated_export_file(&src, &dst, &["wav"]).unwrap();
        assert_eq!(std::fs::read(&copied).unwrap(), b"RIFFdemo");

        // Same-file copy is a safe no-op
        copy_validated_export_file(&src, &src, &["wav"]).unwrap();
        assert_eq!(std::fs::read(&src).unwrap(), b"RIFFdemo");

        // Disallowed extension rejected
        let bad_ext = dir.join("evil.plist");
        assert!(copy_validated_export_file(&src, &bad_ext, &["wav"]).is_err());
        assert!(!bad_ext.exists());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let victim = dir.join("victim.wav");
            std::fs::write(&victim, b"keep").unwrap();
            let link = dir.join("link.wav");
            symlink(&victim, &link).unwrap();
            assert!(copy_validated_export_file(&src, &link, &["wav"]).is_err());
            assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_validated_meetings_zip_deduping_names_and_rejecting_bad_targets() {
        use std::io::Read;

        let dir = make_temp_export_dir("zip-bundle");
        let make_meeting = |id: &str, title: &str, notes: &str| MeetingDetail {
            id: id.into(),
            title: title.into(),
            created_at: "2026-12-16T10:00:00Z".into(),
            updated_at: "2026-12-16T10:30:00Z".into(),
            duration_secs: 90,
            status: "ready".into(),
            audio_path: None,
            local_only: true,
            language: "auto".into(),
            summary_language: "same".into(),
            template_id: "tpl-general".into(),
            manual_notes: notes.into(),
            enhanced_notes: format!("## Summary\n{notes}"),
            source_type: "live".into(),
            tags: vec!["eng".into()],
            folder_id: None,
            is_pinned: true,
            speakers: vec![],
            segments: vec![TranscriptSegment {
                id: format!("seg-{id}"),
                meeting_id: id.into(),
                channel: "mic".into(),
                speaker_key: "you".into(),
                start_ms: 1_000,
                end_ms: 2_000,
                text: format!("Spoken in {id}"),
                is_final: true,
                pass: "final".into(),
            }],
            qa_messages: vec![],
            action_items: vec![],
            calendar_event_id: None,
            bookmarks: vec![],
        };

        let meetings = vec![
            make_meeting("m1", "Weekly Sync", "First meeting notes"),
            make_meeting("m2", "Weekly Sync", "Second meeting notes"),
        ];

        // Markdown zip with duplicate-title disambiguation
        let md_zip = dir.join("notes-md.zip");
        let count = write_validated_meetings_zip(&meetings, &md_zip, "markdown", true).unwrap();
        assert_eq!(count, 2);
        {
            let file = std::fs::File::open(&md_zip).unwrap();
            let mut archive = zip::ZipArchive::new(file).unwrap();
            assert_eq!(archive.len(), 2);
            let mut names = Vec::new();
            let mut contents = Vec::new();
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i).unwrap();
                names.push(entry.name().to_string());
                let mut body = String::new();
                entry.read_to_string(&mut body).unwrap();
                contents.push(body);
            }
            assert_eq!(
                names,
                vec!["2026-12-16 Weekly Sync.md", "2026-12-16 Weekly Sync (2).md"]
            );
            assert!(contents[0].contains("First meeting notes"));
            assert!(contents[1].contains("Second meeting notes"));
        }

        // HTML zip respecting include_transcript = false
        let html_zip = dir.join("notes-html.zip");
        assert_eq!(
            write_validated_meetings_zip(&meetings, &html_zip, "html", false).unwrap(),
            2
        );
        {
            let file = std::fs::File::open(&html_zip).unwrap();
            let mut archive = zip::ZipArchive::new(file).unwrap();
            let mut entry = archive.by_name("2026-12-16 Weekly Sync.html").unwrap();
            let mut body = String::new();
            entry.read_to_string(&mut body).unwrap();
            assert!(body.contains("First meeting notes"));
            assert!(!body.contains("Spoken in m1"));
        }

        // Bad extension, traversal, and empty input rejected
        let bad_ext = dir.join("bundle.md");
        assert!(write_validated_meetings_zip(&meetings, &bad_ext, "markdown", true).is_err());
        assert!(!bad_ext.exists());

        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let traversal = sub.join("..").join("escape.zip");
        assert!(write_validated_meetings_zip(&meetings, &traversal, "markdown", true).is_err());
        assert!(
            write_validated_meetings_zip(&[], &dir.join("empty.zip"), "markdown", true).is_err()
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let victim = dir.join("victim.zip");
            std::fs::write(&victim, b"keep").unwrap();
            let link = dir.join("link.zip");
            symlink(&victim, &link).unwrap();
            assert!(write_validated_meetings_zip(&meetings, &link, "markdown", true).is_err());
            assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
