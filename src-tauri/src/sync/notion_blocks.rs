use serde_json::{json, Value};

const MAX_RICH_TEXT_CHARS: usize = 1900;
const MAX_RICH_TEXT_ITEMS: usize = 95;

#[derive(Clone, Default)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    code: bool,
    strikethrough: bool,
    link: Option<String>,
}

fn split_chunks_char_boundary(s: &str, max_chars: usize) -> Vec<&str> {
    if s.is_empty() {
        return vec![];
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    let mut count = 0usize;
    for (idx, _) in s.char_indices() {
        if idx > start && count >= max_chars {
            chunks.push(&s[start..idx]);
            start = idx;
            count = 0;
        }
        count += 1;
    }
    if start < s.len() {
        chunks.push(&s[start..]);
    }
    chunks
}

fn push_styled_text(out: &mut Vec<Value>, text: &str, style: &InlineStyle) {
    if text.is_empty() {
        return;
    }
    for chunk in split_chunks_char_boundary(text, MAX_RICH_TEXT_CHARS) {
        let mut text_obj = json!({ "content": chunk });
        if let Some(ref url) = style.link {
            text_obj["link"] = json!({ "url": url });
        }
        let mut item = json!({
            "type": "text",
            "text": text_obj,
        });
        if style.bold || style.italic || style.code || style.strikethrough {
            let mut ann = serde_json::Map::new();
            if style.bold {
                ann.insert("bold".into(), Value::Bool(true));
            }
            if style.italic {
                ann.insert("italic".into(), Value::Bool(true));
            }
            if style.code {
                ann.insert("code".into(), Value::Bool(true));
            }
            if style.strikethrough {
                ann.insert("strikethrough".into(), Value::Bool(true));
            }
            item["annotations"] = Value::Object(ann);
        }
        out.push(item);
    }
}

fn find_closing_delim(s: &str, delim: &str) -> Option<usize> {
    let mut idx = 0;
    while idx < s.len() {
        if s[idx..].starts_with(delim) {
            return Some(idx);
        }
        let ch = s[idx..].chars().next()?;
        idx += ch.len_utf8();
    }
    None
}

fn parse_inline_into(input: &str, style: &InlineStyle, out: &mut Vec<Value>) {
    let mut rest = input;
    let mut plain_buf = String::new();

    let flush_plain = |buf: &mut String, out: &mut Vec<Value>| {
        if !buf.is_empty() {
            push_styled_text(out, buf, style);
            buf.clear();
        }
    };

    while !rest.is_empty() {
        // Inline code: `code`
        if let Some(after_tick) = rest.strip_prefix('`') {
            if let Some(end) = find_closing_delim(after_tick, "`") {
                flush_plain(&mut plain_buf, out);
                let inner = &after_tick[..end];
                let mut code_style = style.clone();
                code_style.code = true;
                push_styled_text(out, inner, &code_style);
                rest = &after_tick[end + 1..];
                continue;
            }
        }

        // Bold: **text** or __text__
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = find_closing_delim(after, "**") {
                if end > 0 {
                    flush_plain(&mut plain_buf, out);
                    let mut bold_style = style.clone();
                    bold_style.bold = true;
                    parse_inline_into(&after[..end], &bold_style, out);
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix("__") {
            if let Some(end) = find_closing_delim(after, "__") {
                if end > 0 {
                    flush_plain(&mut plain_buf, out);
                    let mut bold_style = style.clone();
                    bold_style.bold = true;
                    parse_inline_into(&after[..end], &bold_style, out);
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }

        // Strikethrough: ~~text~~
        if let Some(after) = rest.strip_prefix("~~") {
            if let Some(end) = find_closing_delim(after, "~~") {
                if end > 0 {
                    flush_plain(&mut plain_buf, out);
                    let mut strike_style = style.clone();
                    strike_style.strikethrough = true;
                    parse_inline_into(&after[..end], &strike_style, out);
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }

        // Markdown link: [label](https://...)
        if rest.starts_with('[') {
            if let Some(close_bracket) = rest[1..].find(']') {
                let label = &rest[1..1 + close_bracket];
                let after_bracket = &rest[1 + close_bracket + 1..];
                if let Some(after_paren) = after_bracket.strip_prefix('(') {
                    if let Some(close_paren) = after_paren.find(')') {
                        let url = after_paren[..close_paren].trim();
                        if !label.is_empty()
                            && (url.starts_with("https://") || url.starts_with("http://"))
                            && url::Url::parse(url).is_ok()
                        {
                            flush_plain(&mut plain_buf, out);
                            let mut link_style = style.clone();
                            link_style.link = Some(url.to_string());
                            parse_inline_into(label, &link_style, out);
                            rest = &after_paren[close_paren + 1..];
                            continue;
                        }
                    }
                }
            }
        }

        // Italic: *text* (only when not followed by space or *)
        if rest.starts_with('*') && !rest.starts_with("**") {
            let after = &rest[1..];
            if !after.starts_with(' ') {
                if let Some(end) = find_closing_delim(after, "*") {
                    if end > 0 && !after[..end].ends_with(' ') {
                        flush_plain(&mut plain_buf, out);
                        let mut italic_style = style.clone();
                        italic_style.italic = true;
                        parse_inline_into(&after[..end], &italic_style, out);
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        plain_buf.push(ch);
        rest = &rest[ch.len_utf8()..];
    }

    flush_plain(&mut plain_buf, out);
}

pub fn parse_inline_rich_text(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    parse_inline_into(text, &InlineStyle::default(), &mut out);
    if out.is_empty() {
        out.push(json!({
            "type": "text",
            "text": { "content": "" }
        }));
    } else if out.len() > MAX_RICH_TEXT_ITEMS {
        out.truncate(MAX_RICH_TEXT_ITEMS);
    }
    out
}

fn map_notion_code_language(lang: &str) -> &str {
    match lang.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => "rust",
        "ts" | "typescript" => "typescript",
        "js" | "javascript" => "javascript",
        "tsx" | "jsx" => "typescript",
        "py" | "python" => "python",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "bash" | "sh" | "zsh" | "shell" => "bash",
        "powershell" | "ps1" => "powershell",
        "sql" => "sql",
        "html" => "html",
        "css" => "css",
        "markdown" | "md" => "markdown",
        "go" => "go",
        "java" => "java",
        "c" => "c",
        "cpp" | "c++" => "c++",
        _ => "plain text",
    }
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    if trimmed.len() < 3 {
        return false;
    }
    let no_space: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if no_space.len() < 3 {
        return false;
    }
    no_space.chars().all(|c| c == '-')
        || no_space.chars().all(|c| c == '*')
        || no_space.chars().all(|c| c == '_')
}

fn parse_numbered_item(trimmed: &str) -> Option<&str> {
    let mut digits = 0usize;
    for b in trimmed.as_bytes() {
        if b.is_ascii_digit() {
            digits += 1;
        } else {
            break;
        }
    }
    if digits == 0 {
        return None;
    }
    let rest = &trimmed[digits..];
    rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))
}

fn parse_checkbox_item(trimmed: &str) -> Option<(bool, &str)> {
    for prefix in ["- [ ] ", "* [ ] "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return Some((false, rest));
        }
    }
    for prefix in ["- [x] ", "- [X] ", "* [x] ", "* [X] "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return Some((true, rest));
        }
    }
    None
}

fn split_table_cells(line: &str) -> Vec<String> {
    let mut trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix('|') {
        trimmed = rest;
    }
    if let Some(rest) = trimmed.strip_suffix('|') {
        if !rest.ends_with('\\') {
            trimmed = rest;
        }
    }
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            cur.push('|');
        } else if ch == '|' {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn is_table_separator_row(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('|') || !trimmed.contains('-') {
        return false;
    }
    let cells = split_table_cells(trimmed);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let c = cell.trim();
            !c.is_empty()
                && c.chars().any(|ch| ch == '-')
                && c.chars().all(|ch| matches!(ch, '-' | ':'))
        })
}

fn is_table_start(lines: &[&str], idx: usize) -> bool {
    if idx + 1 >= lines.len() {
        return false;
    }
    let header = lines[idx].trim();
    if !header.contains('|') {
        return false;
    }
    let header_cells = split_table_cells(header);
    if header_cells.is_empty() || header_cells.iter().all(|c| c.is_empty()) {
        return false;
    }
    is_table_separator_row(lines[idx + 1])
}

pub fn markdown_to_notion_blocks(md: &str) -> Vec<Value> {
    let normalized = md.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block
        if let Some(fence_rest) = trimmed.strip_prefix("```") {
            let lang = map_notion_code_language(fence_rest);
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() {
                if lines[i].trim().starts_with("```") {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            let code_body = code_lines.join("\n");
            let rich_text: Vec<Value> = if code_body.is_empty() {
                vec![json!({ "type": "text", "text": { "content": "" } })]
            } else {
                split_chunks_char_boundary(&code_body, MAX_RICH_TEXT_CHARS)
                    .into_iter()
                    .take(MAX_RICH_TEXT_ITEMS)
                    .map(|c| json!({ "type": "text", "text": { "content": c } }))
                    .collect()
            };
            blocks.push(json!({
                "object": "block",
                "type": "code",
                "code": {
                    "rich_text": rich_text,
                    "language": lang
                }
            }));
            continue;
        }

        // Horizontal rule
        if is_horizontal_rule(trimmed) {
            blocks.push(json!({
                "object": "block",
                "type": "divider",
                "divider": {}
            }));
            i += 1;
            continue;
        }

        // Headings
        if let Some(rest) = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("#### "))
        {
            blocks.push(json!({
                "object": "block",
                "type": "heading_3",
                "heading_3": { "rich_text": parse_inline_rich_text(rest.trim()) }
            }));
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("## ") {
            blocks.push(json!({
                "object": "block",
                "type": "heading_2",
                "heading_2": { "rich_text": parse_inline_rich_text(rest.trim()) }
            }));
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# ") {
            blocks.push(json!({
                "object": "block",
                "type": "heading_1",
                "heading_1": { "rich_text": parse_inline_rich_text(rest.trim()) }
            }));
            i += 1;
            continue;
        }

        // Checkbox / to-do
        if let Some((checked, body)) = parse_checkbox_item(trimmed) {
            blocks.push(json!({
                "object": "block",
                "type": "to_do",
                "to_do": {
                    "rich_text": parse_inline_rich_text(body.trim()),
                    "checked": checked
                }
            }));
            i += 1;
            continue;
        }

        // Bulleted list item
        if let Some(body) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(json!({
                "object": "block",
                "type": "bulleted_list_item",
                "bulleted_list_item": {
                    "rich_text": parse_inline_rich_text(body.trim())
                }
            }));
            i += 1;
            continue;
        }

        // Numbered list item
        if let Some(body) = parse_numbered_item(trimmed) {
            blocks.push(json!({
                "object": "block",
                "type": "numbered_list_item",
                "numbered_list_item": {
                    "rich_text": parse_inline_rich_text(body.trim())
                }
            }));
            i += 1;
            continue;
        }

        // Blockquote
        if let Some(body) = trimmed.strip_prefix("> ") {
            let mut quote_lines = vec![body.trim()];
            i += 1;
            while i < lines.len() {
                if let Some(next_q) = lines[i].trim().strip_prefix("> ") {
                    quote_lines.push(next_q.trim());
                    i += 1;
                } else {
                    break;
                }
            }
            let combined = quote_lines.join("\n");
            blocks.push(json!({
                "object": "block",
                "type": "quote",
                "quote": {
                    "rich_text": parse_inline_rich_text(&combined)
                }
            }));
            continue;
        }

        // Markdown pipe table
        if is_table_start(&lines, i) {
            let mut raw_rows: Vec<Vec<String>> = vec![split_table_cells(lines[i])];
            i += 2; // Skip header + separator row
            while i < lines.len() {
                let row_trimmed = lines[i].trim();
                if row_trimmed.is_empty() || !row_trimmed.contains('|') {
                    break;
                }
                if !is_table_separator_row(row_trimmed) {
                    raw_rows.push(split_table_cells(row_trimmed));
                }
                i += 1;
            }
            let max_cols = raw_rows.iter().map(|r| r.len()).max().unwrap_or(1);
            let table_width = max_cols.clamp(1, 100);
            let table_rows: Vec<Value> = raw_rows
                .into_iter()
                .map(|mut row| {
                    row.resize(table_width, String::new());
                    row.truncate(table_width);
                    let cells: Vec<Vec<Value>> = row
                        .iter()
                        .map(|cell| parse_inline_rich_text(cell))
                        .collect();
                    json!({
                        "object": "block",
                        "type": "table_row",
                        "table_row": { "cells": cells }
                    })
                })
                .collect();
            for (chunk_idx, chunk) in table_rows.chunks(100).enumerate() {
                blocks.push(json!({
                    "object": "block",
                    "type": "table",
                    "table": {
                        "table_width": table_width,
                        "has_column_header": chunk_idx == 0,
                        "has_row_header": false,
                        "children": chunk
                    }
                }));
            }
            continue;
        }

        // Paragraph: collect contiguous plain lines
        let mut para_lines = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let next_trimmed = lines[i].trim();
            if next_trimmed.is_empty()
                || next_trimmed.starts_with("```")
                || next_trimmed.starts_with('#')
                || next_trimmed.starts_with("- ")
                || next_trimmed.starts_with("* ")
                || next_trimmed.starts_with("> ")
                || is_horizontal_rule(next_trimmed)
                || parse_numbered_item(next_trimmed).is_some()
                || is_table_start(&lines, i)
            {
                break;
            }
            para_lines.push(next_trimmed);
            i += 1;
        }

        let para_text = para_lines.join(" ");
        for chunk in split_chunks_char_boundary(&para_text, MAX_RICH_TEXT_CHARS * 4) {
            blocks.push(json!({
                "object": "block",
                "type": "paragraph",
                "paragraph": {
                    "rich_text": parse_inline_rich_text(chunk)
                }
            }));
        }
    }

    blocks
}

pub fn build_metadata_callout(
    date_label: &str,
    duration: &str,
    template_name: &str,
    speakers: &[String],
    tags: &[String],
) -> Value {
    let mut parts = vec![
        format!("Date: {date_label}"),
        format!("Duration: {duration}"),
    ];
    if !template_name.trim().is_empty() {
        parts.push(format!("Template: {template_name}"));
    }
    if !speakers.is_empty() {
        parts.push(format!("Speakers: {}", speakers.join(", ")));
    }
    if !tags.is_empty() {
        let tag_str: Vec<String> = tags.iter().map(|t| format!("#{t}")).collect();
        parts.push(format!("Tags: {}", tag_str.join(" ")));
    }
    let text = parts.join("  •  ");
    json!({
        "object": "block",
        "type": "callout",
        "callout": {
            "icon": { "type": "emoji", "emoji": "📝" },
            "rich_text": parse_inline_rich_text(&text)
        }
    })
}

/// Removes an LLM-generated `## Action Items` or `### Action Items` section up
/// to the next heading of equal or higher level so structured native Notion
/// `to_do` blocks are not duplicated underneath prose bullets.
pub fn strip_markdown_action_items_section(md: &str) -> String {
    let normalized = md.replace("\r\n", "\n");
    let mut out = Vec::new();
    let mut skip_level: Option<usize> = None;

    for line in normalized.split('\n') {
        let trimmed = line.trim();
        let heading_level = if trimmed.starts_with('#') {
            let count = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&count) && trimmed.as_bytes().get(count) == Some(&b' ') {
                Some((count, trimmed[count + 1..].trim()))
            } else {
                None
            }
        } else {
            None
        };

        if let Some(level) = skip_level {
            if let Some((next_level, _)) = heading_level {
                if next_level <= level {
                    skip_level = None;
                    out.push(line);
                }
            }
            continue;
        }

        if let Some((level, title)) = heading_level {
            let norm = title
                .trim_matches(|c: char| !c.is_alphanumeric() && !c.is_whitespace())
                .to_ascii_lowercase();
            if matches!(norm.as_str(), "action items" | "next steps & action items") && level >= 2 {
                skip_level = Some(level);
                continue;
            }
        }

        out.push(line);
    }

    out.join("\n").trim().to_string()
}

/// Renders structured `ActionItem` rows as native interactive Notion `to_do`
/// blocks (one-way Folio -> Notion), excluding dropped items.
pub fn build_notion_action_items_blocks(items: &[crate::db::ActionItem]) -> Vec<Value> {
    let active: Vec<&crate::db::ActionItem> =
        items.iter().filter(|i| i.status != "dropped").collect();
    if active.is_empty() {
        return Vec::new();
    }

    let mut blocks = vec![json!({
        "object": "block",
        "type": "heading_2",
        "heading_2": {
            "rich_text": parse_inline_rich_text("Action Items")
        }
    })];

    for item in active {
        let mut rich_text = Vec::new();
        if let Some(owner) = item.owner_name.as_deref().map(str::trim) {
            if !owner.is_empty() {
                let bold = InlineStyle {
                    bold: true,
                    ..Default::default()
                };
                push_styled_text(&mut rich_text, &format!("{owner}: "), &bold);
            }
        }
        push_styled_text(&mut rich_text, item.title.trim(), &InlineStyle::default());
        if let Some(due) = item.due_date.as_deref().map(str::trim) {
            if !due.is_empty() {
                push_styled_text(
                    &mut rich_text,
                    &format!(" (due {due})"),
                    &InlineStyle::default(),
                );
            }
        }
        if let Some(ms) = item.evidence_start_ms {
            push_styled_text(&mut rich_text, " ", &InlineStyle::default());
            let code = InlineStyle {
                code: true,
                ..Default::default()
            };
            push_styled_text(
                &mut rich_text,
                &format!("[{}]", crate::export::format_timestamp_ms(ms)),
                &code,
            );
        }
        if rich_text.is_empty() {
            rich_text.push(json!({ "type": "text", "text": { "content": "" } }));
        } else if rich_text.len() > MAX_RICH_TEXT_ITEMS {
            rich_text.truncate(MAX_RICH_TEXT_ITEMS);
        }

        blocks.push(json!({
            "object": "block",
            "type": "to_do",
            "to_do": {
                "rich_text": rich_text,
                "checked": item.status == "done"
            }
        }));
    }

    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_markdown_structures_to_notion_blocks() {
        let md = "\
# Overview
We aligned on **local-first** sync with `whisper.cpp` and [Notion Docs](https://developers.notion.com).

## Action Items
- [ ] Review PR
- [x] Ship *v1*

1. First step
2. Second step

> Privacy first.

---

```rust
fn main() {}
```
";
        let blocks = markdown_to_notion_blocks(md);
        assert_eq!(blocks[0]["type"], "heading_1");
        assert_eq!(blocks[1]["type"], "paragraph");
        let para_rt = blocks[1]["paragraph"]["rich_text"].as_array().unwrap();
        assert!(para_rt.iter().any(|r| r["annotations"]["bold"] == true));
        assert!(para_rt.iter().any(|r| r["annotations"]["code"] == true));
        assert!(para_rt
            .iter()
            .any(|r| r["text"]["link"]["url"] == "https://developers.notion.com"));

        assert_eq!(blocks[2]["type"], "heading_2");
        assert_eq!(blocks[3]["type"], "to_do");
        assert_eq!(blocks[3]["to_do"]["checked"], false);
        assert_eq!(blocks[4]["type"], "to_do");
        assert_eq!(blocks[4]["to_do"]["checked"], true);
        assert_eq!(blocks[5]["type"], "numbered_list_item");
        assert_eq!(blocks[6]["type"], "numbered_list_item");
        assert_eq!(blocks[7]["type"], "quote");
        assert_eq!(blocks[8]["type"], "divider");
        assert_eq!(blocks[9]["type"], "code");
        assert_eq!(blocks[9]["code"]["language"], "rust");
    }

    #[test]
    fn splits_long_rich_text_below_notion_2000_char_limit() {
        let long_text = "a".repeat(4500);
        let rt = parse_inline_rich_text(&long_text);
        assert!(rt.len() >= 3);
        for item in rt {
            let content = item["text"]["content"].as_str().unwrap();
            assert!(content.chars().count() <= 1900);
        }
    }

    #[test]
    fn renders_invalid_markdown_link_urls_as_plain_text() {
        let rt = parse_inline_rich_text(
            "Check [bad link](https://exa mple.com/path) and [good](https://example.com).",
        );
        let links: Vec<&str> = rt
            .iter()
            .filter_map(|item| item["text"]["link"]["url"].as_str())
            .collect();
        assert_eq!(links, vec!["https://example.com"]);
        let joined: String = rt
            .iter()
            .filter_map(|item| item["text"]["content"].as_str())
            .collect();
        assert!(joined.contains("[bad link](https://exa mple.com/path)"));
    }

    #[test]
    fn converts_markdown_tables_with_uniform_width_and_chunks_over_100_rows() {
        let md = "\
Intro line
| Owner | Task | Status |
| :--- | --- | ---: |
| **Alice** | Ship sync | Done |
| Bob | Verify |
";
        let blocks = markdown_to_notion_blocks(md);
        assert_eq!(blocks[0]["type"], "paragraph");
        assert_eq!(blocks[1]["type"], "table");
        assert_eq!(blocks[1]["table"]["table_width"], 3);
        assert_eq!(blocks[1]["table"]["has_column_header"], true);
        let rows = blocks[1]["table"]["children"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        for row in rows {
            assert_eq!(row["type"], "table_row");
            assert_eq!(row["table_row"]["cells"].as_array().unwrap().len(), 3);
        }

        // > 100 rows should split into multiple table blocks with <= 100 children each
        let mut big = String::from("| A | B |\n| --- | --- |\n");
        for n in 0..120 {
            big.push_str(&format!("| row{n} | val{n} |\n"));
        }
        let big_blocks = markdown_to_notion_blocks(&big);
        assert_eq!(big_blocks.len(), 2);
        assert_eq!(big_blocks[0]["table"]["has_column_header"], true);
        assert_eq!(
            big_blocks[0]["table"]["children"].as_array().unwrap().len(),
            100
        );
        assert_eq!(big_blocks[1]["table"]["has_column_header"], false);
        assert_eq!(
            big_blocks[1]["table"]["children"].as_array().unwrap().len(),
            21
        );
    }
}
