-- Adds saved versions of estimates, and what work really cost, to compare with its budget.

-- Each keeps the whole estimate as it was, so nothing that changes later can alter it.
CREATE TABLE estimate_versions (
    id          INTEGER PRIMARY KEY,
    estimate_id INTEGER NOT NULL REFERENCES estimates(id) ON DELETE CASCADE,
    number      INTEGER NOT NULL,
    -- Often empty, because the number is enough.
    name        TEXT NOT NULL,
    -- Whether it was saved because someone approved it.
    is_approved INTEGER NOT NULL,
    content     TEXT NOT NULL,
    created_by  INTEGER NOT NULL REFERENCES users(id),
    created_at  TEXT NOT NULL,
    UNIQUE (estimate_id, number)
);

-- Money that has been paid. `cost_id` is empty if the estimate didn't include it.
CREATE TABLE spending (
    id          INTEGER PRIMARY KEY,
    estimate_id INTEGER NOT NULL REFERENCES estimates(id) ON DELETE CASCADE,
    cost_id     INTEGER REFERENCES estimate_costs(id) ON DELETE SET NULL,
    day         TEXT NOT NULL,
    name        TEXT NOT NULL,
    -- In hundredths, like all money. Below zero for a refund.
    amount      INTEGER NOT NULL,
    created_by  INTEGER NOT NULL REFERENCES users(id)
);
CREATE INDEX spending_by_estimate ON spending(estimate_id);
CREATE INDEX spending_by_cost ON spending(cost_id);

-- How many hours someone now thinks a task will take in all. Empty to go by the estimate.
ALTER TABLE estimate_lines ADD COLUMN hours_expected REAL;
-- Whether there is nothing more to pay for it.
ALTER TABLE estimate_costs ADD COLUMN is_settled INTEGER NOT NULL DEFAULT 0;

-- The epic that holds the estimate's work, so that work added there later counts towards its cost.
ALTER TABLE estimates ADD COLUMN epic_id INTEGER REFERENCES items(id) ON DELETE SET NULL;
CREATE INDEX estimates_by_epic ON estimates(epic_id);
-- Earlier versions didn't keep it. Use the epic above the estimate's tasks, if it still has the estimate's name.
UPDATE estimates SET epic_id = (
    SELECT epics.id FROM estimate_lines
    JOIN items AS tasks ON tasks.id = estimate_lines.item_id
    JOIN items AS parents ON parents.id = tasks.parent_id
    JOIN items AS epics ON epics.id IN (parents.id, parents.parent_id)
    WHERE estimate_id = estimates.id AND epics.type = 'epic' AND epics.title = estimates.name
    ORDER BY epics.id DESC LIMIT 1);
