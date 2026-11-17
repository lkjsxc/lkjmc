# 2026-11-17 cutover: measured Bedrock ingress grants

Custom runtime creation still defaults to `bedrock=false`: forwarding alone does
not establish protocol translation. Once the operator verifies the shared
proxy's pinned Geyser and translator deployment, the existing authenticated host
observation API can record a measured `bedrock` grant for a vanilla-compatible
server. Normal agent start/stop/status results preserve that explicit grant.
They never create one. Client-modpack runtimes and invalid descriptors still
explicitly deny Bedrock. This change installs no plugin and claims no real-client
acceptance; deployment and real-client checks are separate evidence.

The first join also stays queued while its exact host-authorized `server.start`
job owns the maintenance fence. Fresh runtime readiness is still required before
connection; backup, restore, stop, inspection and manual maintenance still refuse
joins. PostgreSQL route tests cover one initial Java/Bedrock request from sleeping
through the real host context to arrival, without resubmission.

A measured `protocol_translation` grant removes the native minimum-version UI
restriction for proxy-compatible, non-client-modpack servers. With Via installed,
the proxy pings the ready destination and asks Via for the exact protocol path;
unsupported pairs receive one version-specific line before connection. Without
Via, the existing native minimum gate remains. No dependency versions change.

# Minecraft migration readiness — integration/20261114

Assessed locally on 2026-11-14 against the consolidation plan in
`../gitops-mc-consolidation-20261114/docs/minecraft-consolidation-plan.md` and the
cutover worktree's `docs/minecraft-cutover.md`, `ops/minecraft-migrate.py` and
`ops/minecraft_ops.py`. Those worktrees were read only. No legacy server, production
host, SSH endpoint, deployment or existing service was accessed or changed.

The application now has a coherent creation/import/listing path for all 13 pinned
runtime/build entries. **The first Paper rehearsal is supported by the implementation;
no legacy server is yet accepted for production migration by this report.** Real
source hashes, complete world inventories, guest images, capacity, native clients,
forwarding and restores have not been tested here. “Supported” below means that this
branch can select the exact runtime and import its eligible data into a stopped
tenant, subject to the stated limits and missing acceptance work.

## What was corrected in this integration

- The two migrations numbered `0022` prevented clean database setup. Import remains
  `0022_server_import.sql`; runtime support is `0023_server_runtimes.sql`. CI now
  rejects duplicate or discontinuous migration numbers. Neither feature migration
  is treated as an already deployed production migration.
- Runtime writers now emit the common `listing` capability names:
  `requires_client_mods` and `modpack {name, version, link}`. The exact pack version
  is a separate optional listing field, displayed alongside its name. Descriptor input fields remain internal. Public presets,
  lists, details and in-game consumers agree on the listing. All 13 catalogue
  entries are in the shared Rust/Web/Java fixture.
- Managed imports bind `runtime_ref=software:version:loader_version` to the frozen
  target descriptor in Core and the agent. Presets and managed server views expose
  that reference. A different build is rejected before transfer.
- Hosting creation offers every exact runtime/build and can continue to its Import
  tab. Platform administrators submit a prepared bundle; authorized server owners
  see durable byte progress and verification without needing permission to inspect
  the administrator's private job. Ordinary owners cannot submit bulk imports.
- Import progress is reported during receiving and committing and survives empty
  host heartbeat acknowledgements. No multi-gigabyte world passes through the browser.
- Whitelisted proxy imports become invite-only. Direct client-mod imports preserve
  their existing visibility and native whitelist: changing them to invite-only
  would disable the public-only L4 gate. Imports never publish a private target.
- The old hard-coded lobby platform builder and dead import/profile stubs were
  removed. Hosting settings use the actual runtime-metadata command for descriptions,
  category, exact pack reference and idle timeout. Manifest-based spawn, district lecterns, approach labels and fall rescue
  are documented in [lobby wiring](lobby-wiring.md). No generator/structure was edited.
- Releases include the import packer and the relative guest policy modules it needs,
  plus the lobby manifest. A test loads the packer from an extracted temporary
  layout. Source CLI: `python3 ops/import_server.py`; release CLI:
  `python3 import_server.py`. Release building also checks the lobby fixture.

## Evidence and its limits

