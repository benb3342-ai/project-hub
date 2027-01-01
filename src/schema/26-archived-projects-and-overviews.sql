-- Lets people put projects away, or delete them, and keeps the links on each project's overview.

-- An archived project can be read but not changed.
ALTER TABLE projects ADD COLUMN archived_at TEXT;
-- A deleted project is hidden, and goes for good after 30 days. See bin.rs.
ALTER TABLE projects ADD COLUMN deleted_at TEXT;
ALTER TABLE projects ADD COLUMN deleted_by INTEGER REFERENCES users(id) ON DELETE SET NULL;

-- What is in a deleted project is hidden with it.
DROP VIEW live_items;
CREATE VIEW live_items AS SELECT * FROM items WHERE deleted_at IS NULL
    AND project_id NOT IN (SELECT id FROM projects WHERE deleted_at IS NOT NULL);
DROP VIEW live_pages;
CREATE VIEW live_pages AS SELECT * FROM pages WHERE deleted_at IS NULL
    AND project_id NOT IN (SELECT id FROM projects WHERE deleted_at IS NOT NULL);

CREATE TABLE project_links (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title      TEXT NOT NULL,
    address    TEXT NOT NULL
);
CREATE INDEX project_links_by_project ON project_links(project_id);
