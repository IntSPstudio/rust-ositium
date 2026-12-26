mod extract;
pub mod images;
mod web;

use crate::markdown::{destination, write_file};
use crate::{error, insert_page, lock, name, Result, Store};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Serialize;
use tauri::State;
use uuid::Uuid;

fn activate(db: &mut Connection, title: &str) -> Result<String> {
    let title = name(title, 120)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    if tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM plugin_bindings WHERE plugin='news')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(error)?
    {
        return Err("The archive already has a notebook. Reopen Settings.".into());
    }
    // SQLite NOCASE alone would miss differences such as Ä and ä.
    let key = title.to_lowercase();
    {
        let mut stmt = tx.prepare("SELECT name FROM books").map_err(error)?;
        for existing in stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(error)?
        {
            if existing.map_err(error)?.trim().to_lowercase() == key {
                return Err("That notebook name is already in use. Choose a new name.".into());
            }
        }
    }
    let id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO books(id,name) VALUES (?1,?2)",
        params![id, title],
    )
    .map_err(error)?;
    tx.execute(
        "INSERT INTO plugin_bindings(plugin,book_id,enabled) VALUES ('news',?1,1)",
        [&id],
    )
    .map_err(error)?;
    tx.commit().map_err(error)?;
    Ok(id)
}

#[tauri::command]
pub fn activate_news(db: State<Store>, title: String) -> Result<String> {
    let mut conn = lock(&db)?;
    activate(&mut conn, &title)
}

fn toggle(db: &Connection, book: &str, enabled: bool) -> Result<()> {
    let changed = db
        .execute(
            "UPDATE plugin_bindings SET enabled=?1 WHERE plugin='news' AND book_id=?2
         AND (?1=0 OR EXISTS (SELECT 1 FROM books WHERE id=?2 AND deleted_at IS NULL))",
            params![enabled, book],
        )
        .map_err(error)?;
    if changed == 0 {
        return Err("Restore the linked notebook before enabling the plugin.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn toggle_news(db: State<Store>, book: String, enabled: bool) -> Result<()> {
    let conn = lock(&db)?;
    toggle(&conn, &book, enabled)
}

fn require_archive(db: &Connection, book: &str) -> Result<()> {
    let allowed = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM plugin_bindings n JOIN books b ON b.id=n.book_id
         WHERE n.plugin='news' AND n.enabled=1 AND n.book_id=?1 AND b.deleted_at IS NULL)",
            [book],
            |r| r.get::<_, bool>(0),
        )
        .map_err(error)?;
    if !allowed {
        return Err("Open the active news notebook to archive articles.".into());
    }
    Ok(())
}

fn add_page(
    db: &mut Connection,
    book: &str,
    title: &str,
    content: &str,
    photos: &images::Photos,
) -> Result<String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    require_archive(&tx, book)?;
    let id = insert_page(&tx, book, title, content)?;
    images::save_all(&tx, &id, content, photos)?;
    tx.commit().map_err(error)?;
    Ok(id)
}

#[tauri::command]
pub fn add_article(
    db: State<Store>,
    cache: State<images::Draft>,
    draft: String,
    urls: Vec<String>,
    book: String,
    title: String,
    content: String,
) -> Result<(String, usize)> {
    let photos = cache.selected(&draft, &urls)?;
    let mut conn = lock(&db)?;
    let id = add_page(&mut conn, &book, &title, &content, &photos)?;
    Ok((id, photos.len()))
}

fn check_binding(db: &Store, book: &str) -> Result<()> {
    let conn = lock(db)?;
    require_archive(&conn, book)
}

#[derive(Serialize, Debug)]
pub struct Article {
    draft: String,
    title: String,
    markdown: String,
    warning: Option<String>,
}

#[tauri::command]
pub async fn fetch_article(
    db: State<'_, Store>,
    cache: State<'_, images::Draft>,
    book: String,
    url: String,
) -> Result<Article> {
    check_binding(&db, &book)?;
    let article = tauri::async_runtime::spawn_blocking(move || web::fetch(&url))
        .await
        .map_err(|_| "Could not read the article.".to_owned())??;
    cache.start(&article.draft)?;
    Ok(article)
}

