-- Adds dashboards, and remembers when each work item was in each column.

-- One row for each time a work item was in a column. The one it is in now has no `until`.
CREATE TABLE stays (
    item_id  INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    state_id INTEGER NOT NULL REFERENCES states(id) ON DELETE CASCADE,
    since    TEXT NOT NULL,
    until    TEXT
);
CREATE INDEX stays_by_item ON stays(item_id, since);
CREATE INDEX stays_by_state ON stays(state_id);

-- Work out the past from each work item's history. That holds the names of columns, so moves to
-- a column that has since been renamed or deleted are missed, and the work counts as staying put.
WITH moves AS (
    SELECT item_id, activity.created_at AS at, states.id AS state_id
    FROM activity JOIN items ON items.id = item_id
    JOIN states ON states.project_id = items.project_id AND states.name = new_value
    WHERE field = 'state_id' AND activity.created_at > items.created_at AND activity.created_at < state_since
    UNION ALL
    -- Where it began: what its first move was from, or else the project's first column.
    SELECT items.id, items.created_at, coalesce(
        (SELECT id FROM states WHERE project_id = items.project_id AND name =
            (SELECT old_value FROM activity WHERE item_id = items.id AND field = 'state_id' ORDER BY activity.id LIMIT 1)),
        (SELECT id FROM states WHERE project_id = items.project_id ORDER BY position LIMIT 1))
    FROM items WHERE created_at < state_since
    UNION ALL
    SELECT id, state_since, state_id FROM items
)
INSERT INTO stays (item_id, state_id, since, until)
SELECT item_id, state_id, at, lead(at) OVER (PARTITION BY item_id ORDER BY at) FROM moves;
DELETE FROM stays WHERE since = until;

-- These keep it up to date, however the work is moved.
CREATE TRIGGER item_created AFTER INSERT ON items BEGIN
    INSERT INTO stays (item_id, state_id, since) VALUES (new.id, new.state_id, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));
END;
CREATE TRIGGER item_moved AFTER UPDATE OF state_id ON items WHEN new.state_id <> old.state_id BEGIN
    UPDATE stays SET until = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE item_id = new.id AND until IS NULL;
    -- Passing straight through a column, as new work does on its way to the one it was made for, doesn't count.
    DELETE FROM stays WHERE item_id = new.id AND since = until;
    INSERT INTO stays (item_id, state_id, since) VALUES (new.id, new.state_id, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'));
END;

-- The charts and lists on each project's dashboard.
CREATE TABLE panels (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind       TEXT NOT NULL,
    -- Empty to use the usual name for what it shows.
    title      TEXT NOT NULL DEFAULT '',
    -- Whether it takes up the whole width.
    is_wide    INTEGER NOT NULL DEFAULT 0,
    -- JSON, in the shape of `Settings` in panels.rs.
    settings   TEXT NOT NULL DEFAULT '{}',
    position   INTEGER NOT NULL
);
CREATE INDEX panels_by_project ON panels(project_id, position);

-- What every dashboard starts with. New projects get the same from panels.rs.
INSERT INTO panels (project_id, kind, is_wide, settings, position)
SELECT projects.id, first.*
FROM projects, (VALUES
    ('numbers', 1, '{}', 0),
    ('flow', 0, '{}', 1),
    ('times', 0, '{}', 2),
    ('count', 0, '{"group":"state"}', 3),
    ('list', 0, '{"list":"overdue"}', 4)) AS first;
