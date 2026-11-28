CREATE TABLE method_state (
    device_id TEXT NOT NULL REFERENCES devices(id),
    target_ip TEXT NOT NULL,
    method TEXT NOT NULL,
    port INTEGER NOT NULL,
    failures INTEGER NOT NULL,
    last_response INTEGER,
    local_error INTEGER NOT NULL,
    PRIMARY KEY(device_id, target_ip, method, port)
);
WITH last_response AS (
 SELECT device_id,target_ip,method,COALESCE(port,0) AS port,
        MAX(CASE WHEN outcome='response' THEN id END) AS response_id,
        MAX(CASE WHEN outcome!='cancelled' THEN id END) AS latest_id
 FROM probes GROUP BY device_id,target_ip,method,COALESCE(port,0)
), computed AS (
 SELECT p.device_id,p.target_ip,p.method,COALESCE(p.port,0) AS port,
        SUM(CASE WHEN p.outcome='no_response' AND p.id>COALESCE(l.response_id,0) THEN 1 ELSE 0 END) AS failures,
        MAX(CASE WHEN p.id=l.response_id THEN p.measured_at END) AS last_response,
        MAX(CASE WHEN p.id=l.latest_id AND p.outcome='local_error' THEN 1 ELSE 0 END) AS local_error
 FROM probes p JOIN last_response l ON l.device_id=p.device_id AND l.target_ip=p.target_ip AND l.method=p.method AND l.port=COALESCE(p.port,0)
 GROUP BY p.device_id,p.target_ip,p.method,COALESCE(p.port,0)
)
INSERT INTO method_state SELECT device_id,target_ip,method,port,MIN(failures,4294967295),last_response,local_error FROM computed;
CREATE TRIGGER update_method_state AFTER INSERT ON probes WHEN NEW.outcome != 'cancelled' BEGIN
 INSERT INTO method_state(device_id,target_ip,method,port,failures,last_response,local_error)
 VALUES(NEW.device_id,NEW.target_ip,NEW.method,COALESCE(NEW.port,0),CASE WHEN NEW.outcome='no_response' THEN 1 ELSE 0 END,CASE WHEN NEW.outcome='response' THEN NEW.measured_at END,NEW.outcome='local_error')
 ON CONFLICT(device_id,target_ip,method,port) DO UPDATE SET
 failures=CASE WHEN NEW.outcome='response' THEN 0 WHEN NEW.outcome='no_response' THEN MIN(failures+1,4294967295) ELSE failures END,
 last_response=CASE WHEN NEW.outcome='response' THEN NEW.measured_at ELSE last_response END,
 local_error=NEW.outcome='local_error';
END;
