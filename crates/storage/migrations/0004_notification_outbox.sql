CREATE TABLE notification_outbox (
    event_id INTEGER PRIMARY KEY REFERENCES events(id),
    delivered_at INTEGER
);
INSERT INTO notification_outbox (event_id) SELECT id FROM events WHERE kind IN ('reachable', 'no_response');
