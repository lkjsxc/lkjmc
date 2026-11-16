# Administrator server imports and owner allowances

Bulk transfer runs in the Incus **host agent**, using the existing Core host-job
lease, operations lock, network and VM ownership checks, capacity preflight,
guest helper and durable receipts. Core owns authorization, maintenance, and
identity settlement. Core and the browser never buffer or relay the server tree.
This is separate from the existing bounded 1 GiB owner world-upload API.

Create the target with the exact catalogue engine, Minecraft version and build first
(see [server runtimes](server-runtimes.md)). Provisioning installs that frozen runtime.
For managed targets, `runtime_ref` is `software:version:loader_version`, for example
`paper:1.21.11:116` or `forge:1.20.1:47.4.10`. Core and the agent reject a reference
that differs from the target runtime. The public preset catalogue and managed server
views expose this reference. Custom-JAR targets retain an operator-supplied reference.
The same reference is bound into the request, manifest, database and receipts.
Imports never execute source launch scripts or start a Minecraft process.
A reviewed helper with disabled game autostart must already be installed on the
target VM (the existing explicit-start helper upgrade establishes this marker).

## Grant capacity, then create a stopped target

Use the existing authenticated `/api/v1/commands` endpoint with a fresh
`request_id` and the following administrator-only command (IDs are examples):

```json
{
  "type": "hosting_allowance",
  "target": "OWNER_ACCOUNT_UUID",
  "server_count": 8,
  "concurrent_servers": 4,
  "memory_mib": 32768,
  "cpu_millis": 32000,
  "storage_mib": 327680,
  "backup_mib": 131072
}
```

These are absolute per-account allowances, overriding the account's trust rank.
An owner without an override continues to use the rank; its storage allowance
also supplies its default per-backup allowance. Backup allowance is the maximum
bytes of **one export**, not retention capacity. A separate grant for another
owner (for example 2 VMs, concurrency 1, 8192 MiB RAM, 4000 CPU millis, 98304 MiB
storage, 131072 MiB per backup) cannot consume or change the first owner's
allowance. Existing disks and running/inspection reservations cannot be revoked
implicitly by reducing an allowance. Creation and wake admission use the same
allowance view, and Hosting displays the effective limits.

The 55 GiB server needs a target of at least 81920 MiB; allow more for staging,
existing destination files, runtime growth and retained imports. The owner creates
the target through the normal server creation workflow; an administrator may
perform the import on that owner's stopped server without changing its owner.

An allowance is permission, not a physical capacity guarantee. The host counts
live VMs (including orphans and stopped VMs), bindings that reserve incomplete
creates, and the request being admitted once. Other queued requests wait without
reserving host slots or resources. The host checks aggregate disk/CPU/RAM budgets
and measures real pool space with `statvfs`, retaining `pool_free_reserve_mib`.
`max_tenant_vms` is an optional explicit host bound and must fit `addresses`;
absent it, the address pool bounds the VM count. There are no application
constants fixing this to 8 VMs, 96 GiB of tenant disk, or 60 GiB of backup storage.

The reviewed host/Incus configuration must separately provide the desired
capacity. The plan's **prospective**, unapplied values are `max_tenant_vms: 12`,
12 addresses, `max_tenant_storage_mib: 327680`, an agent/archive volume of 256 GiB,
`max_archive_mib` below that volume's usable size, and a 160 GiB real pool reserve
(`pool_free_reserve_mib: 163840`). Incus project quotas must agree. Raising an
application grant does not change the host, Incus project, or pool. No GitOps or
production settings are modified by this change.

## Prepare and transfer a bundle

Stop the source JVM and obtain a read-only, consistent snapshot using the
source operator's approved procedure. The packer refuses a writable source mount.
The destination must be a private directory outside the source snapshot.

```sh
python3 ops/import_server.py /READ_ONLY_SNAPSHOT/SERVER /PRIVATE/BUNDLE_UUID \
  --storage-mib 81920 --runtime-ref 'folia:1.21.11:14' \
  --jvm-args-json /PRIVATE/SOURCE_JVM_ARGS.json
```

In an extracted release, the equivalent CLI is `python3 import_server.py` with
the same arguments; its guest policy modules are bundled alongside it.

