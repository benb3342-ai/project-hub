-- Lets a team estimate together, and lets sprints start and finish by themselves.

-- What a team is estimating now. Everyone's card stays secret until the cards are shown.
CREATE TABLE poker_rounds (
    team_id  INTEGER PRIMARY KEY REFERENCES teams(id) ON DELETE CASCADE,
    item_id  INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    is_shown INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX poker_rounds_by_item ON poker_rounds(item_id);

CREATE TABLE poker_cards (
    team_id INTEGER NOT NULL REFERENCES poker_rounds(team_id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    -- Empty for someone who isn't sure.
    points  REAL,
    PRIMARY KEY (team_id, user_id)
) WITHOUT ROWID;

-- Teams whose sprints run themselves.
CREATE TABLE sprint_routines (
    team_id   INTEGER PRIMARY KEY REFERENCES teams(id) ON DELETE CASCADE,
    weeks     INTEGER NOT NULL,
    -- The first day, for a team that has no sprints with dates yet.
    starts_on TEXT NOT NULL,
    -- Who turned it on. What it does is done in their name.
    user_id   INTEGER NOT NULL REFERENCES users(id)
);
