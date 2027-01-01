-- Adds checklists, and remembers the numbers of work that has moved to another project.

CREATE TABLE checklist_lines (
    id       INTEGER PRIMARY KEY,
    item_id  INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    -- Things to do, or the criteria that the finished work must meet.
    list     TEXT NOT NULL CHECK (list IN ('checklist', 'criteria')),
    text     TEXT NOT NULL,
    is_done  INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL
);
CREATE INDEX checklist_lines_by_item ON checklist_lines(item_id, is_done);

-- What a work item was called in projects it has left, so that WEB-12 still finds it. Numbers are never given out twice.
CREATE TABLE old_numbers (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    number     INTEGER NOT NULL,
    item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    PRIMARY KEY (project_id, number)
) WITHOUT ROWID;
CREATE INDEX old_numbers_by_item ON old_numbers(item_id);

-- Every number that leads to a work item, now or before it moved.
CREATE VIEW every_number AS
    SELECT project_id, number, id AS item_id FROM items
    UNION ALL
    SELECT project_id, number, item_id FROM old_numbers;
