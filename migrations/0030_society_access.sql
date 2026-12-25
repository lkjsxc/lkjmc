-- Fail and retry instead of queueing every join behind a long transaction.
SET LOCAL lock_timeout='5s';
-- 'society': only players who linked their Discord account through the Society's bot.
-- 'closed': kept, but nobody enters, not even its owner.
ALTER TABLE servers DROP CONSTRAINT servers_visibility_check;
ALTER TABLE servers ADD CONSTRAINT servers_visibility_check CHECK (visibility IN ('public','society','invite','private','closed'));

-- The one rule for who a server is there for. Lists show exactly these servers.
-- An invitation does not open a Society server: the player still has to link.
CREATE FUNCTION server_listed(s servers, actor uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT CASE s.visibility
        WHEN 'closed' THEN false
        WHEN 'public' THEN true
        WHEN 'society' THEN coalesce(s.owner=actor,false)
            OR EXISTS(SELECT 1 FROM discord_links l WHERE l.account_id=actor)
        ELSE coalesce(s.owner=actor,false)
            OR EXISTS(SELECT 1 FROM server_members m WHERE m.server_id=s.id AND m.account_id=actor)
            OR EXISTS(SELECT 1 FROM community_members m WHERE m.community_id=s.community_id AND m.account_id=actor)
        END
$$;
-- An lkjmc administrator can also enter servers that are not listed for them.
CREATE FUNCTION server_enterable(s servers, actor uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT s.visibility<>'closed' AND (server_listed(s,actor)
        OR EXISTS(SELECT 1 FROM accounts a WHERE a.id=actor AND a.administrator))
$$;

-- Linking is all a member has to do to get a server: while the link lasts, the account has at
-- least what rank 3, the Society's, allows. A larger rank stays, and an allowance set for one
-- account still decides. Nothing is stored on the account, so nothing has to be undone.
CREATE OR REPLACE VIEW effective_hosting_allowances AS
SELECT a.id AS account_id, coalesce(h.server_count,greatest(r.server_count,s.server_count)) AS server_count,
       coalesce(h.concurrent_servers,greatest(r.concurrent_servers,s.concurrent_servers)) AS concurrent_servers,
       coalesce(h.memory_mib,greatest(r.memory_mib,s.memory_mib)) AS memory_mib,
       coalesce(h.cpu_millis,greatest(r.cpu_millis,s.cpu_millis)) AS cpu_millis,
       coalesce(h.storage_mib,greatest(r.storage_mib,s.storage_mib)) AS storage_mib,
       coalesce(h.backup_mib,greatest(r.storage_mib,s.storage_mib)) AS backup_mib
FROM accounts a JOIN trust_ranks r ON r.id=a.trust_rank
LEFT JOIN trust_ranks s ON s.id=3 AND EXISTS(SELECT 1 FROM discord_links l WHERE l.account_id=a.id)
LEFT JOIN hosting_allowances h ON h.account_id=a.id;

-- The host's own latest measurement of what it can still take.
CREATE TABLE host_room (
    credential uuid PRIMARY KEY REFERENCES service_credentials,
    memory_mib bigint NOT NULL,
    cpu_millis bigint NOT NULL,
    storage_mib bigint NOT NULL,
    busy boolean NOT NULL,
    observed_at timestamptz NOT NULL DEFAULT now()
);
