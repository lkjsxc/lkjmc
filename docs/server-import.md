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
  --storage-mib 81920 --runtime-ref 'folia:1.21.11:14'
```

In an extracted release, the equivalent CLI is `python3 import_server.py` with
the same arguments; its guest policy modules are bundled alongside it.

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
directory; only the typed gameplay subset in `IMPORT_PROPERTIES` is installed.
Network, RCON and authentication keys remain host-controlled; ignored keys are
reported without values. Ambiguous properties, invalid identities and unreadable
NBT fail the import. No source credential values are emitted in the report.

## Identity report and acceptance

`GET /api/v1/servers/<id>/import-report` is available to server administrators.
It shows verification, file count, byte count, world hashes/DataVersions,
exclusions, ignored property keys, and current identity reservations.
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

Restoring a snapshot reconciles its own import start barrier before reporting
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
