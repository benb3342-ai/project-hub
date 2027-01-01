-- Links work to the milestone it is needed for.
ALTER TABLE items ADD COLUMN milestone_id INTEGER REFERENCES milestones(id) ON DELETE SET NULL;
CREATE INDEX items_by_milestone ON items(milestone_id);