| Check actually run | Result and scope |
| --- | --- |
| `python3 scripts/dev.py test --locked --offline` | **163 passed**: 40 agent, 4 direct-ingress binary, 19 Core unit, 99 PostgreSQL integration, 1 system-message migration test. Dedicated loopback PostgreSQL 18.1, matching `pg_dump`; includes actual database dump/restore. Four Cargo/test workers maximum. |
| `python3 -m unittest discover -s tests/guest -v` | **56 run, 55 passed, 1 skipped**. The upgrade test refuses the sandbox's ancestor ownership rather than weakening its root-owned guest guard. Import tests exercise interruption/resume, bad chunks/hashes/NBT, partial commits, opaque plugin/SQLite bytes, typed properties, identity files and a synthetic **55 GiB** manifest. This is not an actual 55 GiB transfer. |
| Gradle `--offline --no-daemon --max-workers=2 -p plugins build verifyDependencyBytes` | Passed for common, Paper, Velocity, Floodgate-link and test fixture. Includes relocated lobby-manifest policy tests, current manifest parsing, shared listing and directory/route policy checks. No game server was started. |
| Web production build and state/API/locale/listing tests | Passed; **50 tests**. Build retains Vite's large-chunk advisory. |
| Web browser fixtures, one worker | **147 passed**. Creation/import/job-detail cases also passed in a targeted rebuilt-UI run. Includes every runtime/build choice and 8/55 GiB import progress for a non-platform-admin owner. |
| `python3 -m unittest discover -s tests/ci -v` | **39 passed**, including migration numbering and extracted import CLI checks. |
| `python3 scripts/server_artifacts.py --check` | 13 catalogue descriptors/pins validated. This checks catalogue integrity, not new downloads or legacy source-JAR equality. |
| Message authoring check / `cargo fmt` / `git diff --check` | Passed. |
| Design screens | 18 requested PNGs plus 2 unconfigured sign-in variants under ignored `tmp/screens/`; actual local Core and PostgreSQL, six synthetic servers, one 55 GiB import and one failure. No API fixture interception. Sign-in CTA uses a synthetic loopback issuer; authentication uses a development session, not real OIDC. All started processes stopped. |

The runtime launch-template tests cover each pinned engine. Installer execution is
simulated in guest tests; no real Forge/Fabric/NeoForge installation, Incus tenant,
licensed client, Geyser/Bedrock, console device or WAN route was exercised. The lobby
fixture proves manifest coordinate/filter policy, not physical NBT placement or real
lectern interaction. A clean-source release archive and the full CI protocol lane
were not built/run in this uncommitted worktree.

## Import, storage and preservation rules applying to every server

Production targets require at least **16384 MiB** of storage. Payload bytes must fit
the selected target's `storage_mib` and the owner's allowance. There is no 1 GiB or
60 GiB bulk-import ceiling. A manifest is bounded to 200,000 combined files,
directories and exclusions, 32 MiB encoded metadata, paths of 240 UTF-8 bytes, and
8 MiB chunks. The verification result is separately limited to 1 MiB and 3,000
identity entries. Every discovered `level.dat` must parse; the primary `level-name`
must have a verified `level.dat`. Total bytes alone do not establish that all worlds
registered in Multiverse or mod configuration were included.

The guest needs free space for the full incoming payload plus 64 MiB, while keeping
current destination files. The host separately checks actual pool reserve and owner/
host allocation. Bundles, import staging, replaced files, snapshots and backups all
consume storage. An **81920 MiB target is a starting point for the first empty-target
55 GiB import, not a guarantee for a second full import**: a new bundle/job stages the
whole payload again and retains replaced files. Measure all copies before final sync;
use a larger target or a separately reviewed retention/delta procedure. No automatic
pruning, deletion propagation or bounded-delta import interface exists here.

Eligible `plugins/`, `mods/`, `config/`, datapacks, world/dimension directories,
playerdata, SQLite WAL/SHM and other plugin data are copied as opaque bytes, verified
before and after installation. No economy/home/UUID/DB conversion or semantic
validation is performed. Files are owned by the destination game user and normalized
to mode 0600; original numeric UID/GID and executable bits are not preserved.

This is **not an unrestricted copy of the source tree**. Managed forwarding/control
paths, launchers, libraries, run scripts, runtime caches and hidden paths are excluded
and reported. `bukkit.yml`, `spigot.yml` and legacy `paper.yml` are excluded in full;
`config/paper-global.yml` is also managed. Source runtime libraries/argfiles are
recreated from pinned installers and frozen by the build receipt, not copied as-is.
Other JARs in plugins/mods retain their bytes unless they collide with a managed path.
A differently named source copy of FabricProxy-Lite can still duplicate the managed
component; inspect source mod IDs/hashes and resolve that explicitly before startup.

