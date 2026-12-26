use crate::{error, lock, Result, Store};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::Path;
use tauri::State;

pub fn backup_before_upgrade(db: &Connection, dir: &Path) -> rusqlite::Result<()> {
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if matches!(version, 1 | 2) {
        let path = dir.join(format!("workspace-v{version}-{}.db", uuid::Uuid::new_v4()));
        db.execute("VACUUM INTO ?1", [path.to_string_lossy().as_ref()])?;
        let backup =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let check: String = backup.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(rusqlite::Error::InvalidQuery);
        }
    }
    Ok(())
}

#[derive(Serialize)]
pub struct DeletedPage {
    id: String,
    title: String,
    notebook: String,
    archived: bool,
    deleted_at: String,
    revision: i64,
}

fn trash(db: &Connection) -> Result<Vec<DeletedPage>> {
    let mut stmt = db
        .prepare(
            "SELECT p.id,p.title,b.name,b.deleted_at IS NOT NULL,p.deleted_at,p.revision
         FROM pages p JOIN books b ON b.id=p.book_id WHERE p.deleted_at IS NOT NULL
         ORDER BY p.deleted_at DESC,p.rowid DESC",
        )
        .map_err(error)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(DeletedPage {
                id: r.get(0)?,
                title: r.get(1)?,
                notebook: r.get(2)?,
                archived: r.get(3)?,
                deleted_at: r.get(4)?,
                revision: r.get(5)?,
            })
        })
        .map_err(error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(error)
}

#[tauri::command]
pub fn list_deleted(db: State<Store>) -> Result<Vec<DeletedPage>> {
    let conn = lock(&db)?;
    trash(&conn)
}

pub(crate) fn change_page(db: &Connection, id: &str, revision: i64, deleted: bool) -> Result<()> {
    let count = db.execute(
        "UPDATE pages SET deleted_at=CASE WHEN ?3 THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') ELSE NULL END,
         updated_at=CURRENT_TIMESTAMP,revision=revision+1
         WHERE id=?1 AND revision=?2 AND (deleted_at IS NOT NULL)<>?3
         AND book_id IN (SELECT id FROM books WHERE deleted_at IS NULL)",
        params![id, revision, deleted]
    ).map_err(error)?;
    if count == 0 {
        return Err("The page or notebook changed. Reopen it and try again.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn set_page_deleted(db: State<Store>, id: String, revision: i64, deleted: bool) -> Result<()> {
    let conn = lock(&db)?;
    change_page(&conn, &id, revision, deleted)
}

#[derive(Serialize)]
pub struct Capture {
    body: String,
    created_at: String,
}

fn capture(db: &Connection, body: &str) -> Result<()> {
    let text = body.trim();
    if text.is_empty() || text.chars().count() > 10_000 || text.contains('\0') {
        return Err("Enter a note of 1–10,000 characters.".into());
    }
    db.execute("INSERT INTO quick_notes(body) VALUES (?1)", [text])
        .map_err(error)?;
    Ok(())
}

#[tauri::command]
pub fn quick_capture(db: State<Store>, body: String) -> Result<()> {
    let conn = lock(&db)?;
    capture(&conn, &body)
}

fn captures(db: &Connection, offset: u32) -> Result<Vec<Capture>> {
    let mut stmt = db.prepare(
        "SELECT body,created_at FROM quick_notes ORDER BY created_at DESC,id DESC LIMIT 101 OFFSET ?1"
    ).map_err(error)?;
    let rows = stmt
        .query_map([offset], |r| {
            Ok(Capture {
                body: r.get(0)?,
                created_at: r.get(1)?,
            })
        })
        .map_err(error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(error)
}

#[tauri::command]
pub fn list_captures(db: State<Store>, offset: u32) -> Result<Vec<Capture>> {
    let conn = lock(&db)?;
    captures(&conn, offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{initialize, insert_page, library, read, set_archived, update};

    #[test]
    fn deleted_pages_keep_content_and_require_current_revision_and_active_book() {
        let mut db = Connection::open_in_memory().unwrap();
        initialize(&mut db).unwrap();
        let book = &library(&db).unwrap()[0].id;
        let id = insert_page(&db, book, "Test", "Keep").unwrap();
        assert!(change_page(&db, &id, 0, true).is_err());
        change_page(&db, &id, 1, true).unwrap();
        assert_eq!(library(&db).unwrap()[0].pages, 1);
        assert!(read(&db, &id).is_err());
        assert!(update(&db, &id, "Other", "Changed", 2).is_err());
        set_archived(&db, book, true).unwrap();
        assert!(trash(&db).unwrap()[0].archived);
        assert!(change_page(&db, &id, 2, false).is_err());
        set_archived(&db, book, false).unwrap();
        change_page(&db, &id, 2, false).unwrap();
        assert!(trash(&db).unwrap().is_empty());
        assert_eq!(read(&db, &id).unwrap().content, "Keep");
        assert_eq!(read(&db, &id).unwrap().revision, 3);
    }

    #[test]
    fn migrate_v2_with_backup_and_reopen_logger_in_stable_time_order() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("workspace.db");
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("../migrations/001.sql"))
            .unwrap();
        db.execute_batch(include_str!("../migrations/002.sql"))
            .unwrap();
        db.execute("INSERT INTO books(id,name) VALUES ('b','My notes')", [])
            .unwrap();
        backup_before_upgrade(&db, &dir).unwrap();
        initialize(&mut db).unwrap();
        assert!(capture(&db, " ").is_err());
        assert!(capture(&db, &"x".repeat(10001)).is_err());
        for body in ["One", "Two", "  Three\nlines  "] {
            capture(&db, body).unwrap();
        }
        db.execute("UPDATE quick_notes SET created_at=CASE WHEN id=1 THEN '2026-03-01' ELSE '2026-02-01' END",[]).unwrap();
        drop(db);
        let mut db = Connection::open(&path).unwrap();
        backup_before_upgrade(&db, &dir).unwrap();
        initialize(&mut db).unwrap();
        assert_eq!(library(&db).unwrap()[0].name, "My notes");
        let rows = captures(&db, 0).unwrap();
        assert_eq!(rows[0].body, "One");
        assert_eq!(rows[1].body, "Three\nlines");
        assert_eq!(captures(&db, 2).unwrap()[0].body, "Two");
        drop(db);
        std::fs::remove_file(path).unwrap();
        let backup = std::fs::read_dir(&dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let old = Connection::open(&backup).unwrap();
        assert_eq!(
            old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(library(&old).unwrap()[0].name, "My notes");
        drop(old);
        std::fs::remove_file(backup).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
