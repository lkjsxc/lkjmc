-- A document of editable overrides, not a snapshot of files in a running guest.
-- Revision zero preserves game defaults until an owner explicitly saves/starts.
ALTER TABLE servers ALTER COLUMN settings SET DEFAULT
    '{"properties":{},"configs":{},"jvm_args":null}'::jsonb;

-- Do not replace imported, edited, pending-import, or deleted server history.
UPDATE servers
SET settings = '{"properties":{},"configs":{},"jvm_args":null}'::jsonb
WHERE kind = 'custom'
  AND import_state IS NULL
  AND deleted_at IS NULL
  AND settings = '{}'::jsonb
  AND settings_revision = 0
  AND settings_applied_revision = 0;
