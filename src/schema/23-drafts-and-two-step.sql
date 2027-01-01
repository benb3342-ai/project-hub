-- Adds drafts of wiki pages, and signing in with a code from a phone app as well as a password.

-- What someone has typed into a page but not saved yet. Nobody else sees it.
CREATE TABLE page_drafts (
    page_id   INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    user_id   INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    body      TEXT NOT NULL,
    parent_id INTEGER REFERENCES pages(id) ON DELETE SET NULL,
    -- The version of the page they started from.
    version   INTEGER NOT NULL,
    saved_at  TEXT NOT NULL,
    PRIMARY KEY (page_id, user_id)
) WITHOUT ROWID;
CREATE INDEX page_drafts_by_user ON page_drafts(user_id);
CREATE INDEX page_drafts_by_parent ON page_drafts(parent_id);

-- The secret that each person's phone app shares with us. It does nothing until they
-- have typed a code from the app, which turns it on.
CREATE TABLE two_step (
    user_id   INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    secret    TEXT NOT NULL,
    is_on     INTEGER NOT NULL DEFAULT 0,
    -- Codes change every 30 seconds. This is the last one used, so that none works twice.
    last_step INTEGER NOT NULL DEFAULT 0
);

-- For getting in without the phone. Each works once.
CREATE TABLE recovery_codes (
    user_id   INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL,
    PRIMARY KEY (user_id, code_hash)
) WITHOUT ROWID;
