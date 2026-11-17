# 失敗作の展示室

One ordinary public Creative server: `shippaisaku`, display name `失敗作の展示室`,
description `ボツになったロビー案を、そのまま歩けます。`. The platform stores one name;
no extra locale table is introduced. English if a locale table is added later:
`Gallery of Failed Attempts` / `Lobby drafts that did not make it, left as they were.`

The six north bays retain their independent dimensions and original arrivals.
The south bays add proto, last, forest, town, isles and maze, west to east. The
north trees bay leads to baobabs; its second gold plate leads to the oak, whose
return leads to the hall. Twelve exhibits therefore use thirteen dimensions.
The only changes inside exhibits are the specified return/transfer plates, their
polished deepslate support blocks and waxed signs. No terrain is translated or
recomposed. Visitors use Adventure mode, can fly inside exhibits, and cannot edit,
take damage, lose hunger, use entities or open inventories. `/hub` belongs to the
platform adapter. This plugin adds no chat, title, book or hologram.

Paper 26.2 build129 (the lobby runtime) loads these Bukkit-created worlds as
native independent dimensions. Its 26.2 world-folder migration is allowed on the
assembled copy. The small original MIT plugin performs loading and protection;
no external world manager is installed. The hall is the default void world.
The hall has a43-block x interior and a9-block z interior, with3-wide recesses
two blocks deep in each long wall, five-high deepslate brick walls and a dark
oak ceiling. Arrival is(-20.5,65,4.5), facing east. North bay plates remain at
x=-15,-9,-3,3,9,15,z=-2; south plates mirror them at z=10. Lanterns over the
bays and at both ends cover the floor, including recesses. Audit every reachable
floor block on Paper after loading its chunks; the required block light is8.

## Inputs and reproduction

All large inputs, generated JARs, worlds and receipts belong in git-ignored
`.local/exhibits/`. Nothing here requires building Rust. Install
`requirements.txt` in an isolated Python environment. Historical `build.py` also
uses WorldPainter2.27.1 (archive SHA256
`c3eb13d42e1e7a27554cdc92e6af2d9c742043e7eb2522f4f80fff5db6d835c6`).
`prepare-sources.py` copies only dependencies from the finished trial checkout,
creates detached worktrees under the requested output, then runs the original
seeded builders there. It never runs or edits the live landscape checkout.

```sh
python worlds/exhibits/prepare-sources.py \
  --trials /path/to/lkjmc-lobby-tooltrial-20261116 --output .local/exhibits
python worlds/exhibits/assemble.py --sources .local/exhibits/sources.json \
  --output .local/exhibits/server
python worlds/exhibits/build-plugin.py --jdk /path/to/jdk25 \
  --libraries /path/to/pinned/compile-libs \
  --output .local/exhibits/server/plugins/FailedAttempts.jar
python -m unittest discover -s worlds/exhibits -p 'test_*.py' -v
```

The compiler inputs are pinned in `compile-sha256.json`; the API is Paper
`26.2.build.129-stable`, with Adventure5.2.0, JetBrains annotations26.1.0 and
Guava33.6.0-jre. These are compile-only dependencies, never bundled in the JAR.
The build uses a fixed archive timestamp and stable entry order. Generated NBT
gzip headers also use timestamp0, so identical saved inputs produce identical
payload bytes.

`assemble.py` preserves each retained compressed Anvil chunk's exact payload and
timestamp, discarding chunks beyond a bounding square of150 walking blocks plus
12 render chunks (192 blocks) around arrival. It emits a receipt with retained
payload SHA256, chunk bounds/counts, source shots, grounded arrivals and return
positions. Source `level.dat` player data is removed in the copy; player files,
entities and POI data are not imported. The worlds retain authored block states.
The hall and marked plates are generated idempotently on startup.

