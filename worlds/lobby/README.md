# lkjmc lobby: Three Gardens

The lobby is a sheltered commons, open to three distinct garden gates. A warm timber canopy marks arrival; paths radiate to a green survival grove, a copper-and-blue modded workshop, and a bright creative arcade. Each gate has a small directory pedestal facing the path: the gate identifies a category, while the directory can change as servers come and go. No gateway implies that modded players must disconnect. Low gardens and a continuous boundary ground the scene, while empty pockets beside the paths leave room for future destinations. Stone, spruce and pale walls provide a common architectural language; colored accents are reserved for wayfinding.

## Build and verify

The source targets the repository's Paper/Java **26.2** candidate (data version 4903). Run from the repository root with Python 3:

```sh
python3 worlds/lobby/generate.py
python3 worlds/lobby/generate.py --check
sha256sum .local/lobby/lobby.nbt
```

Compare the hash with `structure.sha256` in [manifest.json](manifest.json). The generated binary stays under the git-ignored `.local/`; source and manifest are the reproducible deliverable. Generation aborts if its walkability check fails. To check the palette against a 26.2 vanilla data-generator report, add `--blocks-report path/to/reports/blocks.json` to either command. The safety model checks reachable walking and jump surfaces, return paths and exposed void; it is an approximation, not a physics proof or a substitute for server protection.

For the local visual rig, `python3 worlds/lobby/preview.py fetch` verifies downloads against Mojang metadata and the Paper candidate hash, then `python3 worlds/lobby/preview.py shoot --out worlds/lobby/renders` places the template on a throwaway loopback server and captures the listed views. It requires the pinned JDK, Xvfb and software OpenGL. The rig accepts the Minecraft EULA for that local server; review it before running. It destroys its own `.local/lobby-preview/server` and `client` directories. Do not point it at a real world.

## Installation contract

Install into a **new, empty void lobby world**, not an existing world: the template contains only placed blocks and does not erase terrain or other blocks. Back up any world before changing it. Build the NBT and verify the hash above. In the lobby world's datapacks directory, create `lkjmc-lobby/pack.mcmeta` containing:

```json
{"pack":{"description":"lkjmc lobby","min_format":107,"max_format":107}}
```

Copy `.local/lobby/lobby.nbt` to `lkjmc-lobby/data/lkjmc/structure/lobby.nbt`. Enable/reload the datapack and, with the destination chunks loaded, run `place template lkjmc:lobby -38 63 -38`. The template occupies x/z -38…38 and y 63…77; it is not centered automatically. Verify the result before admitting players. Set the world spawn with `setworldspawn 0 65 0 180 0`; the adapter must use the exact arrival position and orientation below. Set the biome to plains and keep weather clear as desired. Protect the entire region x/z -38…38, y 63…78 and configure the lobby world border or equivalent so players cannot escape; disable block changes, hostile spawns, damaging PvP, unsafe teleport items and flight for ordinary players. Disable fall damage in this lobby and provide rescue below the floor as defense in depth. Vanilla world spawn can choose a surface on the pavilion roof; enable the exact-position join/respawn hook before admitting players, rather than relying on `setworldspawn` alone. Keep plugins, transfers and existing production configuration outside this build's scope.

## In-game adapter hooks

Coordinates are absolute in the placement above. The adapter owns behavior, localization and player-visible labels; the NBT has no entities, signs, redstone or embedded server names. Preserve these marker blocks when updating the directory.

- **Arrival:** spawn/return players at `(0.5, 65, 0.5)`, yaw `180`, pitch `0`, with safe lobby game rules. Send players here on initial entry and lobby return.
- **Survival / plugin worlds:** interact with the moss block at `(-3, 66, -24)`; approach from approximately `(-3.5, 65, -22.5)`. Label it “Survival” and open the current directory for that category.
- **Modded worlds:** interact with the oxidized copper block at `(24, 66, -3)`; approach from approximately `(22.5, 65, -3.5)`. Label it “Modded” and open the directory; eligible servers route through the proxy, with direct addresses offered where appropriate, not a forced disconnect.
- **Creative / minigames:** interact with the yellow terracotta block at `(-24, 66, 3)`; approach from approximately `(-22.5, 65, 3.5)`. Label it “Creative & games” and open the directory.
- Provide visible, localized labels at each plinth. Suggested wall-sign positions are `(-3, 66, -23)` facing south, `(23, 66, -3)` facing west, and `(-23, 66, 3)` facing east, attached to their respective marker blocks. Protect the signs and route interaction with either a sign or its marker to the same directory; support both Java and Bedrock clients. Keep labels readable from the approach and do not obstruct the walk-through. Handle unavailable or empty categories in the directory. The colored lintels and distinct roof crests are non-text wayfinding, not interaction targets.

The open south garden and the side pockets are reserved for growth. Add future routes without breaking the boundary or replacing these stable hooks; regenerate and rerun safety and visual checks after changes.
