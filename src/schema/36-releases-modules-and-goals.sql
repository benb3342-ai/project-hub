-- Groups work by the release it ships in and the part of the product it belongs to, and by what it is meant to achieve.

CREATE TABLE releases (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name        TEXT NOT NULL COLLATE NOCASE,
    -- When it is meant to go out, if anyone has said.
    date        TEXT,
    -- When it did go out. Empty until then.
    released_on TEXT,
    notes       TEXT NOT NULL DEFAULT '',
    UNIQUE (project_id, name)
);
CREATE TABLE modules (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name        TEXT NOT NULL COLLATE NOCASE,
    description TEXT NOT NULL DEFAULT '',
    lead_id     INTEGER REFERENCES users(id),
    UNIQUE (project_id, name)
);
ALTER TABLE items ADD COLUMN release_id INTEGER REFERENCES releases(id) ON DELETE SET NULL;
ALTER TABLE items ADD COLUMN module_id INTEGER REFERENCES modules(id) ON DELETE SET NULL;
CREATE INDEX items_by_release ON items(release_id);
CREATE INDEX items_by_module ON items(module_id);

-- Goals belong to everyone, and the work for one can be in several projects.
CREATE TABLE goals (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    owner_id    INTEGER NOT NULL REFERENCES users(id),
    due_date    TEXT,
    status      TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'met', 'missed')),
    created_by  INTEGER NOT NULL REFERENCES users(id),
    created_at  TEXT NOT NULL
);
-- Numbers that say whether a goal is being reached, such as tickets a week going from 40 to 10.
CREATE TABLE goal_measures (
    id       INTEGER PRIMARY KEY,
    goal_id  INTEGER NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
    name     TEXT NOT NULL,
    start    REAL NOT NULL,
    target   REAL NOT NULL,
    current  REAL NOT NULL,
    unit     TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL
);
CREATE INDEX goal_measures_by_goal ON goal_measures(goal_id);
CREATE TABLE goal_items (
    goal_id INTEGER NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    PRIMARY KEY (goal_id, item_id)
) WITHOUT ROWID;
CREATE INDEX goal_items_by_item ON goal_items(item_id);