Only the allowlisted gameplay subset of `server.properties` is installed. Bind,
port, RCON and authentication stay managed; omitted keys are reported without values.
For example, `generator-settings` and resource-pack settings are not imported by the
current allowlist. Full source properties remain in the private receipt. Source
`ops.json`, whitelist and both ban files are carried unchanged; membership reservations
map active native UUIDs, not names. Original Floodgate link state, proxy credentials
and linked UUID parity need a separate protected ingress migration.

Imports overlay the stopped target and retain previous files; destination-only files
are **not deleted**. Import completion leaves the VM/Minecraft stopped. A later explicit
start is required. Interrupted work resumes the same request/job/bundle; do not replace
a bound manifest or clear maintenance manually to start an unverified tree.

## Per-server assessment

“Data supported” in the table means the rules above, not unrestricted whole-tree
parity. The cited tests are implementation evidence; **none used a real legacy tree**.
The plan's sizes are apparent GB/MB and have not been remeasured as bytes.

| Legacy server | Exact target and implemented status | Data, size and plugins/mods | Entry and evidence still missing |
| --- | --- | --- | --- |
| **unkmanmc — first rehearsal** | **Supported**: Paper **1.21.11 build 116**, Java 21, `paper:1.21.11:116`, pinned `server.jar`. | World **940 MB**, all dimensions and any eligible plugins/data can be imported. Use at least 16 GiB target storage after measuring the entire tree. No plugins are named in the plan; their absence is not verified. Native WL 3 / OP 2 stay native; mapped WL/OP memberships are tested. | **Proxy**. Exact-build creation, mismatched-build rejection, import authorization/progress, proxy policy and identity settlement pass. Still need source-JAR SHA comparison, complete dimension/config inventory, native Java/Bedrock UUID and WL-in/out/OP-level tests, save/restart and tenant backup/restore. This is the earliest candidate, not an accepted production move. |
| **zenmc04** | **Supported**: Paper **1.21.11 build 130**, Java 21, `paper:1.21.11:130`. | World **29 MB**. Voice Chat, WorldEdit **7.4.2**, zenbukkowa JAR/config/SQLite can retain bytes; minimum 16 GiB target. Runtime-owned paths are exceptions above. | **Proxy**. Catalogue/launch/listing and generic plugin-byte import tests pass. Need zenbukkowa save/reload and semantic SQLite fixtures, all 12 native OP entries, source artifact hashes, voice-feature scope and normal acceptance. |
| **pcrykh** | **Supported**, completeness unproven: Paper **1.21.8 build 60**, Java 21, `paper:1.21.8:60`. | Main **2.1 GB**, nether **196 MB**, end **971 MB**, plus **Soliy_Ocean and world_soliy of unknown size**. Multiverse-Core **5.5.0**, pcrykh.jar and WorldEdit are eligible opaque data. Cannot finalize disk allocation from the current inventory. | **Proxy**. Generic multi-level.dat verification and exact runtime tests pass. Must enumerate/size all five world groups and nested dimensions, compare Multiverse registrations, portals and known coordinates. Import does not automatically detect a configured world missing from the snapshot. |
| **powerstonemc** | **Supported**: **Folia 1.21.8 build 6**, Java 21, `folia:1.21.8:6`; no conversion to Paper. | World **0.85 GB**, directory **1.1 GB**, spark/data eligible; minimum 16 GiB target. | **Proxy** with modern forwarding; no Paper adapter is injected into this tenant. Folia launch/listing policy and generic import pass. Need real region-thread/save behavior, spark, WL 5 / OP 1, dimensions and sleep/wake acceptance. |
| **uvfzab** | **Runtime/data path supported; not ready unchanged**: **Forge MC 1.20.1 / 47.4.10**, Java 17, `forge:1.20.1:47.4.10`, exact Forge `unix_args.txt` coordinate. | World **21 MB**, directory **912 MB**, **331 mods / 601 MB**. FTB Quests/Teams, Mine and Slash, KubeJS/CraftTweaker, scripts/config/defaultconfigs are eligible. Libraries/launchers are rebuilt, not imported. Catalogue profile is 12 GiB RAM / 6 vCPU; disk minimum 16 GiB plus measured copies. | **Direct D1**, proposed `lkjsxc.com:25592`, client pack required. Real-Core direct credential/wake checks and whitelisted-direct import visibility regression pass. Disable legacy PCF forwarding/auth bypass in a reviewed target-only change; compare old forwarded and new online UUIDs. Exact client pack, all mods, quests/teams/ownership, native WL 3 / OP 1, installer dependencies, real clients, DNS/router/port and rollback remain unaccepted. |
| **kunshimc2** | **Supported runtime/data path**: **NeoForge MC 1.21.1 / 21.1.265**, Java 21, `neoforge:1.21.1:21.1.265`, exact NeoForge argfile coordinate. | World **1.4 GB**, directory **1.8 GB**, **38 mods / 123 MB**; Create **6.0.10** / Aeronautics and eligible config retain bytes. Same 12 GiB RAM / 6 vCPU catalogue profile; disk minimum 16 GiB plus copies. | **Direct D2**, preserve `lkjsxc.com:25593`; online-mode stays native. Same direct/launch/import test evidence as Forge, no actual modpack boot. Need pack reference, Create mechanisms/containers/save, OP 2, real authentication/client access and restoration. The supplied cutover CLI explicitly does not switch this port. |
| **zddkll** | **Supported experimental runtime; client acceptance blocked**: **Purpur 26.3 build 2637**, Java 25, `purpur:26.3:2637`. | World **568 MB**, directory **810 MB**, Hurricane **2.1 b4** and eligible data/config; minimum 16 GiB. Purpur configuration can copy, but excluded Spigot/Paper settings need reconciliation. | **Proxy** intended. Catalogue/launch/import only. This release pins **Geyser 2.11.3 build 1254**, held below 2.12.x because 2.12.x targets Java 26.3 while the pinned Paper is 26.2; the plan requires reviewed **2.13.2 build 11** parity and skin fixes. Bedrock capability flags are not acceptance evidence. Need 26.3 Java/proxy compatibility, new items/recipes, bamboo enabled / dripstone disabled, movement/collision/flight/sleep rules, actual Bedrock and console tests. |
| **vouhcz** | **Supported**: **Purpur 26.2 build 2633**, Java 25, `purpur:26.2:2633`. | World **5.3 GB**, directory **5.6 GB**; eligible Purpur/plugin data retain bytes. Minimum 16 GiB may fit one empty-target import; measure staging and repeated imports. | **Proxy**. Catalogue/launch/generic import pass. Need headless-piston configuration and behavior, dimension travel, source hashes, OP 2, save/wake and restore. Full excluded config parity is not established. |
| **zenmc01** | **Supported server-only Fabric runtime/data path**: **MC 1.19.4 / Loader 0.19.3**, Java 21, `fabric:1.19.4:0.19.3`; pinned installer and FabricProxy-Lite **2.5.0**. | World **319 MB**; Unusual SkyBlock **v13.2.4α2** datapack, fabric-api, NoChatReports and voicechat data can copy; minimum 16 GiB. Managed forwarding mod/config is replaced, not copied blindly; check differently named duplicate mod JARs. | **Proxy**, vanilla Java clients intended; no client modpack required. Server-only Fabric listing and guest forwarding/launch tests pass. Need real 1.19.4 forwarding through the new lobby/protocol stack, datapack progress, OP 8, Java without mods and actual Bedrock compatibility. No native acceptance has been performed. |
| **lkjmcsmp — last** | **Supported runtime and bounded transfer design; large-world operation unaccepted**: **Folia 1.21.11 build 14**, Java 21, `folia:1.21.11:14`. | **48 + 5 + 2 GB**, directory **55 GB**, 129 playerdata entries. lkjmcsmp **0.1.0 SQLite**, spark/voicechat/NoChatReports remain eligible opaque data; no economy merge. Start with at least 81920 MiB for an empty target, and recalculate for full final re-import/previous copies. Grant backup allowance above the measured export, e.g. 131072 MiB, and physical host/archive capacity separately. | **Proxy**, independent custom tenant, not the new official progression server. Synthetic 55 GiB manifest, >4 GiB Core/UI progress, allowance/pool/streaming-backup tests pass; no real 55 GiB copy/export/restore or Folia startup. Compare final economic owners/ledger/homes/parties/achievements (plan baselines 19/2886/122/9/334), all dimensions/UUIDs, long save times and console/Bedrock behavior. Current stop timeouts and full-copy final-sync capacity must be resolved before migrating this server. |

