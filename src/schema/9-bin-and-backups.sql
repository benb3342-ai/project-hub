-- Adds the bin, which keeps deleted things for a while, and backups that are made every night.

ALTER TABLE items ADD COLUMN deleted_at TEXT;
ALTER TABLE items ADD COLUMN deleted_by INTEGER REFERENCES users(id);
ALTER TABLE pages ADD COLUMN deleted_at TEXT;
ALTER TABLE pages ADD COLUMN deleted_by INTEGER REFERENCES users(id);
ALTER TABLE comments ADD COLUMN deleted_at TEXT;
ALTER TABLE comments ADD COLUMN deleted_by INTEGER REFERENCES users(id);
ALTER TABLE estimates ADD COLUMN deleted_at TEXT;
ALTER TABLE estimates ADD COLUMN deleted_by INTEGER REFERENCES users(id);

-- What people see: everything that isn't in the bin. Read from these unless you mean to include the bin.
CREATE VIEW live_items AS SELECT * FROM items WHERE deleted_at IS NULL;
CREATE VIEW live_pages AS SELECT * FROM pages WHERE deleted_at IS NULL;
CREATE VIEW live_comments AS SELECT * FROM comments WHERE deleted_at IS NULL;
CREATE VIEW live_estimates AS SELECT * FROM estimates WHERE deleted_at IS NULL;

CREATE INDEX items_in_bin ON items(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX pages_in_bin ON pages(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX comments_in_bin ON comments(deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX estimates_in_bin ON estimates(deleted_at) WHERE deleted_at IS NOT NULL;

INSERT INTO settings (name, value) VALUES
    -- The time of day in UTC, or nothing when nightly backups are turned off.
    ('backup_time', '02:00'),
    -- How many to keep.
    ('backups_kept', '7'),
    -- When we last made one, or tried to. Starting from now means the first is made tonight.
    ('backup_tried_at', strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    -- What went wrong that time, if anything did.
    ('backup_problem', '');
