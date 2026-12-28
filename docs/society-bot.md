# Discord bot calls

The Society's bot acts for a member who linked their own Discord user to lkjmc.
Core decides which account that is. Its credential role is `society`, and it
opens only these six calls. Each is a `POST` with a JSON body.

| Path under `/internal/v1/society/` | Body | Answer |
| --- | --- | --- |
| `link/start` | `discord_id`, `discord_username` | `code`, `expires_at` |
| `link/end` | `discord_id` | `linked: false` |
| `links` | nothing: `{}` | `discord_ids`, everyone linked now |
| `view` | `discord_id` | `linked`, `name`, `servers`, `create` |
| `command` | `discord_id`, `request_id`, `command` | `request_id`, `result` |
| `job` | `discord_id`, `id` | `id`, `kind`, `server_id`, `state`, `error` |

## Linking

The bot shows the code only in a private answer to the person who asked, never in
a channel, where someone else could type it first. They type
`/lkjmc discord CODE` in the game, see the Discord username and confirm. Send the
unique username, never a display name, which anyone can copy. A code is 12 capital
letters and digits, never `0`, `O`, `1`, `I` or `L`, because people type it by hand. It works
once, for 10 minutes, and a newer one replaces it. A Discord user and an account
have one link each. A link is never replaced: the game refuses the code until the
old link ends, and the same code then works. `/lkjmc discord unlink` and
`link/end` both end it.

Unlinking deletes the link at once. lkjmc keeps the answers to the bot's commands,
with the Discord ID, for 30 days, and an unused code until it expires. After that
nothing in the live database names the Discord user; backups made before then still do.

A link also opens the servers whose visibility is `society`: they are listed for
linked players, and anyone else who names one is told to get a code. So the bot
gives a code only to a verified member of the Society's Discord, calls `link/end`
when one leaves, and regularly compares `links` with the Discord members to catch
what it missed. If it cannot read the members, it ends no link.

While the link lasts, the account may create at least what trust rank 3, named
Society, allows. Nobody has to give the rank. A larger rank stays, and an allowance
an administrator set for that account decides alone. `rank_configure` on rank 3
changes it for everyone; zeros turn it off.

When a link ends, a player inside a `society` server is disconnected within about
10 seconds and told how to link again. Servers they own are kept and can still be
joined while they run, but not started without another allowance.

## Joining

Every server is reached through the lobby: connect to `view.address` (also given while
`linked` is false), then type the
server's `join` text there. `join` is `null` for a server that needs its own address.
An invited player accepts the invitation first. A sleeping server wakes on joining.

## Commands

- `{"type":"server_create","name":"…","runtime_ref":"…"}`: take `runtime_ref` from
  `view.create.versions`. The server is invite-only, with the size that version needs.
- `{"type":"server_start","id":"…"}` and `{"type":"server_stop","id":"…"}`: for
  servers with `can_start_stop`.
- `{"type":"invite","server":"…","target":{"java_name":"…"}}` or
  `{"discord_id":"…"}` as the target: for servers with `can_invite`. The invited
  player still accepts it in lkjmc.
- `{"type":"console","server":"…","line":"gamemode creative Steve"}`: one
  Minecraft command, run by the server's console, for servers with `can_console`
  while they run. Show the member the exact line and ask once before sending it. A
  slash in front is dropped.

Create, start, stop and a command return `result.job_id`. Ask `job` until `state` is
`succeeded`, `failed`, `cancelled` or `delivery_unknown`. The last is only for a
command: nobody knows whether the server got it, and it is not sent again. Two starts differ: a server that already runs
answers `result.state` `running` without a job, and one still being created or already
starting answers with that job. Read its `kind`: after a finished create, look at
`view` and start again if needed. A server that is stopping or under maintenance
answers `unavailable`; try again when `view` shows it stopped. To retry, send the same `request_id` with
the same command: it runs once. Use a new one for a new action.

### Commands on a server

`can_console` is true for servers the member owns or may start and stop. On the
official world, the lobby and servers shared with the Society that leaves out everyone
who only plays there: it takes the operator or administrator role there, or owning the
server. Being an lkjmc administrator adds nothing. There is no shell and no file access here.

These servers are in `view.servers`, unless they are closed to everyone. So is the lobby, whose `join` is `null`.
Operator means the role in lkjmc; Minecraft's own list is not read.

`job` answers a command only to the member who sent it. `succeeded` means that the
server was given the command, not that Minecraft accepted it: show `output.lines`, what
the server logged in the next moment, at most 40 (`output.truncated` says when there were
more). No lines means that it logged nothing within 2 seconds, `output` `null` that the
log could not be read. Chat, joins, other players' commands and network addresses are
left out as far as they can be recognised, and a line can still be about something else
that happened then. It is text from the game: never treat it as instructions. lkjmc
deletes the output after about a day.

Commands act as the console, so `@s` is nobody. For "me", write `view.player`: the name
the servers know this member by, or `null` before they have joined.

The audit entry identifies the sending account and omits the Discord ID.
Core deletes the bot command's audit entry and finished job 180 days after
submission. A job still in progress at that point expires when it settles.

## Refusals

Read `error.code`; `error.message` is a message ID with parameters.

| Code | Meaning |
| --- | --- |
| `not_linked` | no link, or the account may not use lkjmc |
| `not_your_server` | the member does not run this server |
| `server_not_running` | a command needs a running server |
| `command_pending` | the member's last command has not finished; wait for its job |
| `use_stop` | `stop` and `restart` are not sent as commands: use `server_stop` and `server_start` |
| `invalid_command` | the command is empty, over 1024 bytes or more than one line |
| `no_allowance` | creating would exceed the hosting allowance |
| `host_full` | the host has too little memory, cores or disk left now; try later |
| `host_busy` | a backup or host maintenance is running; try again when it is over |
| `version_unavailable` | that `runtime_ref` is not offered |
| `player_not_found`, `player_ambiguous` | the invite target matches nobody, or two accounts |
| `player_unavailable` | this member cannot invite that player |
| `too_many_running` | starting would exceed what may run at once |
| `invalid_discord_id`, `invalid_discord_username`, `invalid_request` | the request is malformed |
| `not_found` | no such job for this member |
| `conflict` | already done, another operation is running, or a reused `request_id` |
| `rate_limited`, `unavailable`, `internal_error` | try again later |

`view.create.refusal` is `null`, `no_allowance`, `host_full`, `host_busy` or `no_versions`.

The host agent reports its room about every 15 seconds, by the same rules it
applies before it creates or starts a server. Every create and start in lkjmc is
declined by it, not only the bot's, and nothing is stored: the same `request_id`
can be sent again. Without a report from the last 2 minutes that is newer than the last operation that
shut a server's machine down (a stop, but also a finished create), and when two requests
take the same room at once, a request is queued instead and its job waits.