Archive-only entries were also checked against the catalogue: **lcrukv** has Paper
**1.21.4 build 232** / Java 21 support (`paper:1.21.4:232`, plan 61 MB), but is
intentionally retained rather than migrated because the new lobby replaces it.
**zenmc02** has no `level.dat` and is rejected by the normal import contract.
**zenmc03** (Paper **1.21.10 build 130**, DataVersion 2730, plan 681 MB) has no
startable preset and must remain archived. Uninventoried HDD worlds such as
atsushimc have no readiness claim and remain outside the task. No archive was started.

## Migration-tool interface comparison

| Boundary | What this branch provides | Match with the supplied GitOps tool |
| --- | --- | --- |
| Target creation | `POST /api/v1/commands`, command `server_create` with `software`, `version`, **`loader_version`**, allocation, visibility, name and owner session; creation provisions a stopped tenant. `GET /api/v1/server-presets` gives exact choices and `runtime_ref`. | The migration tool does not create a target. Its operator-supplied declarations must be compared with the target and actual source hashes. The cutover example's 4096 MiB **disk** is below the production 16384 MiB minimum. |
| Submission | Same endpoint, envelope `{"request_id":"UUID","command":{"type":"server_import","id":"TARGET_UUID","bundle":"BUNDLE_UUID","manifest_sha256":"64-lowercase-hex","runtime_ref":"paper:1.21.11:116"}}`. Request UUID is the idempotency key. | The tool deliberately makes no application API call. Its receipt supplies bundle UUID/hash; the operator must still stage the bundle and submit it. There is no `lkjmc import` subcommand or bulk tar-upload endpoint. |
| Authentication | A currently authenticated **platform administrator** browser session, `lkjmc_session` cookie, matching `x-csrf-token` and the configured public **Origin**. A target owner/server administrator alone cannot submit. Host service credentials authorize host polling/acknowledgements, not this browser command. | No mismatch in the tool (it has no API credentials), but the manual handoff must specify these requirements. Do not use a host/direct token as a bearer substitute. No secrets belong in CLI output or this document. |
| Bundle layout | `<agent state_dir>/imports/<BUNDLE_UUID>/manifest.json` and `chunks/<sha256>`; private root-owned directories and files (0700/0600). Schema 1 contains `runtime_ref`, `bytes`, `files`, `directories`, `excluded`; file/chunk hashes and sizes. Guest data lands under `/srv/lkjmc`; private receipts/staging under `/var/lib/lkjmc/imports/<JOB_UUID>`. | Schema, 8 MiB chunks, hashes, UUID directory and CLI umask match. GitOps output remains under its private campaign until explicitly transferred. Paths use the **bundle UUID**, not plan ID or target server UUID. Source checks and transport remain operator responsibilities. |
| Reference | Managed target reference is exact `software:version:loader_version`, exposed by Core and checked again by the agent. Custom-JAR references remain operator supplied. | GitOps `plan()` currently accepts an arbitrary nonempty reference and independent version declarations. It can produce a bundle that this Core correctly rejects. Compare all four values before creating the plan. |
| Limits | 200,000 combined entries, 32 MiB **actual manifest bytes**, 1 MiB result, 3,000 identity reservations, 240-byte relative paths, target/owner/host capacity. Filesystem links/special files/mount crossings fail closed. | Chunk format matches. GitOps has a stricter 16 MiB saved-plan cap, does not preflight the full Core/guest result envelope, and checks a differently serialized manifest length; see changes below. |
| Progress/report | Authorized server administrators can read `GET /api/v1/servers/<id>/import-report`, including job phase/bytes/state, verification and current identity reservations. Detailed job reads remain actor/platform-admin scoped. | No report polling is implemented by GitOps. Its `bundle-prepared` receipt correctly does **not** mean imported, verified, started or accepted. |
| Overlay, start and rollback | Overlay with previous-file retention; no deletion propagation. Same job resumes interrupted effects. No auto-start, no general whole-tree rollback command, no reverse migration API. | A fresh GitOps plan/bundle is a full import, not the consolidation plan's proposed bounded delta or delete sync. NAT rollback alone does not preserve progress or fence legacy writers. |

