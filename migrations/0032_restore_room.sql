-- Fail and retry instead of queueing every host report behind a long transaction.
SET LOCAL lock_timeout='5s';
-- The largest archive the host could unpack now. NULL: the host has not said.
ALTER TABLE host_room ADD COLUMN restore_mib bigint;
