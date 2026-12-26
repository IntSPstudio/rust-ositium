-- Draft schema for one new local workspace. IDs are UUIDs supplied by Rust.
PRAGMA foreign_keys = ON;
BEGIN;
CREATE TABLE books (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    description TEXT CHECK (length(description) <= 255),
    show_in_search INTEGER NOT NULL DEFAULT 1 CHECK (show_in_search IN (0,1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    deleted_at TEXT
) STRICT;

CREATE TABLE pages (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE RESTRICT,
    title TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 255),
    content TEXT NOT NULL CHECK (length(content) <= 1000000),
    page_type TEXT NOT NULL DEFAULT 'markdown' CHECK (page_type = 'markdown'),
    project_ref TEXT CHECK (length(project_ref) <= 30),
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_pinned INTEGER NOT NULL DEFAULT 0 CHECK (is_pinned IN (0,1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    deleted_at TEXT
) STRICT;
CREATE INDEX page_list ON pages(book_id, deleted_at, is_pinned DESC, sort_order, id);

CREATE TABLE drafts (
    page_id TEXT PRIMARY KEY REFERENCES pages(id) ON DELETE CASCADE,
    base_revision INTEGER NOT NULL CHECK (base_revision > 0),
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    edited_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;

-- Optional, disposable parse index. Half-open UTF-8 byte ranges include separators.
CREATE TABLE page_blocks (
    page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    kind TEXT NOT NULL CHECK (kind IN
        ('paragraph','heading','list','tasks','quote','code','blank','opaque')),
    start_byte INTEGER NOT NULL CHECK (start_byte >= 0),
    end_byte INTEGER NOT NULL CHECK (end_byte > start_byte),
    PRIMARY KEY (page_id, position),
    UNIQUE (page_id, start_byte)
) STRICT;
CREATE TRIGGER validate_block BEFORE INSERT ON page_blocks
WHEN NEW.end_byte > (SELECT length(CAST(content AS BLOB)) FROM pages WHERE id = NEW.page_id)
  OR NEW.start_byte <> COALESCE((SELECT end_byte FROM page_blocks
      WHERE page_id = NEW.page_id AND position = NEW.position - 1), -1)
      AND NOT (NEW.position = 0 AND NEW.start_byte = 0)
BEGIN
    SELECT RAISE(ABORT, 'Invalid block range or insertion order');
END;
CREATE TRIGGER immutable_block BEFORE UPDATE ON page_blocks
BEGIN
    SELECT RAISE(ABORT, 'Rebuild the block index instead');
END;
CREATE TRIGGER invalidate_blocks AFTER UPDATE OF content ON pages
WHEN OLD.content <> NEW.content
BEGIN
    DELETE FROM page_blocks WHERE page_id = NEW.id;
END;
PRAGMA user_version = 1;
COMMIT;
