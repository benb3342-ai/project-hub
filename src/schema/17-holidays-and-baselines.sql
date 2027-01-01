-- Adds holidays, and baselines: copies of a plan's dates to compare it with later.

-- Days when nobody works, such as bank holidays. Every project leaves them out of its working days.
CREATE TABLE holidays (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    start_date TEXT NOT NULL,
    end_date   TEXT NOT NULL
);

CREATE TABLE baselines (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL
);
CREATE INDEX baselines_by_project ON baselines(project_id);

-- The dates each work item had. The title is for work that has since been deleted for good.
CREATE TABLE baseline_items (
    baseline_id INTEGER NOT NULL REFERENCES baselines(id) ON DELETE CASCADE,
    item_id     INTEGER REFERENCES items(id) ON DELETE SET NULL,
    title       TEXT NOT NULL,
    start_date  TEXT NOT NULL,
    due_date    TEXT NOT NULL
);
CREATE INDEX baseline_items_by_baseline ON baseline_items(baseline_id);
CREATE INDEX baseline_items_by_item ON baseline_items(item_id);

CREATE TABLE baseline_milestones (
    baseline_id  INTEGER NOT NULL REFERENCES baselines(id) ON DELETE CASCADE,
    milestone_id INTEGER REFERENCES milestones(id) ON DELETE SET NULL,
    name         TEXT NOT NULL,
    date         TEXT NOT NULL
);
CREATE INDEX baseline_milestones_by_baseline ON baseline_milestones(baseline_id);
CREATE INDEX baseline_milestones_by_milestone ON baseline_milestones(milestone_id);
