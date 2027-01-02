-- Keeps a log of who signed in and changed who can do what, shows people where they are signed in,
-- and lets their own scripts in with access tokens.

-- Names are kept as they were at the time, so the log still makes sense after someone is renamed.
CREATE TABLE audit (
    id      INTEGER PRIMARY KEY,
    at      TEXT NOT NULL,
    -- Who did it. Empty when we can't be sure, such as for a failed sign-in.
    user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
    name    TEXT NOT NULL DEFAULT '',
    kind    TEXT NOT NULL CHECK (kind IN ('sign_in', 'access', 'settings', 'project')),
    -- What happened, in words that follow the name: "made Grace Hopper an administrator".
    what    TEXT NOT NULL
);
CREATE INDEX audit_by_time ON audit(at);

ALTER TABLE sessions ADD COLUMN started_at TEXT;
ALTER TABLE sessions ADD COLUMN used_at TEXT;
-- Such as "Firefox on Windows".
ALTER TABLE sessions ADD COLUMN device TEXT NOT NULL DEFAULT '';

-- As with sessions, only a hash is stored.
CREATE TABLE access_tokens (
    id         INTEGER PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    can_write  INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    used_at    TEXT,
    -- The last day it works. Empty means it works until someone deletes it.
    last_day   TEXT
);
CREATE INDEX access_tokens_by_user ON access_tokens(user_id);
