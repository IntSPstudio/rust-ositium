use super::{check_binding, require_archive, web};
use crate::{error, lock, Result, Store};
use base64::prelude::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tauri::State;

const MAX_BYTES: usize = 48 * 1024 * 1024;
const MAX_IMAGES: usize = 64;

pub struct Photo {
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl Photo {
    pub fn uri(&self) -> String {
        format!(
            "data:{};base64,{}",
            self.mime,
            BASE64_STANDARD.encode(&self.bytes)
        )
    }
}

pub type Photos = HashMap<String, Arc<Photo>>;

// Hold one preview in memory. A late response from an earlier article must
// never overwrite a new snapshot, even if a publisher reuses a URL.
#[derive(Default)]
struct Preview {
    id: String,
    photos: Photos,
}

#[derive(Default)]
pub struct Draft(Mutex<Preview>);

impl Draft {
    fn current(&self) -> Result<std::sync::MutexGuard<'_, Preview>> {
        self.0.lock().map_err(|_| "Preview unavailable.".into())
    }

    pub fn start(&self, id: &str) -> Result<()> {
        *self.current()? = Preview {
            id: id.into(),
            photos: Photos::new(),
        };
        Ok(())
    }

    fn keep(&self, id: &str, url: &str, photo: Photo) -> Result<Arc<Photo>> {
        let mut current = self.current()?;
        if current.id != id {
            return Err("The article preview has changed.".into());
        }
        let photos = &mut current.photos;
        if let Some(existing) = photos.get(url) {
            return Ok(existing.clone());
        }
        let bytes: usize = photos.values().map(|p| p.bytes.len()).sum();
        if photos.len() >= MAX_IMAGES || bytes + photo.bytes.len() > MAX_BYTES {
            return Err("Image storage limit reached for this article.".into());
        }
        let shared = Arc::new(photo);
        photos.insert(url.into(), shared.clone());
        Ok(shared)
    }

    pub fn selected(&self, id: &str, urls: &[String]) -> Result<Photos> {
        let current = self.current()?;
        if id.is_empty() || current.id != id {
            return Err("Fetch the article again to refresh the preview.".into());
        }
        Ok(urls
            .iter()
            .filter_map(|url| current.photos.get(url).map(|p| (url.clone(), p.clone())))
            .collect())
    }
}

fn save(db: &Connection, page: &str, markdown: &str, url: &str, photo: &Photo) -> Result<()> {
    let footer = markdown
        .rsplit_once("## Article information")
        .map(|(_, info)| info)
        .unwrap_or("");
    let field = |key: &str| {
        footer
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .map(str::trim)
    };
    let article = field("- **Original URL:** ").map(|s| s.trim_matches(['<', '>']));
    let source = format!("[Image source](<{url}>)");
    let caption = markdown
        .lines()
        .find_map(|line| line.strip_suffix(&source))
        .map(|s| s.trim().trim_end_matches('·').trim().trim_matches('*'))
        .filter(|s| !s.is_empty());
    db.execute(
        "INSERT INTO article_images(page_id,source_url,article_url,publisher,author,caption,media_type,data)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(page_id,source_url) DO NOTHING",
        params![page, url, article, field("- **Source:** "), field("- **Author:** "), caption, photo.mime, photo.bytes]
    ).map_err(error)?;
    Ok(())
}

pub fn save_all(db: &Connection, page: &str, markdown: &str, images: &Photos) -> Result<()> {
    for (url, photo) in images {
        save(db, page, markdown, url, photo)?;
    }
    Ok(())
}

fn saved(db: &Connection, book: &str, page: &str, url: &str) -> Result<Option<Photo>> {
    db.query_row(
        "SELECT i.media_type,i.data FROM article_images i
         JOIN pages p ON p.id=i.page_id JOIN books b ON p.book_id=b.id
         JOIN plugin_bindings n ON n.book_id=b.id AND n.plugin='news'
         WHERE b.id=?1 AND p.id=?2 AND i.source_url=?3
         AND b.deleted_at IS NULL AND p.deleted_at IS NULL",
        params![book, page, url],
        |r| {
            Ok(Photo {
                mime: r.get(0)?,
                bytes: r.get(1)?,
            })
        },
    )
    .optional()
    .map_err(error)
}

