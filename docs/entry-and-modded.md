# Entry, directory and modded servers

Core's sanitized `listing` is the public join contract on server lists, world details,
hosting details, and the service registry. Web, Velocity chat and Paper menus consume it.
The [bulk-import flow](server-import.md) is available from Hosting. Server administrators can edit join details in Hosting settings via
`server_runtime_metadata` for
description, category, verified modpack and idle timeout. Runtime descriptors use
`required_client_mods` and `{name, version, url}` internally; their capability writer
converts these once to `requires_client_mods` and `{name, version, link}`. Every
public consumer reads only `listing`.

## Listing contract

The typed Rust `server_listing::Listing` projects these fields:

| Field | Meaning |
| --- | --- |
| `description`, `category` | Plain description (200 characters), category from survival/creative/minigames/community/modded/other |
| `min_version` | Minimum Java Minecraft version, or null |
| `loader`, `loader_version` | forge/neoforge/fabric/quilt (null for plugin engines); exact loader version or Paper/Purpur/Folia build |
| `modpack` | `{name, version?, link}` with nullable members, or null; link is HTTPS only |
| `requires_client_mods`, `vanilla_client` | Complementary booleans; loader defaults to requiring mods unless explicitly server-side only |
| `direct_address` | Sanitized direct backend `host[:port]`, or null |
| `bedrock` | False whenever client mods are required |
| `connection_mode` | `proxy` or `direct`; an explicit per-server choice |
| `proxy_address` | Sanitized public proxy forced-host `host[:port]`, or null |

Capabilities use the same field names, including nested `modpack {name, version, link}`.
The host's `proxy_join` remains the readiness assertion for proxy support: mode `proxy`
requires `proxy_join=true`. Explicit `direct` overrides even a stale true flag at Core's
join-command and route authorization boundaries. Without a mode, Core derives it from
`proxy_join`; an invalid mode fails closed to direct. Direct mode without an address has
no advertised connection path. A vanilla proxy world can use the community address;
a mod-required proxy world must publish its own forced host, avoiding an incompatible lobby.
Do not publish a private backend address as `proxy_address`.

Examples of observation capabilities:

```json
{
  "proxy_join": true,
  "connection_mode": "proxy",
  "proxy_address": "forge.example.com",
  "loader": "forge",
  "loader_version": "47.4.0",
  "requires_client_mods": true,
  "modpack": {"name": "Community pack", "link": "https://example.com/pack"}
}
```

```json
{
  "proxy_join": false,
  "connection_mode": "direct",
  "direct_address": "mods.example.com:25570",
  "loader": "neoforge",
  "requires_client_mods": true
}
```

The pinned migration catalogue chooses proxy routes for Paper/Purpur/Folia and
server-only Fabric, and direct ingress for client-modded Fabric/Forge/NeoForge.
The forced-host proxy path below remains available for separately verified per-server
configurations. It is not evidence that the pinned modpacks were accepted through it.

## Proxy entry for modded worlds

Velocity can carry Forge-family connections. The owner reports an existing working Forge
1.20.1 installation with modern forwarding, `announce-forge=true` and Ambassador-Velocity.
That installation was not accessed or reverified during this integration.

