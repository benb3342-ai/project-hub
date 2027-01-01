-- Keeps whether the builds and tests passed for each open pull request.

CREATE TABLE builds (
    repository_id INTEGER NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    -- The pull request's number, as in git_links.
    pull          TEXT NOT NULL,
    -- The newest commit in the pull request, which is the one that is tested.
    head          TEXT NOT NULL,
    -- Empty until something has been tested.
    result        TEXT CHECK (result IN ('passed', 'failed', 'running')),
    -- Such as the names of what failed.
    detail        TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (repository_id, pull)
);

-- Why build results can't be shown, if something stops us reading them.
ALTER TABLE repositories ADD COLUMN build_problem TEXT;
-- Look through every pull request once more, to learn the newest commit in each.
UPDATE repositories SET read_until = NULL;
