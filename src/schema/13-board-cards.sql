-- Adds how long work has been in its column, each column's definition of done, and the colours of cards.

-- When the work item last changed column. Until now only its history knew.
ALTER TABLE items ADD COLUMN state_since TEXT NOT NULL DEFAULT '';
UPDATE items SET state_since = coalesce(
    (SELECT max(created_at) FROM activity WHERE item_id = items.id AND field = 'state_id'), created_at);

-- What must be true before work leaves the column, one thing on each line.
ALTER TABLE states ADD COLUMN definition_of_done TEXT NOT NULL DEFAULT '';

-- JSON: the colour of cards that are blocked, overdue or urgent. The names are from the list in types.rs,
-- and null means no colour.
ALTER TABLE projects ADD COLUMN card_colours TEXT NOT NULL
    DEFAULT '{"blocked":"red","overdue":"amber","urgent":"purple"}';
