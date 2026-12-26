#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod local;
mod markdown;
mod news;
mod server;

use rusqlite::{params, Connection};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{Manager, State};
use uuid::Uuid;

type Store = Mutex<Connection>;
type Result<T> = std::result::Result<T, String>;

#[derive(Serialize)]
struct Item {
    id: String,
    name: String,
}
#[derive(Serialize)]
struct Book {
    id: String,
    name: String,
    pages: i64,
    archived: bool,
    // None means no binding. A disabled archive keeps its original notebook.
    news_enabled: Option<bool>,
}
#[derive(Serialize)]
struct Page {
    id: String,
    title: String,
    content: String,
    revision: i64,
}

fn initialize(db: &mut Connection) -> rusqlite::Result<()> {
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if !(0..=3).contains(&version) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if version == 0 {
        db.execute_batch(include_str!("../migrations/001.sql"))?;
    }
    if version < 2 {
        db.execute_batch(include_str!("../migrations/002.sql"))?;
    }
    if version < 3 {
        db.execute_batch(include_str!("../migrations/003.sql"))?;
    }
    let tx = db.transaction()?;
    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM books)", [], |r| {
        r.get::<_, bool>(0)
    })? {
        let id = Uuid::new_v4().to_string();
        tx.execute("INSERT INTO books(id,name) VALUES (?1,'Personal')", [&id])?;
        tx.execute("INSERT INTO pages(id,book_id,title,content) VALUES (?1,?2,'Welcome',?3)",
            params![Uuid::new_v4().to_string(), id, "# Welcome to Ositium\n\nYour notes are stored on this computer.\n\nChoose **Pages** and **New page** to start writing. Click **Ositium** to return to your notebooks and open **Settings**.\n\nUse **+QS** anywhere to save a quick note in **Logger**."])?;
    }
    tx.commit()
}

fn error(e: rusqlite::Error) -> String {
    format!("Local database error: {e}")
}
fn lock(db: &Store) -> Result<std::sync::MutexGuard<'_, Connection>> {
    db.lock().map_err(|_| "Database unavailable".into())
}
fn name(value: &str, limit: usize) -> Result<&str> {
    let s = value.trim();
    if s.is_empty() || s.chars().count() > limit || s.contains('\0') {
        Err(format!("Enter a name of 1–{limit} characters."))
    } else {
        Ok(s)
    }
}

fn library(db: &Connection) -> Result<Vec<Book>> {
    let mut stmt = db
        .prepare(
            "SELECT b.id, b.name, (SELECT count(*) FROM pages p
            WHERE p.book_id=b.id AND p.deleted_at IS NULL), b.deleted_at IS NOT NULL, n.enabled
         FROM books b LEFT JOIN plugin_bindings n ON n.book_id=b.id AND n.plugin='news'
         ORDER BY b.name COLLATE NOCASE, b.rowid",
        )
        .map_err(error)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Book {
                id: r.get(0)?,
                name: r.get(1)?,
                pages: r.get(2)?,
                archived: r.get(3)?,
                news_enabled: r.get(4)?,
            })
        })
        .map_err(error)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(error)
}

#[tauri::command]
fn list_books(db: State<Store>) -> Result<Vec<Book>> {
    let conn = lock(&db)?;
    library(&conn)
}

fn set_archived(db: &Connection, id: &str, archived: bool) -> Result<()> {
    let n = db
        .execute(
            "UPDATE books SET deleted_at=CASE WHEN ?1 THEN CURRENT_TIMESTAMP ELSE NULL END,
         updated_at=CURRENT_TIMESTAMP WHERE id=?2 AND (deleted_at IS NOT NULL)<>?1",
            params![archived, id],
        )
        .map_err(error)?;
    if n == 0 {
        return Err("Notebook changed elsewhere. Reopen Settings.".into());
    }
    Ok(())
}

#[tauri::command]
fn archive_book(db: State<Store>, id: String, archived: bool) -> Result<()> {
    let conn = lock(&db)?;
    set_archived(&conn, &id, archived)
}

