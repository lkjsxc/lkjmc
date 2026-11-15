# The Crossing

The Crossing is an open floating-island lobby. A timber arrival hall crowns a terraced island; cobblestone leads north to the survival windmill and field, copper and deepslate lead east to the foundry, and quartz and colour lead west to the creative gallery. Each route has a canopied lectern directory. The south bridge stub and plot reserve space for a fourth district. A spring and channel cross the gardens to a pond and waterfalls. The template includes one decorative minecart and no gameplay logic; it targets Paper/Java **26.2** (data version 4903), with Bedrock clients supported through the server's existing compatibility layer.

## Current visual limitations

The rim now has broken horizontal strata, but some exposed soil and existing fragments still have a regular vertical profile. The glass waterfalls remain stylized; their recessed catch shelves are subtle. The stepped overlooks and lit cliff recesses are small, and the decorative lighting is not a guarantee of uniform brightness across every surface. The rescue hook described below is an adapter contract, not implemented by this structure.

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

Copy `.local/lobby/lobby.nbt` to `lkjmc-lobby/data/lkjmc/structure/lobby.nbt`, reload the datapack, load the destination chunks, and run `place template lkjmc:lobby -67 15 -63`. The structure occupies x -67…64, y 15…102, z -63…66. Protect at least x/z -72…72, y 10…110 against edits, PvP and hostile spawns, and disable unsafe teleport items and ordinary player flight. Set the biome to plains and configure weather as desired.

**The island has exposed edges. An adapter must rescue any player below y=45 to the exact arrival position, disable fall damage, and handle players outside the protected region.** Enable and test this behavior before admitting players, including Bedrock clients. Vanilla world spawn can select a roof; use an exact-position join and respawn hook as well as `setworldspawn 0 71 0 180 0`. The flood-fill checks reachable surfaces, return paths and void exposures; edge exposures are explicitly counted and accepted only under the required rescue contract. It is an approximation, not a physics proof or an implementation of the adapter.

## Adapter hooks

Coordinates assume the placement above. The adapter owns all behavior, localization and labels. The empty lecterns are interaction markers, not populated books; make the category visible in a Bedrock-compatible way and route interaction with each lectern to its directory. Handle empty or unavailable categories. Preserve markers on regeneration.

- Arrival and return: `(0.5, 71, 0.5)`, yaw `180`, pitch `0`.
- Survival / plugin worlds: lectern `(-3, 70, -29)`, approach `(-3.5, 69, -26.5)`.
- Modded worlds: lectern `(29, 70, -3)`, approach `(26.5, 69, -3.5)`. Provide proxy routes and direct addresses as appropriate.
- Creative / minigames: lectern `(-29, 70, 3)`, approach `(-26.5, 69, 3.5)`.
- Fall protection: rescue below y=45 to arrival, plus an out-of-region rescue; disable fall damage.

Regenerate and re-run safety and visual checks whenever the terrain or hooks change.