The ordinary `/api/v1/servers/<id>/artifacts` multipart upload is a separate,
owner-authorized **1 GiB** path. It is not the bulk-import interface. The migration
bundle tool already avoids it. This branch does not implement remote source capture,
SSH transport, legacy write fencing or routing cutover.

## Precise changes needed in the GitOps worktrees

These are findings, not edits to those repositories.

| File and function/section | Required change |
| --- | --- |
| `gitops-mc-cutover-20261114/ops/minecraft-migrate.py`: `EXCLUDED`, `excluded()` | Add **`config/fabricproxy-lite.toml`, `fabric-server-launch.jar`, `fabric-server-launcher.properties`, `mods/fabricproxy-lite.jar`, `run.bat`, `run.sh`, `user_jvm_args.txt`** to mirror this branch's managed policy. Otherwise bundles containing those files are rejected at `import_begin`. Retain the explicit identity-list/server.properties administrator exceptions; do not blanket-exclude all config or mods. Version/check the shared policy rather than silently letting copies drift again. |
| Same file: `plan()` and `apply()` | Require `runtime_ref == f'{loader}:{minecraft_version}:{loader_version}'` for these managed catalogue runtimes, validate the tuple against the selected release catalogue/target view, and compare snapshot runtime JAR hashes/installer coordinates with its pins. Current `versions` are operator declarations, not detection; `source_sha256` does not make them true. Keep the evidence for excluded libraries/launchers. |
| Same file: `inventory()` and `apply()` manifest publication | Validate **the exact UTF-8 serialized manifest** that `write_json()` will publish against 32 MiB. The current `json.dumps(manifest)` check differs from the indented `ensure_ascii=False` output. Also preflight identity/report bounds and rejected managed paths before staging payload; validate `server.properties` and registered-world completeness or record the unresolved checks explicitly. Reject source mount crossings using root/device information, matching the guest file boundary. |
| Same file: `inventory()`; `ops/minecraft_ops.py`: `save()` / `load()` | The saved plan embeds manifest and evidence with repeated paths/chunk metadata and is limited by `backup.MAX_METADATA` to **16 MiB**, despite a 32 MiB import manifest allowance. Large-but-valid imports can fail planning. Keep large inventories as separately hashed private files with explicit bounded reads, or align the bounded plan limit after measuring them; do not remove limits globally. |
| Same file: `apply()` free-space checks | Recalculate peak staging for agent bundle, guest incoming tree, existing target, retained previous files and backup/snapshot copies. A second full 55 GiB job is not a <=16 GiB delta. Document retention and destination-only files; do not imply deletion sync or complete-tree replacement. Root private bundle space and the managed agent/archive volume are distinct budgets. |
| `gitops-mc-cutover-20261114/docs/minecraft-cutover.md`: snapshot/bulk import section | Replace the Fabric example's `--storage-mib 4096` with at least **16384** for production (after full inventory), and show `fabric:1.19.4:0.19.3`. Add the exact command envelope, platform-admin session/CSRF/Origin handoff and report endpoint above. An extracted application release uses `python3 import_server.py`, not a nonexistent application `import` CLI. |
| Same document: prerequisites and rollback sections; consolidation plan §6/Stage 0 | Reconcile the older off-host-backup prerequisite with the owner's newer local consistent snapshot/restore decision. Replace NAT-only rollback guidance with persistent writer/wake/route fences plus latest stopped data reverse-sync and identity/semantic checks. `minecraft_ops.run()` only executes guarded commands and `stopped()` only witnesses a moment; neither implements the persistent legacy restart fence. Do not alter host/controller guards to work around these gaps. |
| Consolidation worktree `docs/minecraft-consolidation-plan.md`: §5 / Stage 2 capacity and release inputs | Pin the final application release with unique migrations 22/23; publish the same exact runtime catalogue to Core and agent; reconcile **14** planned VM slots versus the bulk branch's illustrative **12** in `docs/server-import.md` with the actual address/project/host limits. Apply measured RAM/disk/archive/backup allowances rather than treating docs as deployed config. No capacity change was made here. |

