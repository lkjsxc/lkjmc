# Player experience and language boundaries

The source implements a player-first experience; deployment and runtime
acceptance are recorded separately in `docs/work/active.md`.

## Navigation

Play answers where to play next, who is available, and how to connect. Resume
selection considers the current destination and confirmed travel history only
while access remains valid. Presence respects friendship, both directions of
blocks, activity privacy, and private-server access. A pending friend request
does not grant presence visibility. The lobby is a connection entrypoint, not a
preferred resume destination.

World pages group tools into World and Economy. Quiet Worlds/Expeditions
navigation replaces the prominent Expedition promotion. People groups Friends,
Teams, and Parties. Teams lists every membership; each team's overview, members,
and settings have a distinct team-ID route.
Timeline's combined updates are read-only; selecting a conversation controls both
the visible history and the message recipient. Hosting provides status, Console,
Logs, Files, Backups, Members, and Settings in a separate workspace. Account
settings remain at the bottom of navigation.

Hosting uses a compact server inventory and a persistent server identity across
its tools. Files uses plain directory rows, breadcrumbs, and a separate action
toolbar. Directory/file selections are URL state. A desktop editor sits beside
the directory at 1024px and above; smaller screens show a dedicated editor.
Admin Operations separates in-progress, failed/uncertain, and terminal history;
ordinary queued or running work is not an attention warning.

Team permissions remain independent across memberships. The contribution team
receives automatic shared progress and rewards; it is never an implicit wallet
or permission context. Players can clear that preference. Additional memberships
do not change it. New teams earn land capacity through achievements, while
existing team assets and capacity are preserved.

Routes preserve resource identities and selections in the URL. Old navigation
aliases are retired during the coordinated release. Authorization always remains
in Core, including read endpoints, history, job details, and file operations.

The visual system is one stylesheet (`web/src/style.css`) built from tokens with
light and dark themes. The theme follows the device unless the player picks
Light or Dark in Account; that choice stays on the device. Neutral surfaces,
emerald primary actions and violet Expedition accents carry hierarchy; status
pills pair a dot with a word so color is never the only signal. Each page has
one primary tab row; a second tier (world tools, friend lists, team sections)
is a segmented control. Tab rows scroll sideways on phones instead of wrapping.
The sticky top bar shows the breadcrumb, whose last item is the page title.
Layouts support 320px screens, visible keyboard focus, large touch targets, and
reduced motion.
Dates are absolute and the same in both languages: `2026/11/15 03:00` in the
viewer's time zone (today's chat lines show only the time). A number Core did
not supply shows `—`, never 0.

Joining is first-class: Play starts with the community address and what to do
next (in game, not linked, or linked), every world card shows status, edition,
version range, loader or plugin family and whether mods are needed, and each
world and hosted server has a "How to join" card with the address, required
loader and version, modpack link and copy button. Server kind fields come from
`servers.capabilities` (see `web/src/serverProfile.ts`); fields Core does not
project yet are optional and marked as stubs there and in `web/src/pendingApi.ts`.
Background refresh preserves same-session drafts, focus, and scroll; identity
changes and permission revocation remove private data.

## Expeditions

An Expedition is a temporary world. Its environment, participant access, lifetime,
and compute availability are independent concepts. The initial destination is
The End: 1,000 coins and 12 Eyes of Ender, lasting three hours from activation.
Core supplies the displayed cost, duration, preparation requirements, and actions.

Participants commit at preparation. Changing a party or its ready flags later
does not change committed Expedition membership. Entering is explicit. Returning
uses a durable origin saved before entry, with a valid bed or established safe
SMP position as fallback. Returning does not give up the right to re-enter before
expiry. Moderation and active game-session requirements still apply.

Carried inventory survives. Blocks, containers, dropped items, and the temporary
world are removed at closure. Evacuation and recoverable return obligations precede
world deletion. Failed preparation and cancellation retain exactly-once refund
settlement. The participant-visible journal retains dates, roster, and outcome;
it does not promise a downloadable world or generated screenshots.

## Language

`locales/languages.json` selects English by default and declares supported locales.
English and Japanese catalogs contain the same stable message IDs and parameter
contracts. Web and Minecraft adapters package the same definitions.

System content uses `{id, params}`. Errors, notifications, operation progress,
command help, and generated asset titles are rendered in the selected language
at the presentation boundary. Open dialogs and errors must change with that
selection; language state is not inferred from a browser or Minecraft client.
Unknown messages show a localized explanation and reference instead of raw prose
from another language.

