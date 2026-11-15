ALTER TABLE servers ADD COLUMN restored_from_backup uuid REFERENCES backups;