## Application/acceptance gaps that remain

1. **Configuration parity:** no administrator merge for excluded Bukkit/Spigot/legacy
   Paper gameplay settings, no full properties parity, no original mode/UID manifest,
   and no semantic DB/game fixture validator. These are explicit differences from the
   consolidation plan's full-tree specification. Resolve for each target before its
   first start; never relax general owner managed-path protection to copy secrets.
2. **Exact legacy artifacts:** catalogue pins and frozen runtime receipts exist, but
   equality with each actual source JAR/Java image and complete installer outputs
   remains unmeasured. Forge-family libraries are regenerated. Keep unique source
   artifacts and compare receipts; do not silently upgrade or convert engines.
3. **Long saves:** `ops/guest/guest.py:systemctl()` still waits 150 seconds, generated
   `TimeoutStopSec` is 120 seconds, ordinary agent Incus calls allow 180 seconds and
   VM power-off uses `--timeout=90`. These do not meet the plan's 300+ second save,
   360/420-second stop and 900-second operation envelope. Import scans/installers
   allow 3600 seconds and startup classes allow 180/600, but those do not fix save
   shutdown. Coordinate timeout/fence/lease behavior and measure before large SMP/
   modpack migration; do not demonstrate safety by force-killing a saving JVM.
4. **Ingress/client acceptance:** Geyser/skin/broadcaster parity, 25592 reservation,
   native online-mode/PCF differences, Fabric forwarding, actual Java/Bedrock/console,
   IPv4/IPv6/DNS/SRV, external reachability and persistent old-stack fences remain
   GitOps/isolated acceptance work. No public port was opened here. Direct ingress
   is public-only and native-authenticated, not lkjmc private/invite authentication.