[Ambassador](https://github.com/adde0109/Ambassador) supplies Forge 1.13–1.20.1 handshake
support. The backend may also need [Proxy Compatible Forge](https://github.com/adde0109/Proxy-Compatible-Forge)
(PCF), configured with Velocity's forwarding secret. NeoForge 1.20.2+/1.21.1 can use modern
forwarding with PCF without Ambassador. Follow the upstream
[compatibility matrix](https://github.com/adde0109/Proxy-Compatible-Forge/blob/main/docs/Compatibility.md):
NeoForge 1.20.2 is incompatible with Ambassador. Do not assume a single plugin combination
fits every loader version. PCF and the modpack are backend dependencies, not bundled Paper plugins.

Use a dedicated public forced host for each mod-required proxy world. Set its capabilities
as above and map that host to its world UUID in `plugins/lkjmc/config.json`:

```json
{"hosts": {"forge.example.com": "<world UUID>"}}
```

The adapter normalizes case, ports, trailing dots and Forge hostname markers. For a visible
modded proxy world, `PlayerChooseInitialServerEvent` selects that backend directly, after
Core identity authentication and before any lobby connection. Core's route endpoint rechecks
access, readiness, maintenance and Bedrock compatibility before connecting. An asleep world
can be woken by that attempt but requires reconnecting once ready; no incompatible lobby
fallback is attempted for the selected modded world. Names remain accepted for manual host
configuration, but UUIDs avoid ambiguous names. Ordinary vanilla forced hosts still follow
lobby entry and durable travel. DNS/SRV records must separately point to Velocity.

The instruction cards tell players to install the loader and pack, start that profile, and
join the world's proxy address from Multiplayer. They do not offer a direct transfer to the
backend or assume a modded client can cross a vanilla lobby. Bedrock cannot join mod-required
worlds. This entry path records the proxy session; it does not add Paper inventory/save
receipts to a modded backend or promise travel between incompatible modpacks.

### Optional Ambassador packaging

The official release artifact is pinned in `ops/component-candidates.json`:

* Version: **1.4.5**, `Ambassador-Velocity-1.4.5-all.jar`
* Official URL: <https://github.com/adde0109/Ambassador/releases/download/v1.4.5/Ambassador-Velocity-1.4.5-all.jar>
* SHA-256 of the bytes retrieved from that release:
  `7c57a649c3948672cbef35a3baa8f73b046ac509ea8ffa6ee3008890d36f2c17`

`scripts/game_artifacts.py --ambassador` downloads and verifies it;
`--offline --ambassador` requires the verified cached artifact.
`scripts/release.py build --ambassador` optionally includes `plugins/proxy/ambassador.jar`.
`scripts/game_dev.py network-setup --ambassador` copies that verified JAR into the isolated
proxy rig. Neither script is a deployment command. Default packaging omits Ambassador.
The adapter declares Ambassador as an optional plugin dependency.

Configure Velocity with `player-info-forwarding-mode="MODERN"`,
`forwarding-secret-file="forwarding.secret"`, and `announce-forge=true`.
The development rig writes those settings; production configuration remains managed externally.
Keep forwarding secrets private and use the backend forwarding mod's documented secret setting.
The artifact pin verifies provenance and byte stability, not compatibility with the pinned
Velocity candidate or any modpack; exercise the exact runtime combination before enabling it.

## Direct-only modded worlds

Choose `connection_mode=direct` and set `direct_address`. `/go <world>` and clicking a
modded directory row show instructions, never transfer immediately. Generated commands use
world UUIDs while displayed text retains names. The card links the modpack and copies the
direct server address. Its explicit **Connect now** action uses `/connect <UUID>` only for
eligible Java players in the lobby with protocol 1.20.5 or newer. Older clients copy the
address and reconnect manually. The destination must accept transfer packets. Bedrock is
explicitly rejected regardless of the Java protocol Geyser reports, and receives no transfer
action. Leaving another world must first follow its normal save-and-depart path to the lobby.
Direct entry has no lkjmc proxy session, combat gate or durable travel receipt on that backend.

## Directory behavior and verification boundaries

`/worlds`, `/servers` and `/play` forward to the Paper menu only on a backend reporting
`capabilities.adapter_ready=true`. Other backends keep the proxy chat directory. The directory
groups visible worlds by category and shows descriptions, players, version and compatibility.

Lists offer only worlds the player can enter now, plus the one they are in.
`Directory.shown` decides this for the Paper menu, the proxy chat list and the Bedrock form, and
`shownWorlds` for the Web. A muted line counts what is left out and names the official
world when it is closed. A world whose authorised start is running stays listed as starting, because
Core already lets a player wait for it (`start_in_progress`), and `/go NAME` still says why a
world is closed. Worlds that need mods are listed only at the Modded lectern of a lobby that has
lecterns, for Java, with their instructions; elsewhere the muted line points at the Web, whose
pages carry the same instructions. Core sets
`listed: false` on a server an administrator sees only through that role: player lists neither
show nor count it, and Hosting keeps it.

The official server has a built-in description and the `survival` category, because its name does
not say what it is. A description stored with `server_runtime_metadata` replaces the built-in one.

`/guide` opens a short guide: a book from the Paper adapter for Java, chat lines elsewhere. The Web
has a longer one at `#/guide`, readable without an account. Both say that this is lkjsxc's server and
also the official server of the ZEN University Minecraft society. The MOTD does not say it: it stays
"A Minecraft Server". In a world without the adapter the proxy answers `/guide` with only the
commands that work there; a plugin's own guide stays reachable under its namespace, such as
`/plugin:guide`.

`/go` accepts IDs or unambiguous names; duplicate names never affect generated click targets.

Core reports `superseded: true` for an imported custom server whose name matches the official
server's (case and surrounding spaces ignored): the official server took over that name, so the
imported one is the old world (lkjmcsmp after the 2026-11-17 move). The Web, the Paper menu, the
proxy chat list and the Bedrock form show it as "lkjmcsmp（旧）" / "lkjmcsmp (old)" with a short
note and a quieter card; the official server keeps its plain name. The flag is derived on read,
so stored names stay unchanged and `/go` still matches the stored name.

Shared JSON fixtures exercise Rust serialization/sanitization, Java directory/card and transfer
policies, and the web join profile. Gradle checks compile the Velocity event path; unit tests
verify the command-forwarding policy and Bedrock/direct-mode refusal. Browser fixtures verify
join-card wording, permissions and scrolling. These tests do **not** establish a real Forge or
NeoForge handshake, licensed Java authentication, Geyser acceptance, DNS/SRV routing, a mod-list
match, transfer acceptance, or a live Ambassador/Velocity pairing. All require real client and
backend acceptance testing, including Forge 1.20.1 and NeoForge 1.21.1 through their forced hosts,
missing mods, Bedrock refusal, sleeping/private targets and direct-only 1.20.5+ transfer.
