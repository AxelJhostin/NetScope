ALTER TABLE scan_runs ADD COLUMN interface_id TEXT;
UPDATE scan_runs SET interface_id = (SELECT interface_id FROM networks WHERE networks.id = scan_runs.network_id);
CREATE UNIQUE INDEX one_active_run_per_interface ON scan_runs(interface_id) WHERE status = 'running';
