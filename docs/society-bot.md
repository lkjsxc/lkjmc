# Discord bot calls

The Society's bot acts for a member who linked their own Discord user to lkjmc.
Core decides which account that is. Its credential role is `society`, and it
opens only these five calls. Each is a `POST` with a JSON body.

| Path under `/internal/v1/society/` | Body | Answer |
| --- | --- | --- |
| `link/start` | `discord_id`, `discord_name` | `code`, `expires_at` |
| `link/end` | `discord_id` | `linked: false` |
| `view` | `discord_id` | `linked`, `name`, `servers`, `create` |
| `command` | `discord_id`, `request_id`, `command` | `request_id`, `result` |
| `job` | `discord_id`, `id` | `id`, `kind`, `server_id`, `state`, `error` |

## Linking

The bot shows the code only to the person who asked. They type
`/lkjmc discord CODE` in the game, see the Discord name and confirm. A code works
once, for 10 minutes, and a newer one replaces it. A Discord user and an account
have one link each, and the newest confirmed link wins. `/lkjmc discord unlink`
and `link/end` both end it.

## Commands

- `{"type":"server_create","name":"…","runtime_ref":"…"}`: take `runtime_ref` from
  `view.create.versions`. The server is invite-only, with the size that version needs.
- `{"type":"server_start","id":"…"}` and `{"type":"server_stop","id":"…"}`: for
  servers with `can_start_stop`.
- `{"type":"invite","server":"…","target":{"java_name":"…"}}` or
  `{"discord_id":"…"}` as the target: for servers with `can_invite`. The invited
  player still accepts it in lkjmc.

Create, start and stop return `result.job_id`. Ask `job` until `state` is
`succeeded`, `failed` or `cancelled`. To retry, send the same `request_id` with
the same command: it runs once. Use a new one for a new action.

There is no console command. The official world and the lobby cannot be
controlled here, and being an lkjmc administrator adds nothing.

## Refusals

Read `error.code`; `error.message` is a message ID with parameters.

| Code | Meaning |
| --- | --- |
| `not_linked` | no link, or the account may not use lkjmc |
| `not_your_server` | the member does not run this server |
| `no_allowance` | creating would exceed the hosting allowance |
| `version_unavailable` | that `runtime_ref` is not offered |
| `player_not_found`, `player_ambiguous` | the invite target matches nobody, or two accounts |
| `invalid_discord_id`, `invalid_request` | the request is malformed |
| `conflict` | already done, or another operation is running |
| `rate_limited`, `unavailable` | try again later |

`view.create.refusal` is `null`, `no_allowance` or `no_versions`.
