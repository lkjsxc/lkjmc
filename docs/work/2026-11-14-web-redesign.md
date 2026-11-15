# Web redesign: local candidate

Branch `ux/web-redesign-20261114`, based on `d1a1b54` (forgejo/main). Web only;
Core, migrations, adapters and deployment configuration are unchanged. Not
published to main, not deployed.

## What changed and why

The audit found a dark-only interface without a visible page title outside a
small breadcrumb, two or three stacked tab rows (People had three), tabs that
wrapped into several rows on phones, a top bar that wrapped the address under
the title, inconsistent action styles (primary, ghost and text links side by
side), duplicated status badges, form fields stretched across 1,400px, and no
answer to "how do I join this world" unless the player was already in game.
Data bugs: Timeline job rows linked to the retired `#/servers/` route; missing
claim coordinates rendered as `X ~ / Z ~`; "All teams" ran into the member
count; every date showed seconds.

- One token-based stylesheet with light and dark themes; Account > Appearance
  pins Light or Dark per device (`web/src/theme.ts`).
- One primary tab row per page; second tiers are segmented controls; tab rows
  scroll on phones and keep the current tab in view; single-tab bars are hidden.
- Joining is first-class: Play's "How to join" panel, richer world cards, and a
  shared "How to join" card on world pages, server overviews and server settings.
- Hosting: inventory with players and loader; overview with join and backup
  summaries and an honest long-start note; Backups with Back up now, size,
  automatic/kept labels and a stop-first note; creation grouped by server kind
  with memory profiles and a world-source choice.
- Timeline: phones show either the list or one conversation; compact times;
  Enter sends (Shift+Enter for a new line, never during IME composition).

## Pending Core contracts (typed stubs in the Web)

Integration update: the read side now consumes Core's typed `server.listing`
projection. The final names and proxy/direct connection model are documented in
[entry-and-modded.md](../entry-and-modded.md). Join metadata is implemented;
`status.since` remains optional for elapsed start time.

Write side, `web/src/pendingApi.ts`, flags are `false` so the UI says "not
available yet": `server_world_import` (archive upload, world or full-server
layout, backup first) and `server_profile` (owner edits of the fields above).
Backup rows read `manifest.bytes` when present.

## Changed Web contracts

- `#/hosting/servers/new` is no longer a tab; the Create a server button stays.
- Inventory columns: Server, Status, Players online, Software, Allocation,
  Last checked.
- English "Sleeping" reads "Asleep"; the inventory's "Minecraft" column reads
  "Status". Message IDs are unchanged.
- The responsive fixture asserts token styling in both themes instead of a
  non-white control background.

## Verification

- `npm run build`; `npm run test:state` (27 pass); `tests/ci` (28 pass);
  `scripts/migrate_messages.py --check`.
- Browser fixtures: 126 pass (120 existing + 6 new in `redesign.spec.ts`).
- `python3 scripts/dev.py test --locked --offline`: 115 Rust/real-database tests
  pass against a task-owned PostgreSQL 18 container (pg_dump/pg_restore through
  a local shim into that container).
- Real-Core journeys (`journey.spec.ts`, 5) pass against this worktree's own
  Core on 127.0.0.1:18191 via a local config override, because 18091 was in use
  by another task. The game protocol lanes were not run (Web-only change).
- Screenshots (not committed, under `.local/screenshots/`): `before/` and
  `after/` fixture walks at 1440 and 390px (English) and 390px (Japanese),
  `after-dark/`, `after-modded/`, and real-Core `before-realcore/` and
  `after-realcore/`.
