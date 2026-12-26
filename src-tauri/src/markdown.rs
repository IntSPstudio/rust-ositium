use crate::Result;
use std::io::Write;
use std::path::{Path, PathBuf};

pub async fn destination(title: &str, filename: &str) -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter("Markdown", &["md"])
        .set_file_name(filename)
        .save_file()
        .await?;
    let mut path = file.path().to_owned();
    if path.extension().is_none() {
        path.set_extension("md");
    }
    Some(path)
}

pub fn write_file(path: &Path, markdown: &str) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("md"))
    {
        return Err("Choose a filename ending in .md.".into());
    }
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::AlreadyExists => "File already exists. Choose another name.",
            _ => "Could not create the file. Check the destination.",
        })?;
    file.write_all(markdown.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "Write failed. The file may be incomplete. Choose a new destination.".into())
}

#[tauri::command]
pub async fn export_draft(markdown: String) -> Result<bool> {
    let Some(path) = destination("Save a local copy of this draft", "Draft.md").await else {
        return Ok(false);
    };
    tauri::async_runtime::spawn_blocking(move || write_file(&path, &markdown))
        .await
        .map_err(|_| "Could not write the draft.".to_owned())??;
    Ok(true)
}