The picture rig's shot Y values were passed to spectator feet. The gallery uses
the unchanged x/z/yaw/pitch and grounds the player's0.6-block-wide collision box
on the existing surface. At integer x=-100 the mesh/SDF camera straddles a
four-block terrace edge, requiring feetY117; no block is added under arrival.
All pictures use time6000, including pass59's arrival (the separate night picture
is not an exhibit). Weather stays clear. A step that would leave the150-block
horizontal radius is refused: the visitor stays where they stood and can turn or
walk back, and is never sent to the arrival for reaching the edge (`Bounds.java`).
Descending below the recorded terrain threshold still returns the visitor to that
exhibit's arrival, as does being found more than eight blocks outside the radius. Historical terrain usesY-63; the generated void exhibits use their
lowest solid terrain altitude.

| Bay | Source | Arrival shot |
| --- | --- | --- |
| pass31 | application landscape checkpoint `d68cbfd` | `shots.json:arrival` |
| pass59 | landscape checkpoint `0986a56` | `shots.json:arrival` |
| mesh | finished trial `mesh-world` | `mesh-shots.json:mesh-eye` |
| sdf | finished trial `sdf-world` | `sdf-shots.json:sdf-eye` |
| cliff | stamped `tectonic-world`, not generated9216-chunk source | `tectonic-shots.json:tectonic-eye` |
| trees | `human-world` and `eztree-world` | `human-eye`, `eztree-eye` |

## Additional sources and deterministic generation

`prepare-additional.py --landscape /read-only/landscape --trials /read-only/trial
--template .local/exhibits/server-v8/exhibit_pass31 --output /new/output` rebuilds
only its own detached worktrees, under the supplied output. Run it with the pinned
Python requirements installed. It records exact commits and elapsed times.

| South bay | Source | Arrival |
| --- | --- | --- |
| proto | `fa8a1e926d427fcc165148d16b44c2608d4ac5f0` | `shots.json:arrival` |
| last | `595ea6a7cd004b216490e249f7538ec55f7a7362`, pass99 | `shots.json:arrival` |
| forest | original trial `human-world`, eight small trees | `human-forest-shots.json:human-forest-east-eye` |
| town | original landscape trial `placement-world`, thirty small houses | `placement-shots.json:citygen-terrace-arrival` |
| isles | original `generate-isles.py`, seed202611160817 | generated `isles-eye` |
| maze | original `generate-maze.py`, seed202611160818 | generated `maze-eye` |

The requested prototype commit136c967 contains only the tool document and no
builder. The authorized fallback fa8a1e9 is the earliest available prototype
builder. The last pass number99 is recorded in that commit's `PASSES.md`.
The east forest photograph faces a different patch; the baobab crossing is hidden
behind foliage and buildings when looking back. The western forest photographs
show the baobab, so they are not used for arrival. Only the composed world is
served; no extracted schematic or asset collection is included.

`mill` is skipped: its camera is at Y128.6 over groundY59. There is no standable
surface near its photographic eye position. A new arrival platform is prohibited.
The prescribed first reserve, maze, fills that bay after isles. `source` is omitted:
unchanged Tectonic terrain is another tool's output, rather than our arrangement.
No downloaded finished map or large finished build is added.

The islands use seeded three-dimensional cubic value noise, bounded by analytic
ellipsoid envelopes and rough top caps. Exposed top voxels become grass and dirt;
stone remains underneath. Seeded oak positions are emitted as a private build plan.
The pinned Paper rig calls Minecraft's actual oak feature with explicit Java Random
seeds, before visitor protections are registered. This is a one-time build step;
export removes the plan. Production startup only loads the baked trees. The maze
uses a seeded iterative recursive backtracker on900 cells within61 by61 blocks,
three-block leaf walls and a central lantern post. A breadth-first traversal checks
that the center is reachable from the entrance. Neither new exhibit downloads parts.

Run `extend-server.py --base /six-source --sources /additional-sources.json
--output /new-gallery` to copy the original seven dimensions byte for byte before
Paper loads them. It checks file hashes, preserves every old arrival/return position,
and emits a lossless crop receipt. Build the pinned plugin into that copy, then
use `serve-rig.py` and the existing real-client rig for native acceptance. Stop it
cleanly and run `export-source.py --rig /accepted-rig --output /clean-import-source`.
The exporter requires the released session lock and a clean save, strips player and
session files and the one-time generation plan, and retains the native dimension
registry and region files. No coordinate rewriting occurs.

