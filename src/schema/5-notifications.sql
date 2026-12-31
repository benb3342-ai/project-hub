-- Adds following and the notifications inbox.

-- Who hears about changes to a work item or a wiki page. Each row is about one or the other.
CREATE TABLE followers (
    user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    item_id      INTEGER REFERENCES items(id) ON DELETE CASCADE,
    page_id      INTEGER REFERENCES pages(id) ON DELETE CASCADE,
    -- 0 when someone chose to stop, so that joining in again doesn't sign them back up.
    is_following INTEGER NOT NULL DEFAULT 1,
    CHECK ((item_id IS NULL) <> (page_id IS NULL)),
    UNIQUE (item_id, user_id),
    UNIQUE (page_id, user_id)
);

CREATE TABLE notifications (
    id          INTEGER PRIMARY KEY,
    -- Who it is for.
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('assigned', 'mentioned', 'commented', 'changed', 'due')),
    item_id     INTEGER REFERENCES items(id) ON DELETE CASCADE,
    page_id     INTEGER REFERENCES pages(id) ON DELETE CASCADE,
    -- Who caused it. Empty for due dates.
    actor_id    INTEGER REFERENCES users(id),
    -- The change or comment it is about, where there is one.
    activity_id INTEGER REFERENCES activity(id) ON DELETE CASCADE,
    comment_id  INTEGER REFERENCES comments(id) ON DELETE CASCADE,
    due_date    TEXT,
    is_read     INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    CHECK ((item_id IS NULL) <> (page_id IS NULL)),
    -- Nobody is told twice about the same change or the same due date.
    UNIQUE (user_id, activity_id),
    UNIQUE (user_id, item_id, due_date)
);
CREATE INDEX notifications_by_reader ON notifications(user_id, is_read);
CREATE INDEX notifications_by_item ON notifications(item_id);
CREATE INDEX notifications_by_page ON notifications(page_id);
CREATE INDEX notifications_by_activity ON notifications(activity_id);
CREATE INDEX notifications_by_comment ON notifications(comment_id);

-- People already involved in something start out following it.
INSERT INTO followers (user_id, item_id)
    SELECT created_by, id FROM items
    UNION SELECT assignee_id, id FROM items WHERE assignee_id IS NOT NULL
    UNION SELECT user_id, item_id FROM comments;
INSERT INTO followers (user_id, page_id) SELECT DISTINCT user_id, page_id FROM page_versions;
