-- A server keeps its exact resolved descriptor when the creation catalogue changes.
ALTER TABLE servers ADD COLUMN runtime jsonb;
ALTER TABLE servers ADD COLUMN idle_seconds integer NOT NULL DEFAULT 600 CHECK (idle_seconds BETWEEN 60 AND 86400);
ALTER TABLE service_credentials DROP CONSTRAINT service_credentials_role_check;
ALTER TABLE service_credentials ADD CONSTRAINT service_credentials_role_check CHECK (role IN ('host','proxy','official','lobby','direct'));
CREATE UNIQUE INDEX server_direct_address ON servers ((capabilities->>'direct_address')) WHERE capabilities->>'direct_address' IS NOT NULL;