#[tauri::command]
fn list_pages(db: State<Store>, book: String) -> Result<Vec<Item>> {
    let db = lock(&db)?;
    let mut stmt = db
        .prepare(
            "SELECT p.id,p.title FROM pages p JOIN books b ON p.book_id=b.id
         WHERE b.id=?1 AND b.deleted_at IS NULL AND p.deleted_at IS NULL
         ORDER BY p.is_pinned DESC,p.sort_order,p.rowid",
        )
        .map_err(error)?;
    let rows = stmt
        .query_map([book], |r| {
            Ok(Item {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })
        .map_err(error)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(error)
}

#[tauri::command]
fn create(
    db: State<Store>,
    book: Option<String>,
    title: String,
    content: Option<String>,
) -> Result<String> {
    let db = lock(&db)?;
    if let Some(parent) = book {
        return insert_page(&db, &parent, &title, content.as_deref().unwrap_or_default());
    }
    let id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO books(id,name) VALUES (?1,?2)",
        params![id, name(&title, 120)?],
    )
    .map_err(error)?;
    Ok(id)
}

fn insert_page(db: &Connection, parent: &str, title: &str, body: &str) -> Result<String> {
    if body.contains('\0') || body.chars().count() > 1_000_000 {
        return Err("Invalid text or page too long".into());
    }
    let id = Uuid::new_v4().to_string();
    let inserted = db
        .execute(
            "INSERT INTO pages(id,book_id,title,content)
         SELECT ?1,id,?3,?4 FROM books WHERE id=?2 AND deleted_at IS NULL",
            params![id, parent, name(title, 255)?, body],
        )
        .map_err(error)?;
    if inserted == 0 {
        return Err("Notebook unavailable".into());
    }
    Ok(id)
}

#[tauri::command]
fn rename_book(db: State<Store>, id: String, title: String) -> Result<()> {
    let n=lock(&db)?.execute("UPDATE books SET name=?1,updated_at=CURRENT_TIMESTAMP WHERE id=?2 AND deleted_at IS NULL",params![name(&title,120)?,id]).map_err(error)?;
    if n == 0 {
        return Err("Notebook unavailable".into());
    }
    Ok(())
}

fn read(db: &Connection, id: &str) -> Result<Page> {
    db.query_row(
        "SELECT id,title,content,revision FROM pages WHERE id=?1 AND deleted_at IS NULL
         AND book_id IN (SELECT id FROM books WHERE deleted_at IS NULL)",
        [id],
        |r| {
            Ok(Page {
                id: r.get(0)?,
                title: r.get(1)?,
                content: r.get(2)?,
                revision: r.get(3)?,
            })
        },
    )
    .map_err(error)
}
#[tauri::command]
fn open_page(db: State<Store>, id: String) -> Result<Page> {
    let conn = lock(&db)?;
    read(&conn, &id)
}

fn update(db: &Connection, id: &str, title: &str, content: &str, revision: i64) -> Result<i64> {
    if content.contains('\0') || content.chars().count() > 1_000_000 {
        return Err("Invalid text or page exceeds 1,000,000 characters.".into());
    }
    let n=db.execute("UPDATE pages SET title=?1, content=?2, revision=revision+1,updated_at=CURRENT_TIMESTAMP
        WHERE id=?3 AND revision=?4 AND deleted_at IS NULL AND book_id IN (SELECT id FROM books WHERE deleted_at IS NULL)",
        params![name(title,255)?,content,id,revision]).map_err(error)?;
    if n == 0 {
        return Err("Page changed elsewhere. Save a copy to keep your edits.".into());
    }
    Ok(revision + 1)
}
#[tauri::command]
fn save_page(
    db: State<Store>,
    id: String,
    title: String,
    content: String,
    revision: i64,
) -> Result<i64> {
    let conn = lock(&db)?;
    update(&conn, &id, &title, &content, revision)
}

// Keep external navigation outside the webview and never pass a URL to a shell interpreter.
#[tauri::command]
fn open_web_link(url: String) -> Result<()> {
    let url = reqwest::Url::parse(&url).map_err(|_| "Invalid link")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return Err("Only web links without credentials can be opened.".into());
    }
    #[cfg(windows)]
    {
        use std::ptr::null;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let wide: Vec<_> = url.as_str().encode_utf16().chain([0]).collect();
        // SAFETY: the UTF-16 string is NUL terminated and lives through this call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                null(),
                wide.as_ptr(),
                null(),
                null(),
                1,
            )
        };
        if result as isize > 32 {
            return Ok(());
        }
    }
    #[cfg(target_os = "linux")]
    {
        if std::process::Command::new("xdg-open")
            .arg(url.as_str())
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
    }
    Err("Could not open the link in your browser.".into())
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let mut db = Connection::open(dir.join("workspace.db"))?;
            local::backup_before_upgrade(&db, &dir)?;
            initialize(&mut db)?;
            app.manage(Mutex::new(db));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            server::server_check,
            markdown::export_draft,
            server::server_connect,
            server::server_action,
            server::server_disconnect,
            list_books,
            list_pages,
            local::list_deleted,
            local::set_page_deleted,
            local::quick_capture,
            local::list_captures,
            archive_book,
            news::activate_news,
            news::toggle_news,
            news::add_article,
            news::fetch_article,
            news::images::article_image,
            open_web_link,
            news::export_article,
            create,
            rename_book,
            open_page,
            save_page
        ])
        .manage(news::images::Draft::default())
        .manage(server::Server::default())
        .run(tauri::generate_context!())
        .expect("Could not start Ositium");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_and_restore_keep_pages_and_allow_an_empty_library() {
        let mut db = Connection::open_in_memory().unwrap();
        initialize(&mut db).unwrap();
        let first = library(&db).unwrap().remove(0);
        assert_eq!(first.pages, 1);
        let id: String = db
            .query_row("SELECT id FROM pages", [], |r| r.get(0))
            .unwrap();
        let before = read(&db, &id).unwrap();
        set_archived(&db, &first.id, true).unwrap();
        initialize(&mut db).unwrap();
        assert!(library(&db).unwrap().iter().all(|b| b.archived));
        assert!(read(&db, &id).is_err());
        assert!(update(&db, &id, "Other", "Overwrite", 1).is_err());
        set_archived(&db, &first.id, false).unwrap();
        assert_eq!(read(&db, &id).unwrap().content, before.content);
        assert!(!library(&db).unwrap()[0].archived);
    }
    #[test]
    fn persistence_and_conflicts() {
        let path = std::env::temp_dir().join(format!("ositium-{}.db", Uuid::new_v4()));
        let mut db = Connection::open(&path).unwrap();
        initialize(&mut db).unwrap();
        let id: String = db
            .query_row("SELECT id FROM pages", [], |r| r.get(0))
            .unwrap();
        let text = "# A\n\n**Hello** 📝\n";
        assert_eq!(update(&db, &id, " New ", text, 1).unwrap(), 2);
        assert!(update(&db, &id, "Old", "discard", 1).is_err());
        drop(db);
        let mut db = Connection::open(&path).unwrap();
        initialize(&mut db).unwrap();
        let page = read(&db, &id).unwrap();
        assert_eq!(
            (page.title.as_str(), page.content.as_str(), page.revision),
            ("New", text, 2)
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM books", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}
