-- Links from work items to commits, branches and pull requests.

-- Where Git repositories live. Only administrators add these, because Project
-- Hub will contact whatever address is given.
CREATE TABLE git_servers (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    kind        TEXT NOT NULL CHECK (kind IN ('github', 'forgejo')),
    address     TEXT NOT NULL UNIQUE,
    -- The certificate authority to trust, when the server doesn't use a public one.
    certificate TEXT NOT NULL DEFAULT ''
);
INSERT INTO git_servers (name, kind, address) VALUES ('GitHub', 'github', 'https://github.com');

CREATE TABLE repositories (
    id              INTEGER PRIMARY KEY,
    project_id      INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    server_id       INTEGER NOT NULL REFERENCES git_servers(id),
    name            TEXT NOT NULL COLLATE NOCASE,
    token           TEXT NOT NULL DEFAULT '',
    -- Where work goes when its pull request is merged. Empty means leave it alone.
    merged_state_id INTEGER REFERENCES states(id) ON DELETE SET NULL,
    created_by      INTEGER NOT NULL REFERENCES users(id),
    created_at      TEXT NOT NULL,
    checked_at      TEXT,
    -- When we last read everything without a problem.
    read_until      TEXT,
    -- What went wrong the last time we checked, if anything did.
    problem         TEXT,
    UNIQUE (project_id, server_id, name)
);

-- The commit each branch was at when we last looked, so we only ask about new ones.
CREATE TABLE branches (
    repository_id INTEGER NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    head          TEXT NOT NULL,
    PRIMARY KEY (repository_id, name)
);

CREATE TABLE git_links (
    item_id       INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    repository_id INTEGER NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL CHECK (kind IN ('commit', 'branch', 'pull')),
    -- The commit's hash, the branch's name or the pull request's number.
    ref           TEXT NOT NULL,
    title         TEXT NOT NULL,
    author        TEXT NOT NULL DEFAULT '',
    -- For pull requests: open, draft, merged or closed.
    status        TEXT,
    happened_at   TEXT,
    PRIMARY KEY (item_id, repository_id, kind, ref)
);
CREATE INDEX git_links_by_repository ON git_links(repository_id, kind, ref);

-- What made a change, when it wasn't a person.
ALTER TABLE activity ADD COLUMN made_by TEXT;
