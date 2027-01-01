-- Adds costs that aren't hours, contingency and margin, and best and worst cases to estimates.

CREATE TABLE estimate_costs (
    id          INTEGER PRIMARY KEY,
    estimate_id INTEGER NOT NULL REFERENCES estimates(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('material', 'licence', 'travel', 'other')),
    phase       TEXT NOT NULL DEFAULT '',
    name        TEXT NOT NULL,
    basis       TEXT NOT NULL DEFAULT '',
    quantity    REAL NOT NULL,
    -- What the quantity counts, such as miles or nights. Often empty.
    unit        TEXT NOT NULL DEFAULT '',
    -- In hundredths, like all money.
    unit_cost   INTEGER NOT NULL
);
CREATE INDEX estimate_costs_by_estimate ON estimate_costs(estimate_id);

-- Percentages. Margin is worked out after contingency has been added.
ALTER TABLE estimates ADD COLUMN contingency REAL NOT NULL DEFAULT 0;
ALTER TABLE estimates ADD COLUMN margin REAL NOT NULL DEFAULT 0;

-- Empty when nobody has given a range. `hours_each` is the likely figure, and the one that costs are based on.
ALTER TABLE estimate_lines ADD COLUMN best_hours REAL;
ALTER TABLE estimate_lines ADD COLUMN worst_hours REAL;
ALTER TABLE library_tasks ADD COLUMN best_hours REAL;
ALTER TABLE library_tasks ADD COLUMN worst_hours REAL;
