CREATE TABLE notification_inbox (
    event_id INTEGER PRIMARY KEY REFERENCES events(id),
    inserted_at INTEGER NOT NULL,
    read_at INTEGER
);
