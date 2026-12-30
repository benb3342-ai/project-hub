-- The first version of the database. Never edit this file: later changes go in new ones,
-- listed in db.rs, so existing installations can upgrade in place.

CREATE TABLE users (
    id            INTEGER PRIMARY KEY,
    name          TEXT NOT NULL,
    email         TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT NOT NULL,
    is_admin      INTEGER NOT NULL DEFAULT 0,
    is_active     INTEGER NOT NULL DEFAULT 1,
    created_at    TEXT NOT NULL
);

-- Only a hash of each session token is stored, so a stolen database
-- cannot be used to sign in.
CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at TEXT NOT NULL
);

CREATE TABLE skills (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

CREATE TABLE projects (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    key         TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL DEFAULT '',
    next_number INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT NOT NULL
);

CREATE TABLE memberships (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role       TEXT NOT NULL CHECK (role IN ('admin', 'member', 'viewer')),
    PRIMARY KEY (project_id, user_id)
);

CREATE TABLE teams (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    UNIQUE (project_id, name)
);

CREATE TABLE team_members (
    team_id INTEGER NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (team_id, user_id)
);

-- Board columns. The category lets reports work when columns are renamed.
CREATE TABLE states (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    category   TEXT NOT NULL CHECK (category IN ('backlog', 'todo', 'in_progress', 'done', 'cancelled')),
    position   INTEGER NOT NULL,
    UNIQUE (project_id, name)
);

CREATE TABLE labels (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    colour     TEXT NOT NULL,
    UNIQUE (project_id, name)
);

CREATE TABLE sprints (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    team_id    INTEGER NOT NULL REFERENCES teams(id),
    name       TEXT NOT NULL,
    goal       TEXT NOT NULL DEFAULT '',
    start_date TEXT,
    end_date   TEXT,
    status     TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned', 'active', 'completed'))
);
CREATE UNIQUE INDEX one_active_sprint_per_team ON sprints(team_id) WHERE status = 'active';

-- One row for each day a running sprint changed. The burndown is drawn from these.
CREATE TABLE sprint_days (
    sprint_id    INTEGER NOT NULL REFERENCES sprints(id) ON DELETE CASCADE,
    day          TEXT NOT NULL,
    total_items  INTEGER NOT NULL,
    done_items   INTEGER NOT NULL,
    total_points REAL NOT NULL,
    done_points  REAL NOT NULL,
    PRIMARY KEY (sprint_id, day)
);

CREATE TABLE items (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    number      INTEGER NOT NULL,
    type        TEXT NOT NULL DEFAULT 'story' CHECK (type IN ('epic', 'feature', 'story', 'bug', 'task')),
    title       TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    priority    TEXT NOT NULL DEFAULT 'none' CHECK (priority IN ('urgent', 'high', 'medium', 'low', 'none')),
    points      REAL,
    hours       REAL,
    start_date  TEXT,
    due_date    TEXT,
    rank        REAL NOT NULL,
    state_id    INTEGER NOT NULL REFERENCES states(id),
    team_id     INTEGER NOT NULL REFERENCES teams(id),
    sprint_id   INTEGER REFERENCES sprints(id) ON DELETE SET NULL,
    parent_id   INTEGER REFERENCES items(id) ON DELETE SET NULL,
    assignee_id INTEGER REFERENCES users(id),
    skill_id    INTEGER REFERENCES skills(id) ON DELETE SET NULL,
    created_by  INTEGER NOT NULL REFERENCES users(id),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    UNIQUE (project_id, number)
);
CREATE INDEX items_by_rank ON items(project_id, rank);
CREATE INDEX items_by_sprint ON items(sprint_id);
CREATE INDEX items_by_parent ON items(parent_id);
CREATE INDEX items_by_assignee ON items(assignee_id);

CREATE TABLE item_labels (
    item_id  INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
    PRIMARY KEY (item_id, label_id)
);

CREATE TABLE comments (
    id         INTEGER PRIMARY KEY,
    item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL REFERENCES users(id),
    body       TEXT NOT NULL,
    created_at TEXT NOT NULL,
    edited_at  TEXT
);
CREATE INDEX comments_by_item ON comments(item_id);

-- The file itself is saved in the data folder under "files/<stored_name>".
CREATE TABLE attachments (
    id          INTEGER PRIMARY KEY,
    item_id     INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    user_id     INTEGER NOT NULL REFERENCES users(id),
    name        TEXT NOT NULL,
    size        INTEGER NOT NULL,
    stored_name TEXT NOT NULL UNIQUE,
    created_at  TEXT NOT NULL
);
CREATE INDEX attachments_by_item ON attachments(item_id);

-- Old and new values are kept as readable text, so history still makes
-- sense after a column or sprint is renamed or deleted.
CREATE TABLE activity (
    id         INTEGER PRIMARY KEY,
    item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL REFERENCES users(id),
    field      TEXT NOT NULL,
    old_value  TEXT,
    new_value  TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX activity_by_item ON activity(item_id);
