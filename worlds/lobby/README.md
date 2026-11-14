# The Crossing

The Crossing is an open floating-island lobby. A timber arrival hall crowns a three-level island; cobblestone leads north to the survival watchtower and field, copper and deepslate lead east to the workshop, and quartz and colour lead west to the creative pavilion. Each route has a canopied lectern directory. The south bridge stub and plot reserve space for a fourth district. This is a vanilla block-only structure with no entities or gameplay logic; it targets Paper/Java **26.2** (data version 4903), with Bedrock clients supported through the server's existing compatibility layer.

## Current visual limitations

This is a work in progress against the art direction. The outer gardens still read as broad, flat lawns; the water features are separate ponds and falls rather than a continuous spring-fed system; the level changes lack the intended wide stair and ramp compositions. The creative pavilion and workshop need more depth and detail, and the underside still reads as a thin rim in the overview. The rescue hook described below is an adapter contract, not implemented by this structure.

## Generate and review

From the repository root:

```sh
python3 worlds/lobby/generate.py
python3 worlds/lobby/generate.py --check
sha256sum .local/lobby/lobby.nbt
```

The generated NBT lives under git-ignored `.local/`; its SHA-256, bounds, block count, hooks and safety report are in [manifest.json](manifest.json). The generator is deterministic. Optionally validate every block state against the 26.2 vanilla data report with `--blocks-report path/to/reports/blocks.json`.

The local visual rig uses `python3 worlds/lobby/preview.py fetch` followed by `python3 worlds/lobby/preview.py shoot --out worlds/lobby/renders`. It downloads verified Minecraft/Paper inputs, accepts the Minecraft EULA for a throwaway loopback server, and requires the pinned JDK, Xvfb and software OpenGL. It destroys its own preview server and client directories; never point it at an existing world. Views are defined in [shots.json](shots.json).

## Installation and safety contract

Use a **new empty void world**. The template only places blocks and does not clear existing terrain. Back up the destination before changing it. Create `lkjmc-lobby/pack.mcmeta` in the world's datapacks directory:

```json
{"pack":{"description":"lkjmc lobby","min_format":107,"max_format":107}}
```

Copy `.local/lobby/lobby.nbt` to `lkjmc-lobby/data/lkjmc/structure/lobby.nbt`, reload the datapack, load the destination chunks, and run `place template lkjmc:lobby -57 46 -61`. The structure occupies x -57…60, y 46…93, z -61…61. Protect at least x/z -63…63, y 40…96 against edits, PvP and hostile spawns, and disable unsafe teleport items and ordinary player flight. Set the biome to plains and configure weather as desired.

**The island has exposed edges. An adapter must rescue any player below y=45 to the exact arrival position, disable fall damage, and handle players outside the protected region.** Enable and test this behavior before admitting players, including Bedrock clients. Vanilla world spawn can select a roof; use an exact-position join and respawn hook as well as `setworldspawn 0 71 0 180 0`. The flood-fill checks reachable surfaces, return paths and void exposures; edge exposures are explicitly counted and accepted only under the required rescue contract. It is an approximation, not a physics proof or an implementation of the adapter.

## Adapter hooks

Coordinates assume the placement above. The adapter owns all behavior, localization and labels. The empty lecterns are interaction markers, not populated books; make the category visible in a Bedrock-compatible way and route interaction with each lectern to its directory. Handle empty or unavailable categories. Preserve markers on regeneration.

- Arrival and return: `(0.5, 71, 0.5)`, yaw `180`, pitch `0`.
- Survival / plugin worlds: lectern `(-3, 70, -29)`, approach `(-3.5, 69, -26.5)`.
- Modded worlds: lectern `(29, 70, -3)`, approach `(26.5, 69, -3.5)`. Provide proxy routes and direct addresses as appropriate.
- Creative / minigames: lectern `(-29, 70, 3)`, approach `(-26.5, 69, 3.5)`.
- Fall protection: rescue below y=45 to arrival, plus an out-of-region rescue; disable fall damage.

Regenerate and re-run safety and visual checks whenever the terrain or hooks change.