fn filename(title: &str) -> String {
    let safe: String = title
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .take(75)
        .collect();
    let name = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        "Article.md".into()
    } else {
        format!("News - {name}.md")
    }
}

#[tauri::command]
pub async fn export_article(
    db: State<'_, Store>,
    cache: State<'_, images::Draft>,
    draft: String,
    urls: Vec<String>,
    book: String,
    title: String,
    markdown: String,
) -> Result<Option<(String, usize)>> {
    check_binding(&db, &book)?;
    if markdown.trim().is_empty() || markdown.chars().count() > 1_000_000 {
        return Err("Enter between 1 and 1,000,000 characters.".into());
    }
    let Some(path) = destination("Save article as Markdown", &filename(&title)).await else {
        return Ok(None);
    };
    check_binding(&db, &book)?;
    let photos = cache.selected(&draft, &urls)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (markdown, count) = images::embed(&markdown, &photos);
        write_file(&path, &markdown)?;
        Ok(Some((path.display().to_string(), count)))
    })
    .await
    .map_err(|_| "Could not write the file.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_workspace_does_not_assign_a_book_or_move_pages() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../../migrations/001.sql"))
            .unwrap();
        db.execute(
            "INSERT INTO books(id,name) VALUES ('old','Sää'),('hidden','News')",
            [],
        )
        .unwrap();
        crate::set_archived(&db, "hidden", true).unwrap();
        let original = insert_page(&db, "old", "Old article", "Original").unwrap();
        crate::initialize(&mut db).unwrap();
        assert!(crate::library(&db)
            .unwrap()
            .iter()
            .all(|b| b.news_enabled.is_none()));
        for invalid in ["  ", " SÄÄ ", "news"] {
            assert!(activate(&mut db, invalid).is_err());
        }
        let id = activate(&mut db, " Daily ").unwrap();
        assert!(activate(&mut db, "Extra").is_err());
        assert_eq!(crate::library(&db).unwrap().len(), 3);
        assert_eq!(crate::read(&db, &original).unwrap().content, "Original");
        assert!(add_page(&mut db, "old", "News", "Text", &images::Photos::new()).is_err());
        assert!(toggle(&db, "old", true).is_err());
        let saved = add_page(&mut db, &id, "News", "Text", &images::Photos::new()).unwrap();
        toggle(&db, &id, false).unwrap();
        assert!(add_page(&mut db, &id, "Another", "Text", &images::Photos::new()).is_err());
        assert_eq!(crate::read(&db, &saved).unwrap().content, "Text");
        toggle(&db, &id, true).unwrap();
        crate::set_archived(&db, &id, true).unwrap();
        assert!(require_archive(&db, &id).is_err());
        assert!(toggle(&db, &id, true).is_err());
        crate::set_archived(&db, &id, false).unwrap();
        require_archive(&db, &id).unwrap();
    }

    #[test]
    fn reopening_after_a_rename_preserves_the_binding() {
        let path = std::env::temp_dir().join(format!("ositium-{}.db", Uuid::new_v4()));
        let mut db = Connection::open(&path).unwrap();
        crate::initialize(&mut db).unwrap();
        let id = activate(&mut db, "News").unwrap();
        db.execute("UPDATE books SET name='Clippings' WHERE id=?1", [&id])
            .unwrap();
        drop(db);
        let mut db = Connection::open(&path).unwrap();
        crate::initialize(&mut db).unwrap();
        let linked = crate::library(&db)
            .unwrap()
            .into_iter()
            .find(|b| b.news_enabled == Some(true))
            .unwrap();
        assert_eq!(linked.id, id);
        assert_eq!(linked.name, "Clippings");
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn saves_utf8_without_overwriting() {
        let path = std::env::temp_dir().join(format!("{}.md", uuid::Uuid::new_v4()));
        let body = "# News 📰\n\nÅland";
        assert_eq!(filename("../A: B?"), "News - A B.md");
        assert!(write_file(&path.with_extension("exe"), body).is_err());
        write_file(&path, body).unwrap();
        assert!(write_file(&path, "other").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
        std::fs::remove_file(path).unwrap();
    }
}
