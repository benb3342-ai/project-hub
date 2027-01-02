-- Lets rates change from a certain day, with a rate for overtime. Adds timers, and weeks of time for a manager to approve.

-- What a skill costs from each day on, until the next one. The first has always applied, so its day is empty,
-- which sorts before every other. All in hundredths, and empty if there is no such rate.
CREATE TABLE skill_rates (
    skill_id      INTEGER NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    starts_on     TEXT NOT NULL,
    hourly_rate   INTEGER,
    day_rate      INTEGER,
    overtime_rate INTEGER,
    PRIMARY KEY (skill_id, starts_on)
) WITHOUT ROWID;
INSERT INTO skill_rates (skill_id, starts_on, hourly_rate, day_rate) SELECT id, '', hourly_rate, day_rate FROM skills;
ALTER TABLE skills DROP COLUMN hourly_rate;
ALTER TABLE skills DROP COLUMN day_rate;

-- The day whose rates an estimate uses. Empty for the day each task is added.
ALTER TABLE estimates ADD COLUMN rates_on TEXT;
ALTER TABLE estimate_lines ADD COLUMN is_overtime INTEGER NOT NULL DEFAULT 0;
ALTER TABLE time_entries ADD COLUMN is_overtime INTEGER NOT NULL DEFAULT 0;
CREATE INDEX time_entries_by_person ON time_entries(user_id, day);

-- What each person is timing now. Stopping it records the time and removes it from here.
CREATE TABLE timers (
    user_id    INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    started_at TEXT NOT NULL
);
CREATE INDEX timers_by_item ON timers(item_id);

-- Whoever approves a person's time. Empty if nobody has to.
ALTER TABLE users ADD COLUMN approver_id INTEGER REFERENCES users(id);
CREATE TABLE sent_weeks (
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    monday     TEXT NOT NULL,
    status     TEXT NOT NULL CHECK (status IN ('waiting', 'approved', 'returned')),
    sent_at    TEXT NOT NULL,
    decided_by INTEGER REFERENCES users(id),
    decided_at TEXT,
    -- Why it was sent back.
    reason     TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (user_id, monday)
) WITHOUT ROWID;
