-- Existing servers acquire no pending changes; imported settings are settled atomically.
ALTER TABLE servers ADD COLUMN settings jsonb NOT NULL DEFAULT '{}'::jsonb;
