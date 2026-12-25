# Lobby adapter wiring

The Paper adapter bundles `worlds/lobby/manifest.json` as `lobby-manifest.json`.
Set `lobby-manifest-file` to an external UTF-8 manifest to replace it alongside a
regenerated lobby without changing or rebuilding Java code. A missing or invalid
manifest fails adapter initialization before readiness. World and block coordinates,
spawn orientation, directory approach positions, rescue altitude and protected volume
all come from this file. The adapter never generates or overwrites structure blocks.

Install the generated structure in a new void world using `worlds/lobby/README.md`.
The hooks do not place the NBT. On a lobby-role adapter, arrival and respawn use the
exact manifest spawn, flight is disabled, movement/teleports leaving the safe volume
or falling below the rescue altitude return to spawn, and player damage is cancelled.
Approaching each lectern displays its localized category in the action bar (including
Bedrock); interacting with its manifest block opens that district's directory:

- Survival: survival, community and other vanilla-compatible servers.
- Modded: client mods required or explicitly categorized modded, with each server's
  proxy instructions or direct address from the common listing contract.
- Creative: creative and minigames.

A natural lobby (manifest `gateway_mode` `region`, the installed Greenfall world)
has no lecterns. Its `directory_hooks` mark places in the world, and none of them
opens a menu or shows a prompt on entry or while lingering: menus that open by themselves at
particular spots are not wanted. Players open menus with the star in their hand, `/menu` or `/worlds`.

The directory fetches the player's authorized server list on each interaction and
uses the existing empty/unavailable rows and join authorization. No server IDs or
runtime engines are hard-coded into district hooks. `gradle -p plugins check` runs
`checkLobby`: a relocated manifest fixture exercises spawn/yaw/pitch, every marker,
all region boundaries, fall threshold, invalid schema and district membership. It
also parses the current generated manifest. These are coordinate/policy tests;
physical structure placement and real Java/Bedrock interaction still require the
isolated game acceptance session.

## Reconciled production installation

A release now contains both `lobby/manifest.json` and `lobby/lobby.nbt`; release
building regenerates the latter and requires the committed manifest to match.
The adapter accepts installation only on the lobby role, with a void generator,
no connected players, and a reconciler-written permit naming the world's native
UUID, the manifest SHA-256 and a completed `ux-...` guest checkpoint. Without an
installation permit, private rigs continue to require explicit fixture placement.

`LobbyInstallation` verifies the template before touching terrain. It journals
an incomplete placement before clearing only the old/new template bounding boxes,
places the native structure (including its decorative entity), sets plains biome,
and flushes native world saves before recording completion. A completed matching
manifest is skipped. An interrupted placement retains its replaced bounds so that
retrying cannot leave stale template blocks or duplicate decorative entities.
The guest snapshot is the whole-world rollback; installation does not delete or
replace a world, its player files, or any backup. A non-void destination is refused.

The lobby alone registers weather, hunger, fire, explosion, block/entity editing,
PvP, hostile/natural spawning, unsafe teleport-item and flight protections. Daylight
continues. `/hub` in the lobby cancels pending travel through the existing Core
route and sends an authenticated, expiring, replay-protected bridge message back
to the lobby's exact arrival hook. Existing catalogue lines are reused throughout.
Lectern directory gestures supersede a queued launcher gesture so its asynchronous
menu cannot replace the requested category.

`checkLobbyHandlers` invokes actual Bukkit event handlers. The private network rig
also exercises the native release installer, repeated placement, corrupt-template
rejection, exact wire arrival, void rescue, local `/hub`, and all three lecterns.
These offline fixture results do not establish authenticated production Java or
Bedrock client acceptance.
