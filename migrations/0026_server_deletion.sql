-- Keep referenced history and backups, while releasing live hosting resources.
ALTER TABLE servers ADD COLUMN delete_job_id uuid REFERENCES jobs;
ALTER TABLE servers ADD COLUMN deleted_at timestamptz;
CREATE FUNCTION fence_deleted_server() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.delete_job_id IS NOT NULL AND (NEW.desired <> 'stopped' OR NEW.inspection IS NOT NULL) THEN
    RAISE EXCEPTION 'Deletion fences starts and inspection';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER server_deletion_fence BEFORE UPDATE ON servers FOR EACH ROW EXECUTE FUNCTION fence_deleted_server();
-- Tombstones deliberately retain the original owner for backup authorization.