The JVM argument input is a JSON array of individual flags, including explicit
`-Xms` and `-Xmx`; omit that option only when the snapshot has `user_jvm_args.txt`.
Capture the source service manager's actual flags without executing its scripts.
This reads the source without changing it. It streams files into content-addressed
8 MiB chunks and writes `manifest.json` with each file's path, size, SHA-256 and
ordered chunk hashes, explicit empty directories, total size and exclusions.
Re-running with the same snapshot reuses verified chunks. Changed content requires
a new bundle UUID; never replace a manifest associated with a running import.
The inventory bound is 200,000 entries, 32 MiB of manifest metadata and 1 MiB of
verification report metadata, independent
of payload bytes. Symlinks, hardlinks, special files, mount crossings, unsafe paths,
changed files, and file/directory collisions are rejected rather than followed.
Plugin data, including SQLite databases and their sidecar files, is opaque data.
No economy, home, playerdata or ledger conversion occurs.

Use an approved administrator transport to copy the bundle to
`<agent state_dir>/imports/<BUNDLE_UUID>`. Directories must be root-owned mode 0700,
and the manifest/chunks root-owned mode 0600; staging must reside in the managed
agent storage, with pool capacity available. Transfer may resume at chunk/file
boundaries: incomplete chunks are replaced and verified before acceptance.
The packer itself has no remote transport or credentials. This repository does
not provide an SSH workflow. The host rejects changed or corrupt manifests and
chunks. Partially copied bundles can be completed in place while the job waits.

Submit the following administrator-only command, keeping its request UUID for
idempotent retries:

```json
{
  "type": "server_import",
  "id": "STOPPED_TARGET_SERVER_UUID",
  "bundle": "BUNDLE_UUID",
  "manifest_sha256": "SHA256_PRINTED_BY_PACKER",
  "runtime_ref": "folia:1.21.11:14"
}
```

The job transitions through receiving, committing, verified. The guest probes
staged chunk bytes on retry and sends only missing/corrupt chunks through Incus;
only one bounded chunk is held in memory. Resume capacity checks subtract
verified staged chunks, and each new chunk rechecks the real pool reserve. Before commit it verifies every file
hash and size, fully parses bounded gzip NBT for every `level.dat`, and records
DataVersion. It then renames files into the stopped server, retaining replaced
files under the private import's `previous` tree, and reads back all installed
payload file hashes. Interrupted renames roll forward with the same job and
manifest. Core and guest start barriers survive process/lease loss; a failed
transfer leaves the game stopped and the job recoverable. The VM is powered off
at the end. Verification never automatically starts it. Starting requires a
later explicit request, after Core has settled the report and memberships.

Imports overlay the destination: files absent from the source manifest are not
deleted. This preserves managed control files and makes final overlay updates
non-destructive. Review any destination-only game data before acceptance. An
import is not an atomic swap of the entire VM tree; partial commits are hidden
behind the durable maintenance/start barrier until all files verify. Retained
source bundles and previous files are not automatically pruned. Plan the agent
volume, guest free space and real pool for these copies before importing.

Managed control/authentication/runtime paths from `managed-paths.json`, runtime
caches/libraries, `server.jar`, and hidden paths are explicitly excluded and
reported. Authentication lists (`ops.json`, whitelist and banned lists) are the
administrator-only exception: their original bytes are carried and checked.
`server.properties` is verified and retained verbatim in the private receipt
directory; every parsed key is installed except explicit managed overrides.
Network, RCON and authentication keys remain host-controlled; overrides are
reported with secret values redacted. Ambiguous properties, invalid identities and unreadable
NBT fail the import. No source credential values are emitted in the report.

## Identity report and acceptance

`GET /api/v1/servers/<id>/import-report` is available to server administrators.
It shows verification, file count, byte count, world hashes/DataVersions,
exclusions, managed setting overrides, and current identity reservations.
Known **active native UUIDs** map to accounts; OP entries grant server `operator`
membership (never hosting administrator), and whitelist entries grant `guest`.
Existing administrator/operator roles are never downgraded. Source OP levels
remain in the unchanged file. Unknown/archived/linked-away UUIDs stay `pending`,
retaining their UUID and name. Known linked/archived identities also report their
account and the UUID mismatch reason; ambiguous identities are reported without
guessing an account. A later verified game connection with the same
native UUID resolves pending membership; names never identify accounts.
Floodgate UUIDs with a zero high 64 bits retain the unsigned low-64-bit XUID as
`issuer=bedrock`; they are never changed to Java/offline UUIDs. No external Java
link or name-based mapping is guessed. Banned-player identities are reported,
without granting membership; both ban files remain effective native files.
Source `white-list=true` sets proxy-routed targets to `invite` after settlement.
Direct client-mod targets retain their existing visibility: their native online-mode
and whitelist enforce login, and the L4 gate only serves public lkjmc targets. An
import never makes a private direct server public; publish it explicitly after review.

