-- Adds comments on wiki pages, page templates, and putting pages in any order.

CREATE TABLE page_comments (
    id          INTEGER PRIMARY KEY,
    page_id     INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    -- The comment it replies to, if any. Replies don't have replies of their own.
    parent_id   INTEGER REFERENCES page_comments(id) ON DELETE CASCADE,
    user_id     INTEGER NOT NULL REFERENCES users(id),
    body        TEXT NOT NULL,
    -- The words on the page it is about, or empty for the whole page. If the page
    -- says them more than once, `place` is how many times they come before.
    quote       TEXT NOT NULL DEFAULT '',
    place       INTEGER NOT NULL DEFAULT 0,
    is_resolved INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    edited_at   TEXT,
    deleted_at  TEXT,
    deleted_by  INTEGER REFERENCES users(id)
);
CREATE INDEX page_comments_by_page ON page_comments(page_id);
CREATE INDEX page_comments_by_parent ON page_comments(parent_id);
CREATE INDEX page_comments_in_bin ON page_comments(deleted_at) WHERE deleted_at IS NOT NULL;
-- While a comment is in the bin, its replies are hidden too.
CREATE VIEW live_page_comments AS SELECT * FROM page_comments WHERE deleted_at IS NULL
    AND (parent_id IS NULL OR parent_id IN (SELECT id FROM page_comments WHERE deleted_at IS NULL));

ALTER TABLE notifications ADD COLUMN page_comment_id INTEGER REFERENCES page_comments(id) ON DELETE CASCADE;
CREATE INDEX notifications_by_page_comment ON notifications(page_comment_id);

CREATE TABLE page_templates (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    body       TEXT NOT NULL
);
CREATE INDEX page_templates_by_project ON page_templates(project_id);

-- Where a page goes among those under the same parent. They start in the order people are used to.
ALTER TABLE pages ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE pages SET position = ranked.place FROM (
    SELECT id, row_number() OVER (PARTITION BY project_id, parent_id ORDER BY title COLLATE NOCASE, id) AS place FROM pages
) AS ranked WHERE ranked.id = pages.id;
