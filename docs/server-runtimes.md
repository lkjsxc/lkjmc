# Server runtimes and connection contract

`ops/server-runtimes.lock.json` is the reviewed catalogue for Minecraft consolidation
plan §§1.2, 3, 4. It includes Paper 1.21.4 build 232, 1.21.8 build 60,
1.21.11 builds 116, 130 and 132, and 26.2 build 129; Purpur 26.2 build
2633 and experimental 26.3 build 2637; Folia 1.21.8 build 6 and 1.21.11 build 14;
Fabric 1.19.4 / 0.19.3 and 26.1.2 / 0.20.1; Forge 1.20.1 / 47.4.10;
NeoForge 1.21.1 / 21.1.265. Archived zenmc02/03 are not startable presets.
Java majors match the inventory (17 for Forge, 25 for 26.x, 21 otherwise).

## Selecting a runtime for a new server

Use the authenticated `GET /api/v1/server-presets` response for available choices.
Core loads the file named by `--server-presets` or `LKJMC_SERVER_PRESETS` at
startup. An unset path yields an empty `presets` array, even when the release
contains the lock file.
The host agent's `presets` array must admit the same descriptors. Listing
examples, observed client versions and custom JAR labels can include versions
absent from the creation catalogue.

Copy `software`, `version` (Minecraft) and `loader_version` (build for Paper-family
servers) from a single row into `POST /api/v1/commands`. Include the session
cookie, matching `Origin` and `X-CSRF-Token` headers. This example assumes Core
offers `paper:1.21.11:130`.

```json
{
  "request_id": "bdafb93d-917c-4bcb-bbd4-7e55a01f0b32",
  "command": {
    "type": "server_create", "name": "Workshop", "visibility": "private", "community": null,
    "software": "paper", "version": "1.21.11", "loader_version": "130",
    "memory_mib": 4096, "cpu_millis": 2000, "storage_mib": 16384
  }
}
```

Use a fresh request UUID per creation and reuse it for retries of the same request.
Omitting the loader or sending null requires a unique software/version match.
Unknown or ambiguous selections return HTTP 400 before a server or job is created.
`runtime_ref` identifies a row for readback. The creation command rejects extra
fields including `runtime_ref`. `software: "custom"` selects a separate manual JAR
workflow and leaves the runtime descriptor empty.

The legacy `paper:1.21.11:` offer and `paper:1.21.11:132` share JAR bytes but
have distinct identities. Keep the legacy offer in its original position for
queued creates and saved descriptors. Append the explicit build to both
catalogues and include `"launch": {"kind": "jar"}` in the lock because the
importer compares that field before Rust applies defaults.

