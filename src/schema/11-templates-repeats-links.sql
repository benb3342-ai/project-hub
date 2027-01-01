-- Adds templates, work that repeats, and more kinds of link.

-- `details` is JSON: what new work starts with, in the form that details.rs checks.
CREATE TABLE templates (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL COLLATE NOCASE,
    details    TEXT NOT NULL,
    UNIQUE (project_id, name)
);

-- Work that Project Hub creates by itself, again and again.
CREATE TABLE repeats (
    id              INTEGER PRIMARY KEY,
    project_id      INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    details         TEXT NOT NULL,
    -- The first day. Later ones are counted from it: every 2 weeks, or every month on the same day.
    start_date      TEXT NOT NULL,
    every           INTEGER NOT NULL,
    -- 'weekday' means every so many months on the same weekday, such as the second Tuesday.
    unit            TEXT NOT NULL CHECK (unit IN ('day', 'week', 'month', 'weekday')),
    -- How many days after it starts each one is due, if it has a due date.
    due_after       INTEGER,
    -- Whether each one goes into its team's running sprint, if there is one.
    is_for_sprint   INTEGER NOT NULL DEFAULT 0,
    is_paused       INTEGER NOT NULL DEFAULT 0,
    -- The last day we created work for, and the next one to do it on.
    last_date       TEXT,
    next_date       TEXT NOT NULL,
    created_by      INTEGER NOT NULL REFERENCES users(id)
);
CREATE INDEX repeats_by_project ON repeats(project_id);

-- Which repeating work made an item, if any did.
ALTER TABLE items ADD COLUMN repeat_id INTEGER REFERENCES repeats(id) ON DELETE SET NULL;
CREATE INDEX items_by_repeat ON items(repeat_id) WHERE repeat_id IS NOT NULL;

-- Links that don't affect dates. Waiting for other work is in `dependencies`.
-- Read each row as a sentence: `item_id` duplicates, or was caused by, `other_id`.
-- For 'relates_to', which reads the same both ways, `item_id` is the lower of the two.
CREATE TABLE links (
    item_id  INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    kind     TEXT NOT NULL CHECK (kind IN ('relates_to', 'duplicates', 'caused_by')),
    other_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    PRIMARY KEY (item_id, kind, other_id)
) WITHOUT ROWID;
CREATE INDEX links_by_other ON links(other_id);
