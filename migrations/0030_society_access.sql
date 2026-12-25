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
