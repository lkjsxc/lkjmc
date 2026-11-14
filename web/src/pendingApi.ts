import type { ServerListing } from "./serverProfile";

/* Typed stubs for Web features whose Core API does not exist yet.
 * Each flag stays false until Core ships the command; the UI then shows the
 * real control instead of the "not available yet" note. List: docs/work/
 * 2026-11-14-web-redesign.md (section "Pending Core contracts"). */

/** STUB: `server_world_import` — replace a custom server's world with an
 * uploaded archive (.zip / .tar.gz of a world folder or a whole server). */
export type WorldImportRequest = {
  id: string;
  /** Upload reference returned by a resumable upload endpoint. */
  upload: string;
  /** Archive layout: a single world folder or a full server directory. */
  layout: "world" | "server";
  /** Always true: importing replaces the current world after a backup. */
  backup_first: true;
};
export const worldImportAvailable = false;

/** STUB: `server_profile` — owner-edited join details stored in
 * `servers.capabilities` (see serverProfile.ts for the read side). */
export type ServerProfileUpdate = { id: string } & Partial<ServerListing>;
export const serverProfileEditable = false;
