-- Lets people vote for work, and lets some work be seen by only a few people.

CREATE TABLE votes (
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    PRIMARY KEY (item_id, user_id)
) WITHOUT ROWID;

ALTER TABLE items ADD COLUMN is_private INTEGER NOT NULL DEFAULT 0;
-- People who can see a private work item besides those who always can.
CREATE TABLE item_readers (
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    PRIMARY KEY (item_id, user_id)
) WITHOUT ROWID;

-- Work that whoever is asking can see. `viewer()` is their id, 0 for someone who isn't signed in, and -1 for
-- Project Hub itself (see db.rs). A private work item can be seen by whoever created it, the people working on
-- it, the people it is shared with, and admins. This is the only place that decides.
DROP VIEW live_items;
CREATE VIEW live_items AS SELECT * FROM items
WHERE deleted_at IS NULL AND project_id NOT IN (SELECT id FROM projects WHERE deleted_at IS NOT NULL)
  AND (NOT is_private OR viewer() IN (-1, created_by, assignee_id)
       OR EXISTS (SELECT 1 FROM item_helpers WHERE item_id = items.id AND user_id = viewer())
       OR EXISTS (SELECT 1 FROM item_readers WHERE item_id = items.id AND user_id = viewer())
       OR EXISTS (SELECT 1 FROM memberships
                  WHERE memberships.project_id = items.project_id AND user_id = viewer() AND role = 'admin')
       OR EXISTS (SELECT 1 FROM users WHERE users.id = viewer() AND is_admin));
