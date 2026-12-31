-- Adds saved views: a set of filters kept under a name.

CREATE TABLE views (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    -- Who made it. Only they see it, unless it is shared.
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    -- JSON, in the shape of `Filters` in views.rs.
    filters    TEXT NOT NULL,
    is_shared  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX views_by_project ON views(project_id);
