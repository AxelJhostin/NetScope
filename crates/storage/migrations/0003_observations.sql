CREATE TABLE observations (
    id INTEGER PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES scan_runs(id),
    device_id TEXT NOT NULL REFERENCES devices(id),
    ip TEXT NOT NULL,
    mac TEXT,
    hostname TEXT,
    source TEXT NOT NULL,
    observed_at INTEGER NOT NULL
);
CREATE INDEX observations_device_time ON observations(device_id, observed_at);
CREATE INDEX events_device_time ON events(device_id, occurred_at);
