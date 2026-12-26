-- Local quick captures and offline article photos. Page trash uses pages.deleted_at.
BEGIN IMMEDIATE;
CREATE TABLE quick_notes (
    id INTEGER PRIMARY KEY,
    body TEXT NOT NULL CHECK (length(trim(body)) BETWEEN 1 AND 10000),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
CREATE INDEX quick_notes_by_time ON quick_notes(created_at DESC, id DESC);

CREATE TABLE article_images (
    page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    source_url TEXT NOT NULL,
    article_url TEXT,
    publisher TEXT,
    author TEXT,
    caption TEXT,
    media_type TEXT NOT NULL,
    data BLOB NOT NULL CHECK (length(data) BETWEEN 1 AND 5242880),
    saved_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (page_id, source_url)
) STRICT;
PRAGMA user_version = 3;
COMMIT;
