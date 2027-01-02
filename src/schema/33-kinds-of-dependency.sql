-- Lets work start together or finish together, with a gap or an overlap.

-- 'finish_start': it can't start until the other has finished. 'start_start': until the other has started.
-- 'finish_finish': it can't finish until the other has.
ALTER TABLE dependencies ADD COLUMN kind TEXT NOT NULL DEFAULT 'finish_start'
    CHECK (kind IN ('finish_start', 'start_start', 'finish_finish'));
-- How many working days later than that it must be. Below zero, it can be that many days earlier.
ALTER TABLE dependencies ADD COLUMN gap INTEGER NOT NULL DEFAULT 0;

-- Work that is waiting for something that hasn't happened yet.
CREATE VIEW held_up AS
SELECT item_id FROM dependencies JOIN live_items AS others ON others.id = waits_for_id JOIN states ON states.id = others.state_id
WHERE (kind = 'finish_start' AND (category IN ('backlog', 'todo') OR (category = 'in_progress' AND gap >= 0)))
   OR (kind = 'start_start' AND category IN ('backlog', 'todo'));
