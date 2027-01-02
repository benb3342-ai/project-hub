-- Initiatives, which are larger than epics and can span projects, and what might go wrong in each project.

CREATE TABLE initiatives (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    owner_id    INTEGER NOT NULL REFERENCES users(id),
    -- Either can be empty, and then comes from the dates of the work.
    start_date  TEXT,
    end_date    TEXT,
    created_by  INTEGER NOT NULL REFERENCES users(id),
    created_at  TEXT NOT NULL
);
-- An epic is in one initiative at most, so that nothing counts twice.
CREATE TABLE initiative_epics (
    item_id       INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
    initiative_id INTEGER NOT NULL REFERENCES initiatives(id) ON DELETE CASCADE
);
CREATE INDEX initiative_epics_by_initiative ON initiative_epics(initiative_id);

CREATE TABLE risks (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title       TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    -- Each from 1 to 5. Multiplied together, they say how much a risk matters.
    likelihood  INTEGER NOT NULL CHECK (likelihood BETWEEN 1 AND 5),
    impact      INTEGER NOT NULL CHECK (impact BETWEEN 1 AND 5),
    owner_id    INTEGER REFERENCES users(id),
    -- What to do about it, in general and then in detail.
    response    TEXT CHECK (response IN ('avoid', 'reduce', 'share', 'accept')),
    plan        TEXT NOT NULL DEFAULT '',
    status      TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'happened', 'closed')),
    review_date TEXT,
    -- For SAFe: the Planning Interval it was raised in, and what the teams agreed about it. Empty until they do.
    interval_id INTEGER REFERENCES intervals(id) ON DELETE SET NULL,
    roam        TEXT CHECK (roam IN ('resolved', 'owned', 'accepted', 'mitigated')),
    created_by  INTEGER NOT NULL REFERENCES users(id),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE INDEX risks_by_project ON risks(project_id);
CREATE INDEX risks_by_interval ON risks(interval_id);
CREATE TABLE risk_items (
    risk_id INTEGER NOT NULL REFERENCES risks(id) ON DELETE CASCADE,
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    PRIMARY KEY (risk_id, item_id)
) WITHOUT ROWID;
CREATE INDEX risk_items_by_item ON risk_items(item_id);
