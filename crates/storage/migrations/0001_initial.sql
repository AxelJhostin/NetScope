CREATE TABLE networks (id TEXT PRIMARY KEY, interface_id TEXT NOT NULL, cidr TEXT NOT NULL);
CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    network_id TEXT NOT NULL REFERENCES networks(id),
    label TEXT,
    known INTEGER NOT NULL DEFAULT 0,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL
);
CREATE TABLE scan_runs (
    id TEXT PRIMARY KEY,
    network_id TEXT NOT NULL REFERENCES networks(id),
    kind TEXT NOT NULL CHECK(kind IN ('discovery', 'monitoring')),
    status TEXT NOT NULL CHECK(status IN ('running', 'completed', 'cancelled', 'failed', 'interrupted')),
    started_at INTEGER NOT NULL,
    ended_at INTEGER
);
CREATE TABLE probes (
    id INTEGER PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES scan_runs(id),
    device_id TEXT NOT NULL REFERENCES devices(id),
    target_ip TEXT NOT NULL,
    method TEXT NOT NULL,
    port INTEGER,
    outcome TEXT NOT NULL CHECK(outcome IN ('response', 'no_response', 'local_error', 'cancelled')),
    elapsed_ns INTEGER,
    measured_at INTEGER NOT NULL,
    CHECK ((method = 'icmp' AND port IS NULL) OR (method = 'tcp' AND port BETWEEN 1 AND 65535))
);
CREATE INDEX probes_device_time ON probes(device_id, measured_at);
CREATE TABLE events (
    id INTEGER PRIMARY KEY,
    network_id TEXT NOT NULL REFERENCES networks(id),
    device_id TEXT REFERENCES devices(id),
    kind TEXT NOT NULL,
    occurred_at INTEGER NOT NULL,
    acknowledged_at INTEGER
);
CREATE INDEX events_network_time ON events(network_id, occurred_at);
