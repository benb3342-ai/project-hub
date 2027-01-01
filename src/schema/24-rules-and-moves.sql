-- Adds rules that do things by themselves, and limits on how work moves between columns.

-- When something happens to a work item, the rule changes that item.
CREATE TABLE rules (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL COLLATE NOCASE,
    -- 'moved' also needs the column in `state_id`. The last two are about what is inside the item.
    event      TEXT NOT NULL CHECK (event IN ('created', 'moved', 'started_inside', 'finished_inside')),
    state_id   INTEGER REFERENCES states(id),
    -- Which type of work it is for: a word such as 'bug', or an id from work_types. Null means all of them.
    type       TEXT,
    -- JSON: what to change, such as {"state_id": 4, "priority": "high"}. rules.rs lists what it can hold.
    changes    TEXT NOT NULL,
    is_paused  INTEGER NOT NULL DEFAULT 0,
    last_used  TEXT,
    UNIQUE (project_id, name)
);
CREATE INDEX rules_by_state ON rules(state_id);

-- JSON lists of the columns that work can come here from, and the people who can move it here.
-- Null means any column, or anyone who can change work. Project admins can always move work here.
ALTER TABLE states ADD COLUMN comes_from TEXT;
ALTER TABLE states ADD COLUMN movers TEXT;
-- JSON: what must be filled in before work comes here. moves.rs lists the words it can hold.
ALTER TABLE states ADD COLUMN needs TEXT NOT NULL DEFAULT '[]';