Hash verification establishes transfer integrity, not plugin/runtime compatibility
or successful Minecraft startup. Keep the target stopped for review, then use a
private acceptance session to check inventories, economy/homes, OP/whitelist,
Bedrock access, saving, and backup/restore. Retain the source snapshot throughout.

## Large backups

Backups use the existing stopped-VM snapshot and **streaming Incus export to a
file**, never a single in-memory archive. The kernel file-size limit is the
minimum of the owner's `backup_mib` allowance and the agent's measured remaining
aggregate archive budget (`max_archive_mib`, counting partial files and import
bundles). A grant such as 131072 MiB permits exports beyond 60 GiB. Space preflight
reserves the VM disk plus Incus staging/export overhead on the real pool.
Partial exports are not published as ready; retries retain the snapshot, replace
the partial export, and SHA-256 the finished file. Existing retention and restore
receipts remain in use. This is a full streaming export, not incremental remote
backup. Off-host storage and an actual 55 GiB Incus export/restore acceptance test
are still operator work; no production backup/restore is run by development tests.

Restoring an archive into a separate new server reconciles its own import start barrier before reporting
success. The guest is temporarily booted with game autostart disabled, its helper
is updated, and only a barrier backed by that snapshot's verified import receipt
is cleared. Missing or incomplete receipts keep the barrier and fail the restore.
The VM is powered off again; Minecraft still requires a later explicit start,
even when Core references a newer import than the restored snapshot.

## Development verification

Use `CARGO_BUILD_JOBS=4`, `RUST_TEST_THREADS=4` and an isolated PostgreSQL 18:

```sh
python3 scripts/dev.py test --locked --offline
python3 -m unittest discover -s tests/guest -v
python3 -m unittest discover -s tests/ci -v
```

Transfer fault tests cover partial chunks, interrupt/resume, corrupt chunk/file
bytes, changed manifests/runtime references, commit rename interruption, source
preservation, plugin hashes, typed properties, invalid NBT and a synthetic 55 GiB
manifest. Agent tests cover pending/stopped VM reservations, pool reserve,
large backup grants, and a sparse export crossing 60 GiB. PostgreSQL tests cover
admin authorization, separate owner grants, storage/VM admission, stopped import
barriers, receipt rejection/idempotency and known/pending/Floodgate mapping.

## Web workflow

Hosting → Create offers every admitted exact runtime/build. Choose “Import an existing
world” to continue to the created server’s Import tab. Creating the target does not
start Minecraft. Once provisioning has stopped the target, a platform administrator
supplies the prepared bundle UUID and manifest hash in that tab. Server administrators
can watch durable byte progress (including transfers larger than 4 GiB), verification,
and identity reservations. The browser never uploads the server tree. A server owner
who is not a platform administrator sees the preparation instructions and progress;
Core still rejects their `server_import` command. Progress survives host heartbeats and
retries, and the final hash/identity report remains available after completion.

## Preserved settings and managed overrides

Imports preserve all Java properties, including unknown keys and resource packs.
Paper global/world defaults, legacy `paper.yml`, `bukkit.yml`, `spigot.yml`, `purpur.yml`, Bukkit
`commands.yml`, `help.yml`, `permissions.yml`, and
per-world `paper-world.yml` files travel with the tree and are editable through
the same settings document. YAML mappings are validated and
serialized as JSON (valid YAML); comments remain in the private source copy.
Ambiguous duplicate keys, aliases and unsupported YAML types fail before commit.
The guest image must provide **python3-yaml (PyYAML 6)** before using this path.
The helper upgrade does not install system packages.

`user_jvm_args.txt` supplies individual JVM flags, including explicit `-Xms` and
`-Xmx`. When flags live in a launch script or a service manager, supply `--jvm-args-json PATH` to the
packer: PATH must hold a JSON array of exact JVM arguments. Scripts are never
executed. Packing requires an explicit argument list from this file or CLI input; it never
guesses source heap defaults. New bundles use manifest schema 2. A heap
larger than the target's managed heap allowance fails before commit: allocate a
larger target instead of silently reducing memory. Java version and the main
launch template remain pinned to the selected runtime. JVM argument files and
original configuration bytes remain available in the private import tree.

The verification result's `overrides` lists path, key, old and new values for
managed network/management ports, bind address, RCON/query, authentication,
transfer routing and proxy forwarding. Passwords and forwarding secrets use
redacted values; their original bytes stay private on the guest. Managed
forwarding secrets never travel back to Core. Effective editable properties,
configuration mappings and JVM arguments are stored on the server in Core in
migration 0024, as well as the durable guest receipt. Import reports expose
only the typed gameplay property projection plus these managed override records;
settings are administrative data.