An anonymous visitor's explicit choice is stored locally. After sign-in, the
account preference is authoritative and is shared with Paper/Velocity. User
names, chat, custom titles, raw files, and raw console output remain verbatim.
Native language names in the selector are intentional. `assets.title_message`
is present only for identified system-authored titles; a null value preserves the
user-authored `title`. Seeded achievements and ranks follow the same provenance
rule through `title_message`, `description_message`, and `name_message`.

`scripts/migrate_messages.py` is an offline authoring tool for adopting stable
IDs; it is not a runtime translation fallback. Catalog checks and browser/game
acceptance cover both languages, dynamic system content, and language changes.

## In-game text and commands

Minecraft wording lives in the shared catalogs plus an adapter-only overlay,
`plugins/common/src/main/resources/locales/game.<code>.json`. An overlay entry
may reword a shared ID for Minecraft players without touching the Web copy, but
must keep its parameter names; game-only IDs start with `game.`. Both languages
must stay in step (`tests/ci/test_locales.py`, `MessagesTest`).

Every chat line is `lkjmc » <symbol> text`, built from one place per adapter
(`Chat`) with the tones in `common/Tone`: info, success, wait, warning, error.
The symbol means colour is never the only signal, and every hue sits next to one
of the sixteen classic colours so Bedrock shows the same meaning. Disconnects and
refused logins use a title, a blank line and one plain sentence saying what to
do; before the first login, when the account language is unknown, the screen is
written in every language. Players never see IDs, session or lease words, or raw
exception text; unknown errors show the localized "something went wrong" line
with a short reference.

Names match the Web: a world is a ワールド/world, its states are 稼働中/Running,
休止中/Asleep, 起動中/Starting, メンテナンス中/Under maintenance and
参加できません/Unavailable, joining is 参加, and categories use the Web's labels.
`common/DirectoryText` holds the words for one world, so the chest menu
(Java), the button form (Bedrock) and the chat list read the same.

The directory has three forms. Java players on an adapter server get the chest
menu: each item says the state first, then description, players and version,
editions, and last what a click does (`→`) or why it does nothing (`×`).
Bedrock players get a Floodgate button form sent by the proxy (the lobby asks
for it over the signed bridge after closing any open chest): two short lines per
button, and a world that cannot be entered opens a second form with the reason
and a way back. Everyone else, and Bedrock when a form cannot be sent, gets a
chat list that works by typing alone. A world that is asleep or still starting
can be picked; the hint says how long it takes.

A move writes little to chat: the acknowledgement, one waiting line only when
the world is asleep or starting, then the arrival (with a title) or the failure.
The steps between are on the line above the hotbar with live elapsed time, the
usual duration and `/go cancel`; after 150 seconds it says the wait is longer
than usual and one chat line offers to keep waiting or stop. Polling never
repeats a line. When a world turns a player away, its own words are quoted once
("Message from <world>: ...") and the failure line says what to do next. When a
world goes away the player is moved to the lobby with one line saying what
happened; the lobby then says how to pick a world.

Names and descriptions written by owners are cut with `…` wherever a line may
not grow (`Lines.clip`): form buttons and titles, the line above the hotbar, the
arrival title, the tab list, menu item names and one-line descriptions in chat.

The team, party, land, market, timeline and expedition menus take their copy
from the same overlay. Nouns stay the Web's (チーム, パーティー, 土地, 保護,
マーケット, 預ける, 梱包, 出品, 所有者, 遠征, 会話, 公式SMP, 生活ワールド); the
sentences around them are plain. Timeline's second entry is 招待とお知らせ in
the game, and every "see the details" line names that path. A confirmation's
title is the question (このホームを消しますか？) and its buttons are
決定する/やめる. An item that only shows a state says how to change it; a list
with nothing in it says how to get the first item (conversations, invitations
and activity, handing over leadership, a listing nobody may buy); an owner
with no land allowance left says so and how to earn more. Amounts carry their
unit (`120 コイン`, `2 / 4 チャンク`), and a price or amount that is not a
number is answered with one line asking for digits. Clickable states carry a
click line (releasing a protection, switching a permission).

The lobby greets a first-time player with three lines and a title, and every
later arrival with one line. Walking up to a lectern shows what it lists and how
to open it (tap on Bedrock), at most every ten seconds. A player whose game
language differs from the account's is told, in the game's language, how to
switch (three times at most). The tab list footer says where the player is.

Commands: `/worlds` opens the directory; `/go <name>` joins by name (partial
names, `_` for spaces, Tab completion); `/go cancel` stops a trip; `/hub`
returns to the lobby (in the lobby it stops a pending trip); `/lkjmc help` lists
only what works where the player stands.
`:proxy:checkNotices` and `:paper:checkDirectory` read these surfaces as plain
lines in both languages; `-Psurfaces=<file>` writes the proxy's out for review.
