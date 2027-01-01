-- Adds a form for asking a project for work, and templates for whole projects.

CREATE TABLE request_forms (
    project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    is_open    INTEGER NOT NULL DEFAULT 0,
    -- Whether people can use it without an account.
    is_public  INTEGER NOT NULL DEFAULT 0,
    -- The hard-to-guess part of the form's address.
    token      TEXT NOT NULL UNIQUE,
    intro      TEXT NOT NULL DEFAULT '',
    -- JSON: extra questions, such as [{"text": "Which site?", "is_needed": true}].
    questions  TEXT NOT NULL DEFAULT '[]'
);

CREATE TABLE requests (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    -- The hard-to-guess part of the address where whoever asked can see how it is going.
    token      TEXT NOT NULL UNIQUE,
    title      TEXT NOT NULL,
    details    TEXT NOT NULL,
    -- JSON: [{"question": "Which site?", "answer": "Leeds"}].
    answers    TEXT NOT NULL,
    needed_by  TEXT,
    -- Who asked. `user_id` is empty for someone without an account.
    name       TEXT NOT NULL,
    contact    TEXT NOT NULL,
    user_id    INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    status     TEXT NOT NULL DEFAULT 'waiting' CHECK (status IN ('waiting', 'accepted', 'declined')),
    -- Why it was declined. Whoever asked can read this.
    reason     TEXT NOT NULL DEFAULT '',
    item_id    INTEGER REFERENCES items(id) ON DELETE SET NULL,
    decided_by INTEGER REFERENCES users(id),
    decided_at TEXT
);
CREATE INDEX requests_by_project ON requests(project_id, status);
CREATE INDEX requests_by_item ON requests(item_id);
CREATE INDEX requests_by_user ON requests(user_id);

-- Anyone with an account can start a project from one of these.
CREATE TABLE project_templates (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    description TEXT NOT NULL DEFAULT '',
    -- JSON: everything the project starts with, in the form that project_templates.rs describes.
    contents    TEXT NOT NULL,
    created_by  INTEGER NOT NULL REFERENCES users(id),
    created_at  TEXT NOT NULL
);
