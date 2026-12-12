# Server runtimes and connection contract

`ops/server-runtimes.lock.json` is the reviewed catalogue for Minecraft consolidation
plan §§1.2, 3, 4. It includes Paper 1.21.4 build 232, 1.21.8 build 60,
1.21.11 builds 116 and 130, and the existing 26.2 build 129; Purpur 26.2 build
2633 and experimental 26.3 build 2637; Folia 1.21.8 build 6 and 1.21.11 build 14;
Fabric 1.19.4 / 0.19.3 and 26.1.2 / 0.20.1; Forge 1.20.1 / 47.4.10;
NeoForge 1.21.1 / 21.1.265. Archived zenmc02/03 are not startable presets.
Java majors match the inventory (17 for Forge, 25 for 26.x, 21 otherwise).

Core's `LKJMC_SERVER_PRESETS` file and the host agent's `presets` array must contain
the same descriptors. A creation request includes `software`, `version` (Minecraft)
and `loader_version` (the build number for the Paper family). Omitting the loader
is allowed only when the catalogue contains one match. Core snapshots the complete
descriptor into `servers.runtime`; a catalogue update cannot silently upgrade a
server. The host verifies that this exact descriptor is admitted locally.

The Web create form is version-first, like a launcher: Minecraft version (newest
first, each naming its software), then the software offered for it, then the build
(newest by default). It copies the triple from one configured row and never sends
`runtime_ref`; "Another version" creates a custom-JAR server. An optional `settings`
document (same shape and validation as `server_settings`) becomes settings revision 1,
so the first start's `settings_apply` writes seed, world type, mode, difficulty,
players and distances before Minecraft generates the world. Because applying settings
replaces the editable `server.properties` keys, the form shows and submits every
starting value, including the host bootstrap's 40 players and 8/6 chunk distances.
Imports omit `settings`; the imported server keeps its own.

Creates queued before runtime descriptors keep the original Paper jar-install
contract, including the existing bootstrap configuration and prepared/committed
install receipts. Only successful provisioning publishes their resolved ingress
capabilities; later starts, stops and restores preserve those verified flags.

`GET /api/v1/server-presets` exposes the resource recommendations and public runtime
facts, excluding artifact URLs/hashes. Standard/large/modpack profiles are
4096/8192/12288 MiB and 2/4/6 CPU cores. Production creation and host provisioning
enforce the selected minimum. Client packs enforce it in development too. Heap
is RAM minus max(1024 MiB, ceil(15% RAM)); the 12 GiB pack gets 10444 MiB of heap.
Host capacity and owner quota checks still apply; these changes do not enlarge
production quotas or host capacity.

## Artifact and build boundary

`ops/server-runtime-sources.json` records official upstream resolution evidence.
Paper/Folia and Forge/NeoForge publish SHA-256 pins. Purpur downloads were compared
to its published MD5, then SHA-256 was calculated from those bytes. Fabric's fixed
installer 1.1.2 and FabricProxy-Lite 2.5.0 are pinned by SHA-256; the proxy component
was also compared to the author's published Modrinth SHA-512. No runtime URL uses
`latest` or `SNAPSHOT`. `python3 scripts/server_artifacts.py --check` validates pins;
without `--check` it populates `.local/artifacts/runtimes`, and `--offline` verifies
a populated cache. It never executes Java or installers.

During provisioning the host downloads only hash-checked inputs and pushes them
to the isolated tenant VM. The guest's `runtime_build` step runs Fabric/Forge/
NeoForge installers through a transient systemd sandbox as an unprivileged user,
with only an empty scratch build tree writable, four visible processors, and no
access to the world tree, forwarding secrets, or control receipts. It requires
the selected Java binary from the pinned guest image. Installers resolve their
version-specific official dependencies in this build step. Tenant public download
egress/DNS must be available; no additional host or private-network access is used.
Installer diagnostics stay in the guest if the build fails.

The helper validates the expected launcher/argfile and rejects links and unexpected
outputs. A durable prepare receipt records SHA-256 for **every generated file**,
including `libraries/` and argfiles, before installing it. Interrupted installation
resumes that manifest and refuses conflicting files. Subsequent boots verify the
manifest and pinned components. The initial installer dependency resolution is an
upstream operation; its complete output is frozen per server by the build receipt,
not claimed to have been reproduced or accepted in this development sandbox.

