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

The directory fetches the player's authorized server list on each interaction and
uses the existing empty/unavailable rows and join authorization. No server IDs or
runtime engines are hard-coded into district hooks. `gradle -p plugins check` runs
`checkLobby`: a relocated manifest fixture exercises spawn/yaw/pitch, every marker,
all region boundaries, fall threshold, invalid schema and district membership. It
also parses the current generated manifest. These are coordinate/policy tests;
physical structure placement and real Java/Bedrock interaction still require the
isolated game acceptance session.
