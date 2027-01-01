use super::Database;
use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_FOLDER_COLOR: &str = "#1F5E4B";
const MAX_FOLDER_NAME_CHARS: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub color: String,
    pub default_template_id: Option<String>,
    pub meeting_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

fn sanitize_folder_color(raw: Option<String>) -> String {
    let candidate = raw.unwrap_or_default();
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        DEFAULT_FOLDER_COLOR.to_string()
    } else {
        trimmed.to_string()
    }
}

impl Database {
    pub fn list_folders(&self) -> AppResult<Vec<Folder>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare(
                "SELECT f.id, f.name, f.color, f.default_template_id, COUNT(m.id) AS meeting_count, f.created_at, f.updated_at
                 FROM folders f
                 LEFT JOIN meetings m ON m.folder_id = f.id
                 GROUP BY f.id
                 ORDER BY f.name COLLATE NOCASE ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(Folder {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                    default_template_id: r.get(3)?,
                    meeting_count: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn get_folder(&self, id: &str) -> AppResult<Option<Folder>> {
        self.with_read(|conn| {
            let folder = conn
                .query_row(
                    "SELECT f.id, f.name, f.color, f.default_template_id, COUNT(m.id) AS meeting_count, f.created_at, f.updated_at
                     FROM folders f
                     LEFT JOIN meetings m ON m.folder_id = f.id
                     WHERE f.id = ?1
                     GROUP BY f.id",
                    params![id],
                    |r| {
                        Ok(Folder {
                            id: r.get(0)?,
                            name: r.get(1)?,
                            color: r.get(2)?,
                            default_template_id: r.get(3)?,
                            meeting_count: r.get(4)?,
                            created_at: r.get(5)?,
                            updated_at: r.get(6)?,
                        })
                    },
                )
                .optional()?;
            Ok(folder)
        })
    }

    pub fn upsert_folder(
        &self,
        id: Option<String>,
        name: String,
        color: Option<String>,
        default_template_id: Option<String>,
    ) -> AppResult<Folder> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err(AppError::InvalidState(
                "Folder name cannot be empty.".into(),
            ));
        }
        if trimmed_name.chars().count() > MAX_FOLDER_NAME_CHARS {
            return Err(AppError::InvalidState(format!(
                "Folder name cannot exceed {MAX_FOLDER_NAME_CHARS} characters."
            )));
        }
        let target_id = id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let final_color = sanitize_folder_color(color);
        let clean_tpl = default_template_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let now = Utc::now().to_rfc3339();

        self.with_write(|conn| {
            if let Some(tpl_id) = clean_tpl.as_deref() {
                let exists: i64 = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM templates WHERE id = ?1)",
                    params![tpl_id],
                    |r| r.get(0),
                )?;
                if exists == 0 {
                    return Err(AppError::NotFound(format!("Template {tpl_id} not found")));
                }
            }

            let dup: Option<String> = conn
                .query_row(
                    "SELECT id FROM folders WHERE name = ?1 COLLATE NOCASE",
                    params![trimmed_name],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(existing_id) = dup {
                if target_id.as_deref() != Some(existing_id.as_str()) {
                    return Err(AppError::InvalidState(format!(
                        "A folder named \"{trimmed_name}\" already exists."
                    )));
                }
            }

            let fid = if let Some(existing_id) = target_id {
                let updated = conn.execute(
                    "UPDATE folders SET name = ?1, color = ?2, default_template_id = ?3, updated_at = ?4 WHERE id = ?5",
                    params![trimmed_name, final_color, clean_tpl, now, existing_id],
                )?;
                if updated == 0 {
                    return Err(AppError::NotFound(format!("Folder {existing_id} not found")));
                }
                existing_id
            } else {
                let new_id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO folders (id, name, color, default_template_id, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                    params![new_id, trimmed_name, final_color, clean_tpl, now],
                )?;
                new_id
            };

            let folder = conn.query_row(
                "SELECT f.id, f.name, f.color, f.default_template_id, COUNT(m.id) AS meeting_count, f.created_at, f.updated_at
                 FROM folders f
                 LEFT JOIN meetings m ON m.folder_id = f.id
                 WHERE f.id = ?1
                 GROUP BY f.id",
                params![fid],
                |r| {
                    Ok(Folder {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        color: r.get(2)?,
                        default_template_id: r.get(3)?,
                        meeting_count: r.get(4)?,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                    })
                },
            )?;
            Ok(folder)
        })
    }

    pub fn delete_folder(&self, id: &str) -> AppResult<bool> {
        self.with_write(|conn| {
            let deleted = conn.execute("DELETE FROM folders WHERE id = ?1", params![id])?;
            Ok(deleted > 0)
        })
    }
}