Core stores the exact descriptor in `servers.runtime`. The response includes
`request_id` and a `result` object with `server_id`, `job_id` and `state`.
The initial state is `queued`. The host checks the snapshot against its catalogue
before provisioning. A successful create leaves the game stopped.
Read `server.runtime_ref` from
`GET /api/v1/servers/{id}?section=manage-overview` to confirm the saved selection.
`server_configure` edits name and visibility. A server is listed for, and entered by:
`public` everyone; `society` its owner and players who linked Discord through the
Society's bot, whoever invited them; `invite` and `private` its owner, members and
community; `closed` nobody, its owner included. lkjmc administrators can also enter
all but `closed`, which cannot be started either. The lobby and the official world
cannot be `society` or `closed`. The rule is the SQL function `server_listed`. `server_runtime_metadata` edits
listing metadata and idle timeout. [Server settings](server-import.md#editing-settings-after-import)
cover revisioned properties, configuration files and JVM flags applied on start.
All three preserve the selected runtime.

The Web create form is version-first, like a launcher: a searchable, scrolling
Minecraft version list (newest first, each naming its software) beside the software
offered for the selected version and its builds (newest by default, each with its
Java and catalogue description). Search matches version ids and software names.
Software filter chips narrow the list and choose that software's newest release.
Snapshots and pre-releases, recognised from Mojang's version ids, stay hidden until
"Show snapshots and pre-releases" is ticked; the default is the newest release.
It copies the triple from one configured row and never sends `runtime_ref`;
"Another version" creates a custom-JAR server. An optional `settings`
document (same shape and validation as `server_settings`) becomes settings revision 1,
so the first start's `settings_apply` writes seed, world type, mode, difficulty,
players and distances before Minecraft generates the world. Because applying settings
replaces the editable `server.properties` keys, the form shows and submits every
starting value, including the host bootstrap's 40 players and 8/6 chunk distances.
Imports omit `settings`; the imported server keeps its own.

Minecraft 1.21.9 ignores the `pvp`, `spawn-monsters` and `allow-nether` properties;
the world's game rules replaced them. The file still records the saved values. On
1.21.9 and later (26.x included), the agent also sends them through the guest console
after the first ready start of each settings revision: `gamerule pvp`,
`spawn_monsters` and `allow_entering_nether_using_portals` (camel case on 1.21.9 and
1.21.10), once each for the Overworld, the Nether and the End, because Paper keeps
game rules per world. Once a revision is applied, a rule changed in game stands until
the next saved revision. If the console fails, the server keeps running, and the agent
tries again on the next start. No guest helper change is involved.

Creates queued before runtime descriptors keep the original Paper jar-install
contract, including the existing bootstrap configuration and prepared/committed
install receipts. Only successful provisioning publishes their resolved ingress
capabilities; later starts, stops and restores preserve those verified flags.

The catalogue exposes public runtime facts and resource requirements, excluding
artifact URLs and hashes. `hosting.can_create` checks general account capacity.
Check each row's `memory_mib` and `cpu_millis` against `hosting.limits`, and
`minimum_storage_mib` against `hosting.remaining.storage_mib`. Allocate whole
CPU cores in increments of 1000 millicores. Standard/large/modpack profiles
are 4096/8192/12288 MiB and 2/4/6 CPU cores. Production creation and host provisioning
enforce the selected minimum. Client packs enforce it in development too. Heap
is RAM minus max(1024 MiB, ceil(15% RAM)); the 12 GiB pack gets 10444 MiB of heap.
Host capacity and owner quota checks still apply; these changes do not enlarge
production quotas or host capacity.

## Offline release check

When a release is intended to offer managed runtimes, use the agent from the
verified release with the rendered Core catalogue, an independent export of
the host's `presets` JSON array, and the unpacked root of the intended guest
image. Both files contain full descriptors. Export only the array from the
host renderer. The public API omits the artifact pins needed for this check.

```sh
bin/lkjmc-agent check-runtimes \
  --core-presets staged/core-presets.json \
  --host-presets staged/host-presets.json \
  --guest-root staged/guest-root
```

The check validates both arrays with the service runtime rules and requires
each Core offer to match a complete host descriptor after defaults are applied.
Array order is immaterial. The host may retain extra builds for existing servers.
The check looks for each offered Java major at `/opt/lkjmc/java/<major>/bin/java`
inside the supplied image tree. It requires an executable regular file, including
for links that resolve within the tree. It never runs Java, contacts services,
or reads the agent's service configuration.

Missing or empty catalogues, duplicate entries, descriptor differences and
unavailable Java executables produce a nonzero exit. This is an explicit check.
Core can still start without presets and the agent's ordinary `--config FILE --check`
still accepts an empty `presets` array. Archive verification remains independent.
The operator must associate the rendered inputs and image tree with the target
release. A passing check cannot establish the image fingerprint, JVM version,
game readiness or deployed state.

### Checking the Paper creation cases

For a release that should offer all Paper builds in `tests/fixtures/paper_starts.json`,
run the following from the matching application checkout. Use the verified release
agent. Capture Core's file and the host renderer's array independently from the
same GitOps revision. Keep those files and the unpacked image read-only during
the check. Match the staged image's provenance to the published tenant fingerprint
in both the image receipt and host configuration. The Debian base fingerprint and
builder input hash identify earlier steps.

```sh
python3 scripts/check_paper_runtimes.py \
  --agent release/bin/lkjmc-agent \
  --core-presets staged/core-presets.json \
  --host-presets staged/host-presets.json \
  --guest-root staged/guest-root
```

This runs `check-runtimes` on the full exports. The creation cases require Paper
1.21.4 build 232 and 1.21.11 builds 130 and 132 on Java 21, plus Paper 26.2
build 129 on Java 25. The check compares their JAR URLs, SHA-256 pins and
Java majors to the reviewed lock. Both renderers can omit the same build or
use the same listing metadata that differs from the lock. Use the lock only
for the pin comparison. Keep all offered Java majors in the image, including Java 17
when Forge 1.20.1 is offered.

To rehearse with public pins and disposable executable markers, run
`cargo test --locked --offline -p lkjmc-agent --test runtime_check`.
The markers test path checks only. Record the application and GitOps revisions,
the two export digests and the staged tenant image fingerprint alongside an
actual release result.

For a new Paper offer, append the full locked descriptor to the shared GitOps
preset array and compare the old rows in order. This preserves existing offers,
including the null-loader identity. Test the new JAR in a disposable guest with
the pinned Java runtime. Verify a status reply after readiness, a console stop
that saves all dimensions, and a restart with the same world IDs. Repeat after
restoring the stopped worlds. A local status reply cannot establish a player
login through Velocity or a successful client world load.

To test the packaged agent before an image is available, use a clean checkout
of the archive commit and the SHA-256 from the trusted build receipt. Supply
two independently rendered fixture arrays. The Paper check stays in the checkout
because GitOps accepts a fixed set of release files.

```sh
python3 scripts/test_paper_release.py \
  --archive "$archive" --sha256 "$sha256" \
  --core-presets fixtures/core.json --host-presets fixtures/host.json
```

The rehearsal verifies a private copy of the archive and compares its runtime
lock with the checkout. It runs the extracted agent with disposable Java 17,
21 and 25 file markers. For each required build it checks rejection after
removing the row from the host alone and then from both exports. The original
exports stay intact. Repeat the staged check above with the actual guest tree
before drawing any conclusions about the image.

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
capability after provisioning. They also advertise `bedrock` and
`protocol_translation`: the shared proxy's pinned Geyser and Via translate Bedrock
and other Java versions for every server behind it, and the proxy asks Via for the
exact path before connecting. An existing server gets both at its next start or
stop. Ingress flags of servers without a descriptor survive ordinary starts, stops and restores. Forge/NeoForge and client-modded Fabric advertise no proxy or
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
public lkjmc servers; every other visibility, maintenance and inspection fail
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
matching `LKJMC_PG_DUMP`. Limit build/test parallelism to four.
`cargo test --workspace --locked --offline paper_versions` runs the two tests
sharing `tests/fixtures/paper_starts.json`. Each Paper build exercises explicit
starting settings and omitted settings. Core checks the HTTP creation and
first-start job contexts. A separate agent test uses fixture bytes and simulated
Incus to check guest properties before the first systemd start. Guest log tests
require the guest's UTC timezone. Guest fault tests and CI policy tests use
`TZ=UTC python3 -m unittest discover -s tests/guest -v` and
`python3 -m unittest discover -s tests/ci -v`. Real Incus/systemd installer execution,
modpack startup/save/sleep/wake, native whitelist rejection, licensed modded
clients, Fabric forwarding, Bedrock, and external address routing require isolated
acceptance tenants. Unit/API tests alone do not establish those results.
