# Cutover fence and reverse-sync design

Status: design only. Implementing a fence requires a source-side service manager
and credential boundary that this repository does not own. A read-only snapshot
proves the bundle is immutable; it does not prevent the original server restarting.
Do not treat the current import API as a distributed write fence.

Use an explicit operator-controlled single-writer cutover. Default to keeping both
servers stopped when ownership is uncertain. Never merge Minecraft regions,
player data, plugin SQLite databases or economy ledgers from two writers.

1. **Prepare.** Record source identity, runtime, bundle digest and intended target
   UUID in a durable cutover record. Take an independently verified source backup.
   Define the source operator and the independent access needed to recover it.
   Disable automatic restarts, launchers, scheduled jobs, watchdogs and external
   plugin writers on the source. Drain players, stop Java completely and verify
   its process group is empty. Revoke normal write/start access to the source.
2. **Fence.** A future root-owned source helper writes a persistent cutover UUID
   and generation, fsyncs it, and blocks every start path while fenced (including
   host reboot). Keep game data mounted read-only. Its signed receipt binds the
   source identity, generation, snapshot digest and stopped-process proof. No
   automatic timeout removes this fence. Core must refuse target start until the
   matching source receipt is approved. Source credentials never enter the target.
3. **Transfer and inspect.** Import the stopped read-only snapshot. Keep source
   fenced. Inspect a separate restored copy when necessary. Before target writes,
   record acceptance of hashes, native identities, config overrides, inventories,
   homes/economy, saving and a verified target backup. Switch the public route only
   after explicitly granting the target the next writer generation. Persist that
   decision before target start; reject stale acknowledgements and generations.
4. **Rollback before target writes.** Stop/fence the target, verify its process
   group empty, withdraw its route, and record return of writer ownership. Only
   then may the source operator remove the source fence and restore the route.
   Receipt or connectivity uncertainty leaves both sides stopped for review.
5. **Rollback after target writes (reverse sync).** Fence and stop the target and
   all plugin writers. Back up both sides; make a read-only target snapshot and
   pack it through the same bounded, hash-verified path. Transfer to a *new source
   recovery directory/guest*, preserving the original source tree. Reconcile the
   original runtime/configuration and source authentication separately: target
   managed ports, forwarding secrets, launch templates and lkjmc private control
   receipts must not become source authority. Verify and inspect that recovery
   copy, then explicitly transfer the next writer generation back before routing
   and starting it. Never run rsync against either live tree or overlay the stale
   original with deletion/merge semantics. Keep both previous snapshots.

The implementation needs authenticated source receipt ingestion, a Core cutover
state machine with a start barrier, and source helper integration with all actual
launch paths. Tests must inject lease loss, process/host reboot, stale generation,
changed snapshots, interrupted reverse transfer and route-switch failures; every
uncertain state must refuse a second writer. The rehearsal can use the manual
procedure above, but automatic fencing and reverse sync remain unimplemented.
