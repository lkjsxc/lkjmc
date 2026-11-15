ALTER TABLE servers ADD COLUMN settings_revision bigint NOT NULL DEFAULT 0 CHECK(settings_revision >= 0);
ALTER TABLE servers ADD COLUMN settings_applied_revision bigint NOT NULL DEFAULT 0 CHECK(settings_applied_revision BETWEEN 0 AND settings_revision);