Launch is an argv template, never owner-supplied shell text. Paper/Purpur/Folia
use `-jar server.jar`; Fabric uses `-jar fabric-server-launch.jar`; Forge and
NeoForge use `@libraries/<exact Maven coordinate>/unix_args.txt`. The generated
`run.sh` supplies the same argfile, but is not executed as a shell. Memory flags
come from the descriptor/allocation, so imported `user_jvm_args.txt` cannot override
them. Runtime libraries, launcher files and forwarding configuration are managed
paths. The modpack's `mods/`, `config/`, `defaultconfigs/`, `kubejs/`, and `scripts/`
still require the separately verified server-tree import; no client pack version
or download link was inferred from an unidentified inventory pack.

## Capabilities and ingress

Public server projections retain the in-game branch's `capabilities.proxy_join`,
`vanilla_client`, and `bedrock` names. They add `loader`, `loader_version`,
`min_version`, `version_range` (exact for client packs), `requires_client_mods`,
`modpack` (`name`, exact `version`, optional HTTPS `link`), `description`, `category`,
`direct_address`, Java major and startup timeout. `min_version` describes the
runtime; it is not a claim that every protocol supported by ViaVersion was tested.
`server_runtime_metadata` lets an administrator of the server set its description,
category, verified pack reference and idle seconds (60–86400). Public reads never
expose the private backend address or the artifact descriptor.

Paper, Purpur and Folia use modern Velocity forwarding. Server-only Fabric has
online-mode enabled and a pinned FabricProxy-Lite component; bootstrap supplies
its protected forwarding configuration. Both paths advertise proxy/vanilla
capability after provisioning. Descriptor-based runtimes advertise no Bedrock
capability: forwarding does not translate Geyser's Java protocol, and these
presets provision no verified pinned translator. Existing verified legacy ingress
flags survive ordinary starts, stops and restores. Forge/NeoForge and client-modded Fabric advertise no proxy or
Bedrock capability and retain online-mode authentication in the backend.
Managed direct backends enable `accepts-transfers` for Java 1.20.5+ transfer
connections; older runtimes ignore the property.

`lkjmc-direct` runs in the trusted proxy VM, using the same permitted proxy-to-tenant
TCP 25565 route as Velocity. `ops/direct/config.example.json` shows explicit port
allocations preserving 25593 and 25580. Allocate a distinct listener/public address
and a `direct` credential **scoped to that server ID** with Core's credential CLI.
The gate publishes this address through `/internal/v1/direct/{id}`; duplicate
addresses/listeners are rejected. Credentials belong to the gate service user and
must be protected files. The release includes the binary, catalogue, source
receipts and an example service/config; no service is installed by building it.

Status pings never wake a VM. Login and transfer handshakes request a deduplicated wake, then
receive a starting/waiting/failure message until the backend is ready. Reconnect
when ready; a login socket is not held for ten minutes. Ready handshakes, including
Forge/NeoForge host-string markers, are passed byte-for-byte to the backend and
subsequent traffic is an L4 relay. Backend online-mode and its native whitelist
perform client authentication. Unauthenticated direct ingress is enabled only for
public lkjmc servers; private/invite visibility, maintenance and inspection fail
closed. A native whitelist may further restrict a public direct server. Direct
connections do not establish Velocity sessions or official progression receipts.

## Startup, sleep and verification

VM boot and Minecraft readiness are distinct. The guest observes the new JVM's
`Done (...)! For help, type` line and Core's agent also requires a successful status
ping. Standard startup allows 180 seconds; modded allows 600 seconds, including VM
boot. Guest monotonic startup age survives host-agent retries, so reconnects cannot
reset the JVM's deadline. Failed/timed-out custom starts stop the VM and persist a
rollback receipt before the job becomes terminal; uncertain rollback stays subject
to reconciliation. Starting/waiting/error states are not advertised as ready.

Idle time begins only after game readiness and resets on player activity. Defaults
are 10 minutes for vanilla-compatible servers and 30 minutes for client packs;
`idle_seconds` is per server. Queued/leased/waiting operations prevent idle shutdown.
The existing host resource accounting serializes starts and preserves host reserve.

Run `cargo test --workspace --locked --offline` with an isolated PostgreSQL 18 and
matching `LKJMC_PG_DUMP`; limit build/test parallelism to four. Guest fault tests
and CI policy tests use `python3 -m unittest discover -s tests/guest -v` and
`python3 -m unittest discover -s tests/ci -v`. Real Incus/systemd installer execution,
modpack startup/save/sleep/wake, native whitelist rejection, licensed modded
clients, Fabric forwarding, Bedrock, and external address routing require isolated
acceptance tenants. Unit/API tests alone do not establish those results.
