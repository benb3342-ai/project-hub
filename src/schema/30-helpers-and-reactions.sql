-- Lets several people share a work item, answer one comment, and react to comments.

-- People working on something besides its assignee.
CREATE TABLE item_helpers (
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    PRIMARY KEY (item_id, user_id)
) WITHOUT ROWID;
CREATE INDEX item_helpers_by_user ON item_helpers(user_id);

-- The comment that a comment replies to. Replies don't have replies of their own.
ALTER TABLE comments ADD COLUMN parent_id INTEGER REFERENCES comments(id) ON DELETE CASCADE;
CREATE INDEX comments_by_parent ON comments(parent_id);
-- While a comment is in the bin, its replies are hidden too.
DROP VIEW live_comments;
CREATE VIEW live_comments AS SELECT * FROM comments WHERE deleted_at IS NULL
    AND (parent_id IS NULL OR parent_id IN (SELECT id FROM comments WHERE deleted_at IS NULL));

-- Each one is on a comment about a work item, or about a page.
CREATE TABLE reactions (
    comment_id      INTEGER REFERENCES comments(id) ON DELETE CASCADE,
    page_comment_id INTEGER REFERENCES page_comments(id) ON DELETE CASCADE,
    user_id         INTEGER NOT NULL REFERENCES users(id),
    emoji           TEXT NOT NULL,
    CHECK ((comment_id IS NULL) <> (page_comment_id IS NULL))
);
CREATE UNIQUE INDEX reactions_by_comment ON reactions(comment_id, emoji, user_id) WHERE comment_id IS NOT NULL;
CREATE UNIQUE INDEX reactions_by_page_comment ON reactions(page_comment_id, emoji, user_id) WHERE page_comment_id IS NOT NULL;
