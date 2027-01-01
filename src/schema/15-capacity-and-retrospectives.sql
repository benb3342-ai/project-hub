-- Adds people's days off, how much of their time each team has, and retrospectives.

-- These belong to the person, so every project they are in sees the same ones.
CREATE TABLE days_off (
    id         INTEGER PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    start_date TEXT NOT NULL,
    end_date   TEXT NOT NULL,
    -- Whether they still work for half of each day.
    is_half    INTEGER NOT NULL
);
CREATE INDEX days_off_by_user ON days_off(user_id);

-- The percentage of the person's working week that goes to this team.
ALTER TABLE team_members ADD COLUMN time_share REAL NOT NULL DEFAULT 100;

-- What people said about a sprint.
CREATE TABLE retro_cards (
    id         INTEGER PRIMARY KEY,
    sprint_id  INTEGER NOT NULL REFERENCES sprints(id) ON DELETE CASCADE,
    list       TEXT NOT NULL CHECK (list IN ('good', 'bad', 'action')),
    text       TEXT NOT NULL,
    user_id    INTEGER NOT NULL REFERENCES users(id),
    position   INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    -- The work item that an action became, if it has.
    item_id    INTEGER REFERENCES items(id) ON DELETE SET NULL
);
CREATE INDEX retro_cards_by_sprint ON retro_cards(sprint_id);
CREATE INDEX retro_cards_by_item ON retro_cards(item_id);