Paper26.2 consolidates dimensions below `world/dimensions/minecraft/`. Freeze
normal joins for the update and inspect the target's start history before choosing
an export. A never-started six-world target retains legacy Bukkit folders: use
`export-source.py ... --legacy-base /new-gallery` to keep that layout and all seven
historical worlds byte-identical, carrying only the new islands' baked native
regions back into their original child folder. A fully started target has migrated
folders: use the default native export. A mixed or interrupted layout requires a
normal replacement server. Paper refuses to overwrite competing legacy/native
region files, as the disposable overlay acceptance check confirms. Do not combine
the layouts. No direct deletion of live world folders is part of the update.

In the native export the root `level.dat` and dimension registry carry all the
dimensions; an import report with one world root does not mean one exhibit exists.

Use the canonical GitOps schema2 packer (`ops/minecraft-migrate.py`), with the
assembled source mounted read-only, and runtime `paper:26.2:129`. The guest must
have the platform's minimum standard profile:4096MiB RAM,2000CPU millis; the
source JVM uses512MiB initial/2GiB maximum heap. The reviewed VM image imposes a16384MiB minimum disk, which holds the small
world bundle and managed runtime. Import never starts Minecraft. Use normal
root-only `admin-command` requests for creation/import/power, preserving request
UUIDs and receipts. Publish public visibility and Creative metadata through the
platform's existing authorization/observation paths, with truthful observed state.
Do not edit the application or database directly.

## Validation

`serve-rig.py` starts only a disposable loopback-bound copy, with a private Unix
console socket. `exhibits-audit` is console-only: it loads every arrival and every
plate destination and checks collision clearance/support, and measures block
light across the hall floor. Wait for a client to load the hall before reading
lighting; unloaded light sections initially report0. Test actual walking plate
transfers with the existing Mojang26.2 client rig before production import.
A startup error shuts down the server rather than admitting unprotected visitors.
The longest descriptions use all four native lines of the right sign, within the
90-pixel text width; their exact characters are retained. The plugin is required
in production. The ordinary proxy implements `/hub`, independently of this plugin.

## Sources, credits and rights

See the finished tool trial's `worlds/lobby/landscape/TOOLS.md` and `TRIALS.md`
(2026-11-16). Credits belong here, not on visitor signs.

- **minecraft-citygen**, its contributors, revision
  `58ef3c8a70c7b0aa6f82b22c0f7cbae64dd949ac`,
  <https://github.com/chengmarc/minecraft-citygen>, Apache-2.0.
  Pass59, pass99, town and the trial base worlds incorporate medieval pieces extracted from its
  bundled world, mirrored/recolored and placed by the original trial scripts.
  [Full license](notices/minecraft-citygen-Apache-2.0.txt) is retained. No NOTICE
  file exists in the pinned source. The gallery only crops these derived worlds.
- **minecraft-build-design**, copyright2026 yimeng-YM and contributors, MIT,
  revision `e6b2b65d83ba28e67d49406579f3bc68749d0db4`,
  <https://github.com/yimeng-YM/minecraft-build-design>.
  The town trial world also retains the original tool-generated windmill and house;
  it is served unchanged even though an independent mill bay is skipped.
  [MIT notice](notices/minecraft-build-design-MIT.txt) and
  [upstream third-party notices](notices/minecraft-build-design-THIRD-PARTY.md)
  are retained. No viewer bundle, Gradle wrapper, texture, game binary or font from
  that tool is distributed in the gallery bundle.
- **Kenney Castle Kit2.0**, Kenney / <https://kenney.nl/assets/castle-kit>, CC0-1.0.
  GLB modules from mirror revision `83e2f3c1cb8e88cac430f7098006d8c5ae36f126`
  were voxelized in the mesh trial; no separately sourced textures were added.
  [Kit license retained](notices/Kenney-Castle-Kit.txt).
- **Nucleation0.12.3**, copyright2025 Schem-at, MIT, inspected source
  `f2fb59f7708a4715878f349d0612bf8ba2b069ec`,
  <https://github.com/Schem-at/Nucleation>. Used for mesh/SDF/oak conversion;
  its software is not distributed with this gallery.
  [Notice retained](notices/Nucleation-MIT.txt).