fn page_body(db: &Connection, book: &str, page: &str) -> Result<String> {
    require_archive(db, book)?;
    db.query_row(
        "SELECT content FROM pages WHERE book_id=?1 AND id=?2 AND deleted_at IS NULL",
        params![book, page],
        |row| row.get(0),
    )
    .map_err(error)
}

// Backfill older link-only pages when the user opens them. Recheck after
// the download because the page may have changed or been deleted meanwhile.
fn backfill(db: &Connection, book: &str, page: &str, url: &str, photo: &Photo) -> Result<()> {
    let content = page_body(db, book, page)?;
    if !content.contains(url) {
        return Ok(());
    }
    let (count, bytes): (usize, usize) = db
        .query_row(
            "SELECT count(*),coalesce(sum(length(data)),0) FROM article_images WHERE page_id=?1",
            [page],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(error)?;
    if count >= MAX_IMAGES || bytes + photo.bytes.len() > MAX_BYTES {
        return Err("Image storage limit reached for this page.".into());
    }
    save(db, page, &content, url, photo)
}

#[tauri::command]
pub async fn article_image(
    db: State<'_, Store>,
    cache: State<'_, Draft>,
    book: String,
    url: String,
    page: Option<String>,
    draft: Option<String>,
) -> Result<String> {
    if let Some(id) = &page {
        let conn = lock(&db)?;
        if let Some(photo) = saved(&conn, &book, id, &url)? {
            return Ok(photo.uri());
        }
        page_body(&conn, &book, id)?;
    } else {
        check_binding(&db, &book)?;
        let current = cache.current()?;
        if draft.as_ref() != Some(&current.id) || current.id.is_empty() {
            return Err("The preview has changed.".into());
        }
        if let Some(photo) = current.photos.get(&url) {
            return Ok(photo.uri());
        }
    }
    let source = url.clone();
    let photo = tauri::async_runtime::spawn_blocking(move || web::photo(&source))
        .await
        .map_err(|_| "Could not load the image.".to_owned())??;
    if let Some(id) = &page {
        let conn = lock(&db)?;
        backfill(&conn, &book, id, &url, &photo)?;
        Ok(photo.uri())
    } else {
        check_binding(&db, &book)?;
        Ok(cache
            .keep(draft.as_deref().unwrap_or_default(), &url, photo)?
            .uri())
    }
}

// Embed the extractor's standalone image lines only. Source links, ordinary
// links and the article metadata stay readable in the exported Markdown.
pub fn embed(markdown: &str, photos: &Photos) -> (String, usize) {
    let mut output = String::new();
    let mut embedded = HashSet::new();
    let mut bytes = 0;
    for line in markdown.split_inclusive('\n') {
        if line.trim_start().starts_with("![") {
            if let Some((prefix, tail)) = line.split_once("](") {
                if let Some((src, suffix)) = tail.rsplit_once(')') {
                    let url = src.trim_matches(['<', '>']);
                    if let Some(photo) = photos.get(url) {
                        if bytes + photo.bytes.len() <= MAX_BYTES {
                            bytes += photo.bytes.len();
                            embedded.insert(url);
                            output.push_str(prefix);
                            output.push_str("](");
                            output.push_str(&photo.uri());
                            output.push(')');
                            output.push_str(suffix);
                            continue;
                        }
                    }
                }
            }
        }
        output.push_str(line);
    }
    (output, embedded.len())
}

#[cfg(test)]
mod tests {
    use super::super::{activate, add_page, toggle};
    use super::*;
    use crate::{initialize, local::change_page};

    const URL: &str = "https://example.org/photo.png";
    const ARTICLE: &str = "# Daily\n\n![Lake](<https://example.org/photo.png>)\n\n*Lake — A Photographer* · [Image source](<https://example.org/photo.png>)\n\n## Article information\n\n- **Source:** Daily\n- **Author:** Jane Doe\n- **Original URL:** <https://example.org/article>\n";
    fn photo() -> Photo {
        Photo {
            mime: "image/png".into(),
            bytes: include_bytes!("../../icons/icon.png").to_vec(),
        }
    }

    #[test]
    fn offline_snapshot_and_metadata_survive_reopening_disable_and_trash() {
        let path = std::env::temp_dir().join(format!("ositium-{}.db", uuid::Uuid::new_v4()));
        let mut db = Connection::open(&path).unwrap();
        initialize(&mut db).unwrap();
        let book = activate(&mut db, "News").unwrap();
        let draft = Draft::default();
        draft.start("first").unwrap();
        draft.keep("first", URL, photo()).unwrap();
        let selected = draft
            .selected("first", &[URL.into(), "https://example.org/missing".into()])
            .unwrap();
        assert_eq!(selected.len(), 1);
        let id = add_page(&mut db, &book, "Daily", ARTICLE, &selected).unwrap();
        draft.start("second").unwrap();
        assert!(draft.keep("first", URL, photo()).is_err());
        assert!(draft.selected("first", &[URL.into()]).is_err());
        toggle(&db, &book, false).unwrap();
        drop(db);
        let mut db = Connection::open(&path).unwrap();
        initialize(&mut db).unwrap();
        assert_eq!(
            saved(&db, &book, &id, URL).unwrap().unwrap().bytes,
            photo().bytes
        );
        assert!(saved(&db, "other", &id, URL).unwrap().is_none());
        let meta:String = db.query_row("SELECT article_url || ' ' || publisher || ' ' || author || ' ' || caption FROM article_images WHERE page_id=?1", [&id],|r|r.get(0)).unwrap();
        assert_eq!(
            meta,
            "https://example.org/article Daily Jane Doe Lake — A Photographer"
        );
        change_page(&db, &id, 1, true).unwrap();
        assert!(saved(&db, &book, &id, URL).unwrap().is_none());
        change_page(&db, &id, 2, false).unwrap();
        assert_eq!(
            saved(&db, &book, &id, URL).unwrap().unwrap().uri(),
            photo().uri()
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn backfill_preserves_first_copy_and_export_preserves_original_links() {
        let mut db = Connection::open_in_memory().unwrap();
        initialize(&mut db).unwrap();
        let book = activate(&mut db, "News").unwrap();
        let id = add_page(&mut db, &book, "Daily", ARTICLE, &Photos::new()).unwrap();
        backfill(&db, &book, &id, URL, &photo()).unwrap();
        backfill(
            &db,
            &book,
            &id,
            URL,
            &Photo {
                mime: "image/jpeg".into(),
                bytes: vec![1],
            },
        )
        .unwrap();
        let image = saved(&db, &book, &id, URL).unwrap().unwrap();
        assert_eq!(image.bytes, photo().bytes);
        let (text, count) = embed(ARTICLE, &Photos::from([(URL.into(), Arc::new(image))]));
        assert_eq!(count, 1);
        assert_eq!(
            text,
            ARTICLE.replacen(&format!("<{URL}>"), &photo().uri(), 1)
        );
        assert_eq!(embed(ARTICLE, &Photos::new()), (ARTICLE.to_owned(), 0));
        let broken = Photos::from([(
            URL.into(),
            Arc::new(Photo {
                mime: "image/png".into(),
                bytes: vec![],
            }),
        )]);
        assert!(add_page(&mut db, &book, "Bad", ARTICLE, &broken).is_err());
        assert_eq!(
            db.query_row("SELECT count(*) FROM pages WHERE book_id=?1", [book], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            1
        );
    }
}
