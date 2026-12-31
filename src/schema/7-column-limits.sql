-- Adds a limit on how much work a board column should hold. Nothing means no limit.

ALTER TABLE states ADD COLUMN wip_limit INTEGER;
