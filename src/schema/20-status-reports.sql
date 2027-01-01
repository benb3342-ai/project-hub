-- Adds status reports. Each keeps its figures as they were when it was written.
CREATE TABLE status_reports (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    -- The day it describes, and how many days back it looks.
    day        TEXT NOT NULL,
    period     INTEGER NOT NULL,
    health     TEXT NOT NULL CHECK (health IN ('on_track', 'at_risk', 'off_track')),
    summary    TEXT NOT NULL,
    risks      TEXT NOT NULL,
    figures    TEXT NOT NULL,
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL
);
CREATE INDEX status_reports_by_project ON status_reports(project_id);
