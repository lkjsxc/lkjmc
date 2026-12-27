-- Fail and retry instead of queueing every host report behind a long transaction.
SET LOCAL lock_timeout='5s';
-- The largest server disk the host could back up now. NULL: the host has not said.
ALTER TABLE host_room ADD COLUMN backup_mib bigint;
