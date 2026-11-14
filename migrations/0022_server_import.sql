-- Absolute per-owner overrides, independently granted and audited by an administrator.
CREATE TABLE hosting_allowances (
    account_id uuid PRIMARY KEY REFERENCES accounts,
    server_count integer NOT NULL CHECK(server_count >= 0),
    concurrent_servers integer NOT NULL CHECK(concurrent_servers BETWEEN 0 AND server_count),
    memory_mib integer NOT NULL CHECK(memory_mib >= 0),
    cpu_millis integer NOT NULL CHECK(cpu_millis >= 0),
    storage_mib bigint NOT NULL CHECK(storage_mib >= 0 AND storage_mib <= 8796093022207),
    backup_mib bigint NOT NULL CHECK(backup_mib >= 0 AND backup_mib <= 8796093022207)
);
CREATE VIEW effective_hosting_allowances AS
SELECT a.id AS account_id, coalesce(h.server_count,r.server_count) AS server_count,
       coalesce(h.concurrent_servers,r.concurrent_servers) AS concurrent_servers,
       coalesce(h.memory_mib,r.memory_mib) AS memory_mib,
       coalesce(h.cpu_millis,r.cpu_millis) AS cpu_millis,
       coalesce(h.storage_mib,r.storage_mib) AS storage_mib,
       coalesce(h.backup_mib,r.storage_mib) AS backup_mib
FROM accounts a JOIN trust_ranks r ON r.id=a.trust_rank
LEFT JOIN hosting_allowances h ON h.account_id=a.id;

ALTER TABLE servers ADD COLUMN import_state text CHECK(import_state IN ('pending','verified'));
ALTER TABLE servers ADD COLUMN import_job_id uuid REFERENCES jobs;
ALTER TABLE servers ADD COLUMN import_runtime_ref text;
CREATE TABLE server_import_identities (
    job_id uuid NOT NULL REFERENCES jobs,
    server_id uuid NOT NULL REFERENCES servers,
    source text NOT NULL CHECK(source IN ('ops.json','whitelist.json','banned-players.json')),
    native_uuid uuid NOT NULL,
    display_name text NOT NULL,
    issuer text NOT NULL CHECK(issuer IN ('java','bedrock')),
    subject text NOT NULL,
    account_id uuid REFERENCES accounts,
    status text NOT NULL CHECK(status IN ('pending','mapped')),
    reason text DEFAULT 'unknown_uuid' CHECK(reason IN ('unknown_uuid','native_uuid_mismatch','ambiguous_identity')),
    PRIMARY KEY(job_id,source,native_uuid)
);
CREATE INDEX import_pending_uuid ON server_import_identities(native_uuid) WHERE status='pending';
CREATE FUNCTION freeze_unverified_import() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.import_state='pending' THEN
    IF NEW.desired <> 'stopped' OR NEW.inspection IS NOT NULL THEN
      RAISE EXCEPTION 'Verify the server import before starting or inspecting it';
    END IF;
    NEW.maintenance := true;
    IF OLD.import_state='pending' AND (NEW.owner IS DISTINCT FROM OLD.owner OR
       NEW.storage_mib<>OLD.storage_mib OR NEW.import_job_id IS DISTINCT FROM OLD.import_job_id OR
       NEW.import_runtime_ref IS DISTINCT FROM OLD.import_runtime_ref) THEN
      RAISE EXCEPTION 'Import ownership, allowance and runtime target are frozen during transfer';
    END IF;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER server_import_freeze BEFORE UPDATE ON servers FOR EACH ROW EXECUTE FUNCTION freeze_unverified_import();
