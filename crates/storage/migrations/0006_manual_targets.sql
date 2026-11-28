CREATE TABLE manual_targets (
    device_id TEXT PRIMARY KEY REFERENCES devices(id),
    network_id TEXT NOT NULL REFERENCES networks(id),
    ip TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(network_id, ip)
);
