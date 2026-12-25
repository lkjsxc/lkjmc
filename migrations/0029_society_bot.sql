-- The Society's Discord bot acts for members who linked their own Discord user
-- to their lkjmc account by typing a one-time code in the game.
ALTER TABLE service_credentials DROP CONSTRAINT service_credentials_role_check;
ALTER TABLE service_credentials ADD CONSTRAINT service_credentials_role_check CHECK (role IN ('host','proxy','official','lobby','direct','society'));

CREATE TABLE discord_links (
    discord_id text PRIMARY KEY CHECK(discord_id ~ '^[1-9][0-9]{16,19}$'),
    account_id uuid NOT NULL UNIQUE REFERENCES accounts,
    discord_name text NOT NULL,
    linked_at timestamptz NOT NULL DEFAULT now()
);
-- One row per Discord user, so that only the latest code works.
CREATE TABLE discord_link_codes (
    discord_id text PRIMARY KEY CHECK(discord_id ~ '^[1-9][0-9]{16,19}$'),
    discord_name text NOT NULL,
    code_hash text NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL
);
