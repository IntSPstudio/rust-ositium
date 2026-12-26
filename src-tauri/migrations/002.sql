-- Existing notebooks and pages remain untouched. Plugins start unassigned.
BEGIN IMMEDIATE;
CREATE TABLE plugin_bindings (
    plugin TEXT PRIMARY KEY,
    book_id TEXT NOT NULL REFERENCES books(id) ON DELETE RESTRICT,
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
) STRICT;
PRAGMA user_version = 2;
COMMIT;
