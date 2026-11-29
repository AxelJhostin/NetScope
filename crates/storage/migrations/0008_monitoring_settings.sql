CREATE TABLE monitoring_settings (
 id INTEGER PRIMARY KEY CHECK (id = 1),
 interval_secs INTEGER NOT NULL CHECK (interval_secs BETWEEN 30 AND 3600),
 timeout_ms INTEGER NOT NULL CHECK (timeout_ms BETWEEN 250 AND 5000),
 rate_per_second INTEGER NOT NULL CHECK (rate_per_second BETWEEN 1 AND 10),
 threshold INTEGER NOT NULL CHECK (threshold BETWEEN 1 AND 10)
);
INSERT INTO monitoring_settings VALUES (1, 60, 1000, 10, 3);
