-- Adds the wiki, dependencies, milestones, recorded time and estimates.

CREATE TABLE settings (
    name  TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
INSERT INTO settings (name, value) VALUES ('currency', 'GBP');

-- Hours worked on each day of the week, Monday first.
ALTER TABLE projects ADD COLUMN working_hours TEXT NOT NULL DEFAULT '[7.5,7.5,7.5,7.5,7,0,0]';

-- All money is in hundredths (pence or cents), so sums are exact.
ALTER TABLE skills ADD COLUMN hourly_rate INTEGER;
ALTER TABLE skills ADD COLUMN day_rate INTEGER;

CREATE TABLE user_skills (
    user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    skill_id INTEGER NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, skill_id)
);

CREATE TABLE pages (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    parent_id  INTEGER REFERENCES pages(id) ON DELETE SET NULL,
    title      TEXT NOT NULL,
    body       TEXT NOT NULL DEFAULT '',
    version    INTEGER NOT NULL DEFAULT 1,
    updated_by INTEGER NOT NULL REFERENCES users(id),
    updated_at TEXT NOT NULL
);
CREATE INDEX pages_by_project ON pages(project_id);

-- Every version of a page, including the current one.
CREATE TABLE page_versions (
    page_id    INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    version    INTEGER NOT NULL,
    title      TEXT NOT NULL,
    body       TEXT NOT NULL,
    user_id    INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL,
    PRIMARY KEY (page_id, version)
);

-- Work items a page mentions, such as WEB-12. Worked out each time it is saved.
CREATE TABLE page_items (
    page_id INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    PRIMARY KEY (page_id, item_id)
);
CREATE INDEX page_items_by_item ON page_items(item_id);

-- `item_id` can't start until `waits_for_id` has finished.
CREATE TABLE dependencies (
    item_id      INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    waits_for_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    PRIMARY KEY (item_id, waits_for_id)
);
CREATE INDEX dependencies_by_waits_for ON dependencies(waits_for_id);

CREATE TABLE milestones (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    date       TEXT NOT NULL,
    is_reached INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE time_entries (
    id      INTEGER PRIMARY KEY,
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    day     TEXT NOT NULL,
    hours   REAL NOT NULL,
    note    TEXT NOT NULL DEFAULT ''
);
CREATE INDEX time_entries_by_item ON time_entries(item_id);

CREATE TABLE estimates (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    assumptions TEXT NOT NULL DEFAULT '',
    created_by  INTEGER NOT NULL REFERENCES users(id),
    created_at  TEXT NOT NULL,
    approved_by INTEGER REFERENCES users(id),
    approved_at TEXT
);

-- The rate is copied from the skill, so an agreed estimate doesn't change
-- when rates do.
CREATE TABLE estimate_lines (
    id          INTEGER PRIMARY KEY,
    estimate_id INTEGER NOT NULL REFERENCES estimates(id) ON DELETE CASCADE,
    phase       TEXT NOT NULL DEFAULT '',
    task        TEXT NOT NULL,
    basis       TEXT NOT NULL DEFAULT '',
    quantity    REAL NOT NULL DEFAULT 1,
    hours_each  REAL NOT NULL,
    skill_id    INTEGER REFERENCES skills(id),
    rate_type   TEXT NOT NULL DEFAULT 'hour' CHECK (rate_type IN ('hour', 'day')),
    rate        INTEGER,
    item_id     INTEGER REFERENCES items(id) ON DELETE SET NULL
);
CREATE INDEX estimate_lines_by_estimate ON estimate_lines(estimate_id);

-- Common tasks that can be reused in any estimate.
CREATE TABLE library_tasks (
    id         INTEGER PRIMARY KEY,
    task       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    basis      TEXT NOT NULL DEFAULT '',
    hours_each REAL NOT NULL,
    skill_id   INTEGER REFERENCES skills(id) ON DELETE SET NULL,
    created_by INTEGER NOT NULL REFERENCES users(id)
);