- **Tectonic3.0.25**, Apollo / Apollounknowndev, MIT,
  <https://modrinth.com/datapack/tectonic/version/CmzMQNDL>.
  The cliff is generated output from seed714213, cropped and rotated/blended by
  the original trial; the datapack is not included. Release SHA512:
  `7b3c5dee391337b21bdfee5362f4a986417b4fffd6aa617dddaf3444b729b326e3651e7cd87cd7d68d39c301d28767648753784cd50f0a94eda904f85cd6d5bd`.
- **Lentebriesje**, African tree schematics obtained from TreeRepository0.2,
  CurseForge file2522975 (2018-01-22), bundle SHA256
  `a7b9188c884f8e38882233ef5a8c37fd244ab649a699814670855009ec95798a`.
  <https://www.curseforge.com/minecraft/bukkit-plugins/treerepository/files/2522975>.
  The author's [project-use grant](https://i1322.photobucket.com/albums/u574/lentebriesje/12_zpsa609eb0c.png)
  permits using trees in projects, with optional credit, but prohibits redistributing
  the set/schematic grid. Only the composed trial world is served. AFR1L is doubled
  at(-14,79,-65); AFR1S,AFR2S,AFR3L,AFR4L,AFR5L,AFR6L,AFR7L,AFR8L are the eight
  shore trees. No schematic, tree grid, plugin bundle or complete set is distributed.
- **ez-tree**, copyright2024 Daniel Greenheck, MIT,
  <https://github.com/dgreenheck/ez-tree>, revision
  `dcf309bd86bd521083d9c70f01f2de45fdc7c457`, Oak Large, seed714213,82-block nominal
  height. The trial used **Three.js0.167.1**, copyright2010–2024 three.js authors,
  MIT, <https://github.com/mrdoob/three.js/tree/r167>.
  Neither software nor bark/leaf photographs are included in this gallery.
  Full [ez-tree](notices/ez-tree-MIT.txt) and [Three.js](notices/three-MIT.txt)
  copyright/permission notices are retained alongside these generated assets.

No assets with unresolved serving rights are included. The original geometry,
assembly scripts and protection plugin are covered by [MIT](LICENSE); this does
not replace the separate grants for incorporated artwork above.

## Bedrock entry without changing the application

The managed runtime descriptor currently returns `bedrock:false` on every state
settlement, even for the lobby's exact Paper version. Production therefore uses
the ordinary custom-JAR option with the **same physical Paper26.2-129 artifact**,
SHA256 `b1d8f6bfa1b6101fa8e947b53041cb3bdf5540e7b83b6547ca19ba7edefeb083`.
Its platform runtime is null; the operator-supplied import reference remains
`paper:26.2:129`. This is a platform engine-label difference, not a game-version
or geometry change. The legacy status path preserves independently verified
ingress grants.

During a normal construction inspection (game inactive), the root operator uses
the installed guest bootstrap/install helpers to install the pinned JAR and the
same managed Paper Velocity-forwarding configuration. The custom launcher remains
Java25 with a jar launch and no descriptor; import retains these protected
network values. No host/Core credential enters this VM; only the ordinary game
forwarding secret is installed. Close the inspection, import the immutable
schema2 world bundle and leave the VM stopped. Do not edit Core records directly.

The actual deployed Geyser JAR has SHA256
`3ef64b8afe8778873c06e55e89a73f8109214781ab1f964636031a52d2eee619`;
its embedded MinecraftCodec declares Java26.2/protocol776, matching the Paper
runtime. No additional translator is needed for this tuple. Verify backend776,
proxy status, every dimension/plate destination, adventure protection and the
installed runtime hash before a truthful host observation grants `proxy_join`,
`vanilla_client` and `bedrock`. Then publish public/Creative with the supplied
name/description. If the owner's hour-long RAM/priority gate expires, retain explicit
local artifact, import and compatibility evidence, publish asleep under that
authorized exception, and record that production Done and native acceptance remain
unmeasured. Never manufacture a production runtime receipt. Actual authenticated
Java and Bedrock client acceptance is a separate measurement.