5. **Recovery/scale:** no actual 55 GiB transfer/export/restore, bounded-delta final
   sync, deletion propagation, automatic import cleanup or reverse-sync workflow was
   exercised. Local snapshot/restore including Core/registry/bindings and the
   plan's semantic player-data checks remain required. The tested PostgreSQL
   dump/restore is not a substitute for a full tenant restore.
6. **Lobby installation:** hooks and fixture pass, but the separately rebuilt NBT
   still needs correct placement in the void lobby, a matching manifest and real
   spawn/lectern/rescue/Bedrock acceptance. No generated world asset was modified.

## First-server rehearsal: remaining work

For **unkmanmc**, use `paper:1.21.11:116`, Java 21, at least 4096 MiB RAM / 2000 CPU
millis and 16384 MiB disk (increase from the measured full tree and copy budget).
Create the stopped target for the intended owner, provision the exact catalogue
on Core/agent and grant the measured hosting/backup allowance. Validate the current
helper/autostart-disabled image. Correct GitOps's exclusion/reference handoff and
capture a clean, consistently fenced, read-only source snapshot with its source JAR,
all dimensions and original native lists/configuration evidence.

Then import privately, inspect hashes/DataVersions and pending identity reservations,
reconcile excluded gameplay settings, and explicitly start it for acceptance. Prove
WL-inside/outside behavior for the three entries, both OP levels, native Java and
Floodgate UUIDs/linked users, representative player inventory/builds, clean save and
restart, wake/return through the lobby, and restore to an independent tenant. Measure
save duration against current timeouts even for this smaller server. Retain the source
baseline and rehearse progress-preserving rollback before publication.

There is no known remaining local build/database/interface failure blocking that
rehearsal. Source/config parity, the GitOps handoff/fence/capacity, real ingress and
backup/restore acceptance are the remaining blockers; none were asserted complete
from synthetic tests or screenshots. Production deployment and cutover were outside
this task and were not attempted.

Local verification logs are retained under ignored `.local/integration-rust.log`,
`integration-guest.log`, `integration-gradle.log`, `integration-web-build.log`,
`integration-web-state.log`, `integration-web-fixture.log`, `integration-ci.log`,
`integration-screens.log` and `integration-signin-screens.log`. The screenshot gallery
is `tmp/screens/index.md`; it and the synthetic databases/sessions are not Git inputs.

## Root artifact transport for the owner exhibit correction

The existing root hosting CLI now permits `ServerInstall`, with the ordinary
stopped-custom-server checks and host installation job. A separate local-root
`admin-artifact --account UUID --server UUID --file /root/FailedAttempts.jar
--output /root/new-receipt.json` accepts only a bounded64KiB, root-private,
non-linked JAR from protected parents. It feeds that file into the same multipart
upload implementation as the normal owner API, preserving permissions, quotas,
generated object IDs and hash records. Current administrator/ban/merge state is
locked and rechecked in the upload transaction. No HTTP authentication path or
browser/player session is added. A PostgreSQL regression verifies exact bytes,
zero sessions and refusal after demotion even when the account owns the server.
This supplies the missing binary-artifact path for the requested exhibit plugin;
source approval, stopped inspection and actual production install receipts remain
separate requirements. No world/config change is implied by an artifact upload.
