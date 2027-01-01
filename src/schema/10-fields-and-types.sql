-- Adds each project's own types of work, and its own fields.

CREATE TABLE work_types (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL COLLATE NOCASE,
    -- The built-in type it works like, which decides what it can hold and go inside.
    base       TEXT NOT NULL CHECK (base IN ('epic', 'feature', 'story', 'task')),
    -- These are names from the lists in types.rs.
    icon       TEXT NOT NULL,
    colour     TEXT NOT NULL,
    UNIQUE (project_id, name)
);

-- An item with a type of the project's own keeps that type's base in `type`,
-- so everything that only cares about levels can go on reading `type`.
ALTER TABLE items ADD COLUMN work_type_id INTEGER REFERENCES work_types(id) ON DELETE SET NULL;
CREATE INDEX items_by_work_type ON items(work_type_id) WHERE work_type_id IS NOT NULL;

CREATE TABLE fields (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL COLLATE NOCASE,
    kind       TEXT NOT NULL CHECK (kind IN ('text', 'number', 'date', 'choice', 'checkbox')),
    position   INTEGER NOT NULL,
    -- JSON: the types of work that show it, such as ["bug", "7"], where 7 is an id from work_types.
    -- An empty list means every type.
    shown_on   TEXT NOT NULL DEFAULT '[]',
    UNIQUE (project_id, name)
);

-- What a choice field can be set to.
CREATE TABLE field_options (
    id       INTEGER PRIMARY KEY,
    field_id INTEGER NOT NULL REFERENCES fields(id) ON DELETE CASCADE,
    name     TEXT NOT NULL COLLATE NOCASE,
    UNIQUE (field_id, name)
);

-- Fields that are empty have no row here.
CREATE TABLE field_values (
    item_id  INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    field_id INTEGER NOT NULL REFERENCES fields(id) ON DELETE CASCADE,
    -- Text, a number, a date such as 2027-01-31, the id of an option, or 1 for a ticked box.
    value    NOT NULL,
    PRIMARY KEY (item_id, field_id)
) WITHOUT ROWID;
CREATE INDEX field_values_by_field ON field_values(field_id);

-- The same values as people read them.
CREATE VIEW field_texts AS
    SELECT item_id, field_id, name, kind, position, value,
           CASE kind
               WHEN 'choice' THEN (SELECT name FROM field_options WHERE id = value)
               WHEN 'checkbox' THEN 'Yes'
               WHEN 'number' THEN printf('%.15g', value)
               ELSE value
           END AS text
    FROM field_values JOIN fields ON fields.id = field_id;
