-- Lets a file belong to a wiki page instead of a work item. SQLite can't loosen a column, so the
-- table is made again. AUTOINCREMENT means a deleted file's number is never used again, so an old
-- version of a page can't end up showing a different picture.

CREATE TABLE new_attachments (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id     INTEGER REFERENCES items(id) ON DELETE CASCADE,
    page_id     INTEGER REFERENCES pages(id) ON DELETE CASCADE,
    user_id     INTEGER NOT NULL REFERENCES users(id),
    name        TEXT NOT NULL,
    size        INTEGER NOT NULL,
    stored_name TEXT NOT NULL UNIQUE,
    created_at  TEXT NOT NULL,
    CHECK ((item_id IS NULL) <> (page_id IS NULL))
);
INSERT INTO new_attachments (id, item_id, user_id, name, size, stored_name, created_at)
SELECT id, item_id, user_id, name, size, stored_name, created_at FROM attachments;
DROP TABLE attachments;
ALTER TABLE new_attachments RENAME TO attachments;
CREATE INDEX attachments_by_item ON attachments(item_id);
CREATE INDEX attachments_by_page ON attachments(page_id);
