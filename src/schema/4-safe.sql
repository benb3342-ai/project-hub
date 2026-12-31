-- Adds SAFe planning for several teams: Planning Intervals, objectives and feature scores.

-- Off until a project admin wants it, so other projects stay simple.
ALTER TABLE projects ADD COLUMN is_safe_on INTEGER NOT NULL DEFAULT 0;

-- A Planning Interval is a run of sprints that every team in the project works through together.
CREATE TABLE intervals (
    id                 INTEGER PRIMARY KEY,
    project_id         INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name               TEXT NOT NULL,
    start_date         TEXT NOT NULL,
    sprint_count       INTEGER NOT NULL,
    sprint_weeks       INTEGER NOT NULL,
    -- Whether the last sprint is kept for innovation and planning.
    is_innovation_last INTEGER NOT NULL,
    UNIQUE (project_id, name)
);

-- Each team has its own sprint for each step of the interval. `iteration` counts them from 1.
ALTER TABLE sprints ADD COLUMN interval_id INTEGER REFERENCES intervals(id) ON DELETE SET NULL;
ALTER TABLE sprints ADD COLUMN iteration INTEGER;
-- How many points the team expects to manage.
ALTER TABLE sprints ADD COLUMN capacity REAL;
CREATE UNIQUE INDEX one_sprint_per_team_and_iteration ON sprints(interval_id, team_id, iteration);

-- Only features use these. A feature's sprint is the one it should be finished in.
ALTER TABLE items ADD COLUMN interval_id INTEGER REFERENCES intervals(id) ON DELETE SET NULL;
ALTER TABLE items ADD COLUMN business_value INTEGER;
ALTER TABLE items ADD COLUMN time_criticality INTEGER;
ALTER TABLE items ADD COLUMN risk_reduction INTEGER;
ALTER TABLE items ADD COLUMN job_size INTEGER;
CREATE INDEX items_by_interval ON items(interval_id);

-- What a team aims to achieve in an interval, scored from 1 to 10 before and after.
CREATE TABLE objectives (
    id            INTEGER PRIMARY KEY,
    interval_id   INTEGER NOT NULL REFERENCES intervals(id) ON DELETE CASCADE,
    team_id       INTEGER NOT NULL REFERENCES teams(id),
    description   TEXT NOT NULL,
    is_committed  INTEGER NOT NULL DEFAULT 1,
    planned_value INTEGER,
    actual_value  INTEGER
);
CREATE INDEX objectives_by_interval ON objectives(interval_id);
