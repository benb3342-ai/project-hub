-- Adds what each sprint held, for its report.

-- Kept up to date while the sprint runs, and left alone once it is completed.
CREATE TABLE sprint_work (
    sprint_id      INTEGER NOT NULL REFERENCES sprints(id) ON DELETE CASCADE,
    -- Empty once the work item has been deleted for good. The sprint's totals still count it.
    item_id        INTEGER REFERENCES items(id) ON DELETE SET NULL,
    -- Whether it was in the sprint at the start, and its points then.
    is_planned     INTEGER NOT NULL DEFAULT 0,
    planned_points REAL,
    -- Its points when it was last in the sprint.
    points         REAL,
    outcome        TEXT NOT NULL CHECK (outcome IN ('done', 'unfinished', 'cancelled', 'removed')),
    UNIQUE (sprint_id, item_id)
);
CREATE INDEX sprint_work_by_item ON sprint_work(item_id);

-- Nothing recorded what completed sprints held, so only those still running can have a report.
-- Work counts as planned if it was made, and put in the sprint, no later than the sprint's first day.
INSERT INTO sprint_work (sprint_id, item_id, is_planned, points, outcome)
SELECT sprints.id, items.id,
       date(items.created_at) <= first_day AND NOT EXISTS (
           SELECT 1 FROM activity
           WHERE item_id = items.id AND field = 'sprint_id' AND new_value = sprints.name AND date(created_at) > first_day),
       points,
       CASE WHEN category IN ('done', 'cancelled') THEN category ELSE 'unfinished' END
FROM sprints
JOIN (SELECT sprint_id, min(day) AS first_day FROM sprint_days GROUP BY sprint_id) AS began ON began.sprint_id = sprints.id
JOIN live_items AS items ON items.sprint_id = sprints.id
JOIN states ON states.id = state_id
WHERE sprints.status = 'active' AND type NOT IN ('epic', 'feature');
UPDATE sprint_work SET planned_points = points WHERE is_planned;
