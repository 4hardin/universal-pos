ALTER TABLE users ADD COLUMN photo TEXT NOT NULL DEFAULT '';

-- Existing stores already have restaurant features and may have orders in progress.
INSERT INTO settings(key,value) VALUES ('business_mode','"restaurant"');
