-- Lets people try changes to a plan's dates without touching the real ones.

CREATE TABLE what_if_plans (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL
);
CREATE INDEX what_if_plans_by_project ON what_if_plans(project_id);

-- Only work with different dates is here. Everything else has its real ones.
CREATE TABLE what_if_dates (
    plan_id    INTEGER NOT NULL REFERENCES what_if_plans(id) ON DELETE CASCADE,
    item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    start_date TEXT NOT NULL,
    due_date   TEXT NOT NULL,
    PRIMARY KEY (plan_id, item_id)
) WITHOUT ROWID;
CREATE INDEX what_if_dates_by_item ON what_if_dates(item_id);