## Default settings for servers created here

New server records receive `{"properties":{},"configs":{},"jvm_args":null}`
from the database default. Migration 0028 also initializes live, never-imported
custom servers whose settings are still `{}` and whose saved/applied revisions
are both zero. It preserves imported/importing servers, edited documents,
tombstones, revisions, runtime metadata, and guest power. The document contains
editable overrides, not a read of the guest filesystem: absent properties use
game defaults, omitted configs stay unchanged, and null JVM arguments preserve
the current launcher. It introduces no pending restart or host job. The first
explicit save creates revision one and uses the existing stop/start apply path.

## Editing settings after import

Server administrators read `GET /api/v1/servers/<id>/settings`. It returns
`settings`, `revision`, `applied_revision`, and `restart_needed`. Submit a complete
editable document through `/api/v1/commands`:

```json
{"request_id":"NEW_UUID","command":{"type":"server_settings","id":"SERVER_UUID","expected_revision":0,"settings":{"properties":{"difficulty":"hard","level-name":"world","custom-key":"kept"},"configs":{"spigot.yml":{"world-settings":{"default":{"mob-spawn-range":6}}}},"jvm_args":["-Xms1G","-Xmx2G","-XX:+UseG1GC"]}}}
```

Properties are a full replacement of editable keys. Each supplied config is a
full replacement of its editable mapping; omitted config files stay unchanged.
Managed properties/forwarding keys are absent from the editable document and
cannot be changed. `jvm_args: null` retains the existing launch arguments.
Validation bounds properties, file sizes, paths and heap; the guest validates
again before applying. Concurrent edits use `expected_revision`; stale edits or
edits during host operations return conflict. Audit records actor, revision and
document hash without copying configuration values into the audit log.

Saving does not stop a running server. The next explicit stop/start applies the
saved revision before launching Minecraft. Partial application persists its
intent and rolls forward on retry behind the host maintenance barrier.
`restart_needed` clears only after a successful start acknowledgement (including
a backup that successfully resumes the game). A failed
start leaves the revision pending and the server stopped for operator review.

## In the Web

Hosting → Settings has a segmented second tier: General, Game, Startup, Config
files and Managed. Game edits `server.properties` (common keys by name and typed
control, every other key verbatim, removal undoable until saved); Startup edits
`-Xms`/`-Xmx` as numbers within the heap Core allows plus one JVM flag per line;
Config files edits the leaf values of each stored mapping. One Save sends the
complete document with the revision that was read. A server with no stored
document (never imported or restored) shows no editor, because a save would
replace its whole `server.properties`; it points to Files instead.

A refused save is read again: a newer revision is merged with the unsaved edits
(separate settings silently, the same setting listed with “Use theirs”, mine
kept); an unchanged revision means the server is busy and the draft stays.
Unsaved and applied revisions differ → a restart notice on Settings and
Overview with the one power action that applies. Managed lists import overrides
with imported and in-use values; redacted values show as hidden.

Delete lives under Settings → General for the owner or a platform
administrator: one confirmation in place, final backup on by default, and the
server name typed only when the backup is skipped. The server list then shows
the row as Deleting with its job, reports the outcome, and lists deleted
servers that still have ready backups (`retained` in `/api/v1/view/servers`,
with `delete_job_id` on managed rows). Backups → “Restore as a new server”
confirms in the row and links to the server Core returns; nothing restores
over a server.

## For the frontend

- Read/edit settings through the administrative endpoint and `server_settings` command.
- Preserve unknown keys and config mappings; send the read revision on save.
- Show pending/applied revisions and a restart-needed notice; offer explicit stop/start.
- Show import overrides with old/new values and redacted secrets; surface validation/conflict errors.
- Offer owner/platform-admin deletion with final backup on by default; track its durable job.
- List retained backups for deleted sources; restore links to the returned new private server/job, with no overwrite action.

## Delete a server

The owner or platform administrator submits `server_delete` with `id` and
optional `skip_backup` (default **false**) through `/api/v1/commands`. The target
may be running: admission fences starts, sets desired stopped and queues a host
operation. Close inspection and finish other host operations first. Official
servers and unfinished provisioning cannot use this path.

The worker stops the game/VM, exports and verifies a pinned final backup, then
persists deletion intent before deleting the owned Incus instance and its disks
and snapshots. Backup failure prevents deletion. The exported archive is retained
independently of the guest. Binding/address reservations are released only after
inventory proves absence. Missing guests without durable intent require operator
reconciliation; they are never guessed to have been deleted successfully.

