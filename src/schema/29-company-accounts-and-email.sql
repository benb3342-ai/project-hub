-- Lets people sign in with a company account from a directory, and sends the inbox by email.

-- Which entry in the directory someone signs in with. Empty text means that they may use their company
-- account but haven't yet. NULL means that they sign in with a password kept here.
ALTER TABLE users ADD COLUMN directory_id TEXT;
-- Set when the directory no longer has them, or has turned them off. Nothing lets them in until it is cleared.
ALTER TABLE users ADD COLUMN is_gone INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX users_by_directory ON users(directory_id) WHERE directory_id <> '';

-- What someone wants by email: nothing, only what is for them, or everything in their inbox.
ALTER TABLE users ADD COLUMN email_news TEXT NOT NULL DEFAULT 'mine' CHECK (email_news IN ('none', 'mine', 'all'));
-- Whether a notification has been sent by email, or never needs to be.
ALTER TABLE notifications ADD COLUMN is_emailed INTEGER NOT NULL DEFAULT 0;
UPDATE notifications SET is_emailed = 1;
CREATE INDEX notifications_to_email ON notifications(user_id) WHERE NOT is_emailed;