Repeating the command returns the same job, including after completion. Retrying
a lost reply rolls forward using the same intent; it never reuses another guest's
resources. Core retains a tombstone, historical references, audit and backups,
renames the tombstone, hides it from server lists and releases hosting quota only
on the committed deletion receipt. Retained import bundles and backup archives
are deliberately not purged. `skip_backup:true` is the explicit data-loss choice.


## Restore into a separate server

`server_restore` takes `id` (the **source** server UUID) and `backup` (its ready
backup UUID). It returns a **new** `server_id` and `job_id`. The source owner or
platform administrator can submit it even if the original is running or deleted.
It never restores over the source. The new target belongs to the original owner,
is named `<snapshot name> restore`, is private, and reserves its own quota, disk,
VM slot and address. Existing request-UUID idempotency returns the same new target
on retry. A different request creates a different target.

New exports embed the exact runtime, resource allocation, editable settings and
pending/applied revisions in their backup manifest. Restore requires this
metadata; earlier archives without it are rejected instead of inferring their
runtime from today's source. Before this rehearsal, create a fresh baseline
backup using the upgraded agent. Existing archives are retained unchanged.

The host verifies the retained archive hash, persists the target binding and
restore intent, then uses [Incus archive import](https://linuxcontainers.org/incus/docs/main/reference/manpages/incus/import/)
with a new instance name, server identity, static address and MAC, and disabled
autostart. An existing target is accepted only with the matching persisted intent
and restore-job marker. A lost reply resumes the new target rather than importing
again. The original guest is never stopped or mutated by restore. Restoring still
requires the snapshot's disabled-game-autostart marker and verified import
barrier, upgrades the helper, reconciles that barrier, and leaves the new VM off.

The restored native OP/whitelist/plugin/world files are intact. Core memberships
are not cloned: the owner/platform administrator inspects the private copy and
explicitly grants access. Explicit start and private acceptance checks are still
required. Publishing or replacing the original route is a separate owner action.
A restore that lacks its archive, capacity, helper marker or valid import receipt
stays recoverable under maintenance; correct that condition and retry the job.
`GET /api/v1/servers/<source>/backups` lists retained backups for its owner/platform
administrator, including after deletion.


## Operator upgrade notes

Apply migrations **0024–0028** through the normal Core migration runner. They add
settings, revision state, deletion tombstones and restore provenance without
recreating servers or removing memberships/backups. Finish existing in-flight
imports/host mutations before replacing helpers; repack new imports as schema 2
with explicit JVM arguments. Install PyYAML 6 in the reviewed guest image and
all existing custom Paper guests (including native OP management), then roll out matching Core/agent/helper code through
the operator's normal process. Create a new baseline export before relying on
restore-to-new: historical archives without configuration metadata remain stored
but cannot be restored by this API. Keep old archives/snapshots for independent
recovery. No production upgrade or real Incus restore was performed here.

The source fence/reverse-sync design is [server-cutover.md](server-cutover.md).
Automation is intentionally not implemented; the source operator must enforce
the single-writer cutover procedure during the rehearsal.

### Offline CI compatibility

Guest filesystem tests use the unmodified, hash-verified PyYAML 6.0.3 parser in
`tests/vendor/pyyaml`. This keeps the existing accepted offline runner usable
without changing its host image. The real YAML tests run; they are not skipped.
The parser is a test input, not a production release payload. Production image
and existing guest installation of PyYAML 6 remain explicit deployment gates.

## Local root hosting maintenance

The trusted control guest's `lkjmc-core admin-command` is a separate local root
entrypoint for unattended administration. It accepts a root-owned private request
file, an existing platform administrator account UUID and a new root-private
receipt path. It never creates browser/player sessions and never treats a host or
game credential as a browser bearer. No HTTP route or browser authentication
policy changes. Only hosting commands are accepted; player/social/world actions
are rejected. The dispatcher rechecks administrator status, bans, merges and the
deployment gate in its normal account-locked transaction and retains the same
idempotency records and host-job path.

Run only the deployed, verified binary with its existing root-only service
environment, under the canonical host writer lock and reviewed saved plan:

```sh
lkjmc-core admin-command --account EXISTING_ADMIN_UUID \
  --request /root/maintenance/request.json --output /root/maintenance/receipt.json
```

Parents must be root-owned without shared write access; the request must be a
single-link regular file, mode0600, at most64 KiB. The receipt is created
exclusively with mode0600. Its contents remain private, while stdout contains only
the request UUID. If interrupted after submission, inspect the receipt and retry
the same request UUID/content with a new receipt path; never invent a replacement
request when the first result is unknown. This channel grants no capacity bypass,
autostart, source-world access, host socket or management credentials to tenants.
