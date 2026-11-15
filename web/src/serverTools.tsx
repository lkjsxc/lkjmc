import { PrivateCache, onResourceReset } from "./identity";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { date, jobTitle, money, type Data } from "./api";
import { useApp } from "./App";
import { message, messageError, t, translateError } from "./i18n";
import { ActionForm, Card, Empty, Status } from "./ui";
import { JoinDetails } from "./playerViews";
import { categoryLabel, joinProfile, runtimeLabel } from "./serverProfile";
import { clearServerReads, useServerRead, waitForJob } from "./serverReads";
import { BulkImport, ImportProgress } from "./serverImport";
import { Files, clearFileDrafts } from "./hostingFiles";
import {
  hostingActionReasons,
  hostingStatus,
  type HostingStatus,
} from "./hostingStatus";

const stopped = (s: Data) =>
  hostingStatus(s).game_state === "stopped" &&
  s.observed === "stopped" &&
  s.desired === "stopped" &&
  (!s.maintenance || s.inspection?.state === "ready");
const readAvailable = (s: Data) =>
  s.can_manage && !["unprovisioned", "provisioning"].includes(s.observed);
const consoleDrafts = new PrivateCache<string>();
onResourceReset((id) => {
  if (!id.endsWith("/files")) consoleDrafts.delete(id);
});
const todayUTC = () => new Date().toISOString().slice(0, 10);
function useLifetime(blocked = false) {
  const controller = useMemo(() => new AbortController(), [blocked]);
  useLayoutEffect(() => {
    if (blocked) controller.abort();
    return () => controller.abort();
  }, [controller, blocked]);
  return controller.signal;
}
export function ServerTools({ data }: { data: Data }) {
  const { route, open, act, send } = useApp();
  const s = { ...data.server, ...data.servers?.[0] };
  useEffect(() => {
    if (!s.can_manage || !s.can_administer) {
      clearServerReads(s.can_manage ? s.id + "/files" : s.id);
      clearFileDrafts(s.id);
      if (!s.can_manage) consoleDrafts.delete(s.id);
    }
  }, [s.id, s.can_manage, s.can_administer]);
  if (!s.id) return <Empty>{t("text.this_page_could_not_be_found")}</Empty>;
  if (!s.can_manage)
    return (
      <p role="alert">
        {t("text.you_no_longer_have_permission_to_manage_this_server")}
      </p>
    );
  const section = route.section;
  const admin = s.can_administer;
  if (
    [
      "manage-files",
      "manage-backups",
      "manage-members",
      "manage-settings",
      "manage-import",
    ].includes(section) &&
    !admin
  )
    return (
      <p role="alert">
        {t("text.administrator_permission_is_required_for_this_page")}
      </p>
    );
  return (
    <div className="hosting-tools">
      {section === "manage-import" && <BulkImport key={s.id} server={s} />}
      {section === "manage-overview" && <HostingOverview server={s} />}
      {section === "manage-console" && <Console key={s.id} server={s} />}
      {section === "manage-logs" && <Logs key={s.id} server={s} />}
      {section === "manage-files" &&
        (s.kind === "custom" ? (
          <Files key={s.id} server={s} />
        ) : (
          <Empty>
            {t("text.file_tools_are_available_for_custom_servers_only")}
          </Empty>
        ))}
      {section === "manage-settings" && (
        <section
          className="hosting-tool hosting-settings"
          aria-label={t("text.settings")}
        >
          <ActionForm
            fields={[
              { name: "name", label: t("text.name"), value: s.name, max: 64 },
              {
                name: "visibility",
                label: t("text.visibility"),
                type: "select",
                value: s.visibility,
                options: [
                  { value: "private", label: t("text.you_and_administrators") },
                  { value: "invite", label: t("text.invited_players") },
                  { value: "public", label: t("text.public") },
                ],
              },
            ]}
            onSubmit={(v) => send("server_configure", { id: s.id, ...v })}
          />
          <div className="settings-join">
            <h2>{t("text.how_players_join")}</h2>
            <p>
              {t(
                "text.players_see_these_details_on_the_world_page_and_in_game",
              )}
            </p>
            <ServerMetadataForm server={s} />
            <details className="hosting-details">
              <summary>{t("hosting.join_preview")}</summary>
              <JoinDetails world={s} />
            </details>
          </div>
        </section>
      )}
      {section === "manage-members" && <Members server={s} />}
      {section === "manage-backups" && (
        <section
          className="hosting-tool hosting-backups"
          aria-label={t("text.backups")}
        >
          <div className="backup-head">
            <div>
              <h2>{t("text.saved_copies_of_this_world")}</h2>
              <p>
                {t(
                  "text.restoring_replaces_the_current_world_with_the_backup_st_ccb17e658d",
                )}
              </p>
            </div>
            {s.kind === "custom" ? (
              <button
                className="primary"
                disabled={!canBackUp(s)}
                onClick={() => act("server_backup", { id: s.id })}
              >
                {t("text.back_up_now")}
              </button>
            ) : (
              <p>{t("text.use_administration_to_manage_official_backups")}</p>
            )}
          </div>
          {s.kind === "custom" && !stopped(s) && !!s.backups?.length && (
            <p className="notice">
              {t("text.stop_minecraft_before_restoring_a_backup")}
            </p>
          )}
          {!s.backups?.length && <Empty>{t("text.no_backups_yet")}</Empty>}
          {s.backups?.map((b: Data) => (
            <div className="list-row" key={b.id}>
              <div className="grow">
                <strong>{date(b.created_at)}</strong>
                {backupMeta(b) && <small>{backupMeta(b)}</small>}
              </div>
              <Status value={b.state} />
              <button
                disabled={
                  b.state !== "ready" || !stopped(s) || s.kind !== "custom"
                }
                onClick={() =>
                  open({
                    title: message("text.restore_a_backup"),
                    type: "server_restore",
                    values: { id: s.id, backup: b.id },
                    note: () => (
                      <p>
                        {t(
                          "text.restore_0_to_1_back_up_the_current_world_first_if_you_w_102542b4ec",
                          s.name,
                          date(b.created_at),
                        )}
                      </p>
                    ),
                    submit: message("text.restore_to_this_point"),
                  })
                }
              >
                {t("text.restore")}
              </button>
            </div>
          ))}
        </section>
      )}
    </div>
  );
}
function ServerMetadataForm({ server: s }: { server: Data }) {
  const { send } = useApp();
  const categories = [
    "survival",
    "creative",
    "minigames",
    "modded",
    "community",
    "other",
  ] as const;
  return (
    <ActionForm
      submit={message("hosting.metadata_save")}
      fields={[
        {
          name: "description",
          label: message("hosting.metadata_description"),
          type: "textarea",
          value: s.listing?.description ?? "",
          max: 200,
          required: false,
        },
        {
          name: "category",
          label: message("hosting.metadata_category"),
          type: "select",
          value: s.listing?.category ?? "other",
          options: categories.map((value) => ({
            value,
            label: categoryLabel(value),
          })),
        },
        {
          name: "pack_name",
          label: message("hosting.metadata_pack_name"),
          value: s.listing?.modpack?.name ?? "",
          max: 64,
          required: false,
          hint: message("hosting.metadata_pack_hint"),
        },
        {
          name: "pack_version",
          label: message("hosting.metadata_pack_version"),
          value: s.listing?.modpack?.version ?? "",
          max: 64,
          required: false,
        },
        {
          name: "pack_link",
          label: message("hosting.metadata_pack_link"),
          value: s.listing?.modpack?.link ?? "",
          max: 300,
          required: false,
        },
        {
          name: "idle_seconds",
          label: message("hosting.metadata_idle"),
          type: "number",
          value: s.idle_seconds ?? 600,
          min: 60,
          max: 86400,
          step: 1,
        },
      ]}
      onSubmit={(v) =>
        send("server_runtime_metadata", {
          id: s.id,
          description: v.description,
          category: v.category,
          idle_seconds: Number(v.idle_seconds),
          modpack:
            v.pack_name || v.pack_version || v.pack_link
              ? {
                  name: v.pack_name,
                  version: v.pack_version,
                  url: v.pack_link || null,
                }
              : null,
        })
      }
    />
  );
}

function runtimeHeading(status: HostingStatus) {
  switch (status.game_state) {
    case "running":
      return t("text.minecraft_is_running");
    case "stopped":
      return t("text.minecraft_is_stopped");
    case "starting":
      return t("text.minecraft_is_starting");
    case "stopping":
      return t("text.minecraft_is_stopping");
    case "unprovisioned":
      return t("text.creating_your_server");
    case "error":
      return t("text.your_server_needs_attention");
    default:
      return t("text.checking_your_server");
  }
}
function runtimeDescription(status: HostingStatus, server: Data) {
  if (!status.observation_fresh && status.game_state !== "unprovisioned")
    return t(
      "text.a_current_minecraft_observation_is_needed_before_power_can_change",
    );
  if (server.inspection && status.game_state === "stopped")
    return t(
      "text.file_access_can_keep_the_host_awake_while_minecraft_stays_stopped",
    );
  if (status.joinable) return t("text.players_can_connect_now");
  switch (status.game_state) {
    case "running":
      return t("text.new_connections_are_paused_while_server_work_finishes");
    case "stopped":
      return t("text.start_minecraft_when_you_are_ready_to_play");
    case "starting":
      return t("text.players_can_connect_once_minecraft_finishes_starting");
    case "stopping":
      return t("text.player_data_is_being_saved_before_the_server_stops");
    case "unprovisioned":
      return t("text.the_host_and_minecraft_are_being_prepared");
    case "error":
      return t(
        "text.review_the_server_error_and_current_operation_before_trying_again",
      );
    default:
      return t(
        "text.power_controls_will_be_available_after_the_server_is_checked",
      );
  }
}
function HostingOverview({ server: s }: { server: Data }) {
  const { act, open, me, isWorking, jobs, showJob } = useApp();
  const status = hostingStatus(s);
  const base = `#/hosting/servers/${s.id}`;
  const localOperation = jobs.find(
    (job) =>
      job.server_id === s.id &&
      !["succeeded", "failed", "cancelled"].includes(job.state) &&
      !["server.logs", "server.files", "server.file.read"].includes(
        String(job.kind).replaceAll("_", "."),
      ),
  );
  const recentOperation =
    s.operation_status &&
    (s.operation_status.outcome === "delivery_unknown" ||
      s.operation_status.state === "failed")
      ? s.operation_status
      : null;
  const operation = s.active_operation ?? localOperation ?? recentOperation;
  const submittedPower =
    isWorking("server_start", { id: s.id }) ||
    isWorking("server_stop", { id: s.id });
  const actionable =
    status.game_state === "running"
      ? status.actions.stop
      : status.actions.start;
  const blockedReason =
    !actionable.allowed &&
    actionable.reason &&
    hostingActionReasons[actionable.reason];
  const canInspect =
    operation?.can_inspect === true ||
    (!!operation && jobs.some((job) => job.id === operation.id));
  const capacity = (value: unknown, divisor: number) =>
    typeof value === "number" && Number.isFinite(value)
      ? money(value / divisor)
      : "—";
  const hostLabel =
    status.machine_state === "running"
      ? t("text.host_is_awake")
      : status.machine_state === "stopped"
        ? t("text.host_is_asleep")
        : t("text.host_status_unknown");
  const gameLabel =
    status.game_state === "running"
      ? t("text.running")
      : status.game_state === "stopped"
        ? t("text.stopped")
        : status.game_state === "starting"
          ? t("text.starting")
          : status.game_state === "stopping"
            ? t("text.stopping")
            : status.game_state === "unprovisioned"
              ? t("text.creating")
              : status.game_state === "error"
                ? t("text.needs_attention")
                : t("text.checking_status");
  const transitional = ["starting", "stopping", "unprovisioned"].includes(
    status.game_state,
  );
  // The heading already says a start or stop is under way.
  const routine =
    !!operation &&
    transitional &&
    !["failed", "delivery_unknown"].includes(operation.state) &&
    operation.outcome !== "delivery_unknown" &&
    ["server.start", "server.stop"].includes(
      String(operation.kind).replaceAll("_", "."),
    );
  // A failed start leaves nothing running to stop.
  const stoppable =
    status.actions.stop.allowed &&
    !(status.game_state === "error" && status.machine_state === "stopped");
  // The generic failure only repeats the heading; a specific one is worth reading.
  const specificError =
    s.error &&
    !JSON.stringify(s.error).includes("system.server_operation_failed")
      ? translateError(s.error)
      : null;
  const playing =
    status.game_state === "running" &&
    typeof s.players === "number" &&
    Number.isFinite(s.players) &&
    s.players > 0;
  return (
    <div className="hosting-overview">
      <section
        className={`hosting-runtime runtime-${status.game_state}`}
        aria-label={t("text.server_status")}
      >
        <div className="status-summary" aria-live="polite">
          <h2>
            <span
              className={`state-dot status-${status.game_state}`}
              aria-hidden="true"
            />
            {runtimeHeading(status)}
          </h2>
          {status.game_state === "error" ? (
            <p role="alert">
              {specificError ? specificError + " " : ""}
              {t("hosting.error_next")}
            </p>
          ) : status.game_state === "starting" ? (
            <p role="status">
              {startingSince(s)
                ? t("text.starting_for_0", startingSince(s)) + " "
                : ""}
              {joinProfile(s).family === "modded"
                ? t(
                    "text.modded_worlds_often_take_several_minutes_to_start_this_1e9b9ad319",
                  )
                : t(
                    "text.large_worlds_can_take_a_few_minutes_to_start_this_page_b3590c2514",
                  )}
            </p>
          ) : (
            <p>
              {runtimeDescription(status, s)}
              {playing &&
                " " + t("hosting.players_now", { count: money(s.players) })}
            </p>
          )}
          {s.error && status.game_state !== "error" && (
            <p className="error" role="alert">
              {translateError(s.error)}
            </p>
          )}
        </div>
        {/* Only what can be done now is offered; the reason says why not. */}
        <div className="tool-toolbar hosting-actions">
          {status.actions.start.allowed && (
            <button
              className={
                ["stopped", "error"].includes(status.game_state)
                  ? "primary"
                  : undefined
              }
              disabled={submittedPower}
              onClick={() => act("server_start", { id: s.id })}
            >
              {t("text.start_minecraft")}
            </button>
          )}
          {stoppable && (
            <button
              disabled={submittedPower}
              onClick={() =>
                open({
                  title: message("text.stop_server"),
                  type: "server_stop",
                  values: { id: s.id },
                  note: () => (
                    <p>
                      {t(
                        "text.save_and_stop_0_connected_players_will_be_disconnected",
                        s.name,
                      )}
                    </p>
                  ),
                  submit: message("text.save_and_stop"),
                })
              }
            >
              {t("text.save_and_stop")}
            </button>
          )}
          <a
            href={
              status.game_state === "error" ? `${base}/logs` : `${base}/console`
            }
          >
            {status.game_state === "error"
              ? t("text.open_logs")
              : t("text.open_console")}
          </a>
        </div>

        {submittedPower ? (
          <p role="status">{t("text.your_power_request_is_being_processed")}</p>
        ) : blockedReason && !transitional ? (
          <p className="notice">{t(blockedReason)}</p>
        ) : null}
        <details className="status-details">
          <summary>{t("hosting.status_details")}</summary>
          <dl className="runtime-phases compact-details">
            <div>
              <dt>{t("text.host")}</dt>
              <dd>{hostLabel}</dd>
            </div>
            <div>
              <dt>{t("text.minecraft")}</dt>
              <dd>{gameLabel}</dd>
            </div>
            <div>
              <dt>{t("text.connections")}</dt>
              <dd>
                {status.joinable
                  ? t("text.ready_for_players")
                  : t("text.unavailable")}
              </dd>
            </div>
          </dl>
          <small>
            {t("text.last_checked")}:{" "}
            {s.last_observed_at
              ? date(s.last_observed_at)
              : t("text.not_observed_yet")}
          </small>
        </details>
      </section>
      {operation && !routine && (
        <section
          className="hosting-operation"
          aria-label={t("text.current_operation")}
        >
          <div className="card-head">
            <h3>{jobTitle(operation)}</h3>
            <Status value={operation.state} />
          </div>
          <ImportProgress progress={operation.progress} />
          {operation.progress?.message && (
            <p role="status">{translateError(operation.progress.message)}</p>
          )}
          {operation.outcome === "delivery_unknown" ? (
            <p role="alert">
              {t(
                "text.this_command_may_have_been_delivered_check_the_logs_bef_388094c092",
              )}
            </p>
          ) : operation.state === "failed" ? (
            <p>
              {t(
                "text.the_operation_failed_review_its_details_before_trying_again",
              )}
            </p>
          ) : (
            <p>
              {t(
                "text.this_operation_is_in_progress_power_controls_follow_the_d9d53a51cf",
              )}
            </p>
          )}
          <div className="actions">
            {canInspect && (
              <button
                onClick={() =>
                  showJob(operation.id, {
                    ...operation,
                    server_name: s.name,
                  })
                }
              >
                {t("text.view_details")}
              </button>
            )}
            <a href={`${base}/logs`}>{t("text.open_logs")}</a>
          </div>
        </section>
      )}
      {!operation && s.inspection && (
        <section
          className="hosting-operation"
          aria-label={t("text.file_access")}
        >
          <h3>{t("text.file_access")}</h3>
          <p>
            {s.inspection.state === "ready"
              ? t("hosting.files.inspection_ready", {
                  expires: date(s.inspection.expires_at),
                })
              : t("text.preparing_or_closing_files_your_draft_is_kept")}
          </p>
          {s.can_administer && (
            <a href={`${base}/files`}>{t("text.open_files")}</a>
          )}
        </section>
      )}
      <div className="hosting-overview-grid">
        <Card title={t("text.how_to_join")}>
          <JoinDetails world={s} />
        </Card>
        {s.kind === "custom" && s.can_administer && (
          <BackupSummary server={s} />
        )}
      </div>
      <dl className="resource-grid">
        <div className="metric">
          <dt>{t("text.memory")}</dt>
          <dd>
            {capacity(s.memory_mib, 1024)} <small>GiB</small>
          </dd>
        </div>
        <div className="metric">
          <dt>{t("text.cpu")}</dt>
          <dd>
            {capacity(s.cpu_millis, 1000)} <small>vCPU</small>
          </dd>
        </div>
        <div className="metric">
          <dt>{t("hosting.storage")}</dt>
          <dd>
            {capacity(s.storage_mib, 1024)} <small>GiB</small>
          </dd>
        </div>
      </dl>
      <details className="hosting-details">
        <summary>{t("text.server_details")}</summary>
        <dl className="details-list compact-details">
          <div>
            <dt>{t("text.server_software")}</dt>
            <dd>
              {runtimeLabel(
                s.listing?.loader ?? s.software,
                s.version,
                s.listing?.loader_version,
              )}
            </dd>
          </div>
          <div>
            <dt>{t("text.visibility")}</dt>
            <dd>
              {t(
                s.visibility === "public"
                  ? "text.public"
                  : s.visibility === "invite"
                    ? "text.invited_players"
                    : "text.you_and_administrators",
              )}
            </dd>
          </div>
          <div>
            <dt>{t("text.connection")}</dt>
            <dd>
              <code>{me.game_address || "—"}</code>
            </dd>
          </div>
          <div>
            <dt>{t("text.power_target")}</dt>
            <dd>
              {s.desired === "running"
                ? t("text.running")
                : s.desired === "stopped"
                  ? t("text.stopped")
                  : t("text.checking_status")}
            </dd>
          </div>
        </dl>

        <a href={`#/worlds/${s.id}`}>{t("text.connection_details")}</a>
      </details>
    </div>
  );
}

function ReadState({ read }: { read: ReturnType<typeof useServerRead> }) {
  return (
    <>
      {read.busy && (
        <p role="status">
          {read.progress?.message
            ? translateError(read.progress.message)
            : t("text.reading_from_the_server")}
        </p>
      )}
      {!!read.error && (
        <p role="alert" className="error">
          {messageError(read.error)}{" "}
          {read.result && t("text.previously_loaded_data_is_still_shown")}{" "}
          <button onClick={read.refresh}>{t("text.retry")}</button>
        </p>
      )}
    </>
  );
}
function Unavailable({ server: s }: { server: Data }) {
  return (
    <p>
      {s.observed === "unprovisioned" || s.observed === "provisioning"
        ? t("text.files_and_logs_are_available_after_server_creation_completes")
        : t("text.you_no_longer_have_permission_to_read_this_server")}
    </p>
  );
}
function Output({ lines, tail = false }: { lines?: string[]; tail?: boolean }) {
  const output = useRef<HTMLPreElement>(null);
  const pinned = useRef(true);
  useLayoutEffect(() => {
    if (
      tail &&
      pinned.current &&
      output.current &&
      !output.current.contains(document.activeElement)
    )
      output.current.scrollTop = output.current.scrollHeight;
  }, [lines]);
  return (
    <pre
      className="output"
      ref={output}
      tabIndex={0}
      aria-label={t("text.server_output")}
      onScroll={() => {
        const el = output.current;
        if (el)
          pinned.current =
            el.scrollHeight - el.scrollTop - el.clientHeight < 40;
      }}
    >
      {lines?.length ? lines.join("\n") : t("text.no_output_returned")}
    </pre>
  );
}
function Console({ server: s }: { server: Data }) {
  const { send } = useApp();
  const read = useServerRead(
    "server_logs",
    { id: s.id },
    readAvailable(s),
    true,
  );
  const [draft, setDraft] = useState(consoleDrafts.get(s.id) ?? "");
  useEffect(() => {
    if (read.revoked) {
      consoleDrafts.delete(s.id);
      setDraft("");
      setBusy(false);
      setError(null);
    }
  }, [read.revoked, s.id]);
  const [error, setError] = useState<Error | null>(null);
  const [busy, setBusy] = useState(false);
  const signal = useLifetime(!!read.revoked);
  const canCommand =
    hostingStatus(s).game_state === "running" &&
    s.desired === "running" &&
    !s.maintenance &&
    !read.revoked;
  return (
    <section
      className="hosting-tool hosting-console"
      aria-label={t("text.console")}
    >
      <p>
        {t(
          "text.live_output_updates_while_this_page_is_visible_commands_2de2e9dd2c",
        )}
      </p>
      {!readAvailable(s) ? (
        <Unavailable server={s} />
      ) : (
        <>
          <ReadState read={read} />
          {read.result && (
            <>
              <Output lines={read.result.lines} tail />
              {read.result.truncated && (
                <p>{t("text.only_the_latest_output_is_shown")}</p>
              )}
              <small>
                {t("text.last_updated")}:{" "}
                {date(new Date(read.updated ?? Date.now()).toISOString())}
              </small>
            </>
          )}
        </>
      )}
      <form
        className="action-form console-command"
        onSubmit={async (e) => {
          e.preventDefault();
          if (busy || !canCommand || !draft.trim() || signal.aborted) return;
          setBusy(true);
          setError(null);
          const submitted = draft;
          try {
            const result = await send("server_console", {
              id: s.id,
              line: submitted,
            });
            if (result.job_id)
              await waitForJob(result.job_id, undefined, signal);
            if (!signal.aborted) {
              if (consoleDrafts.get(s.id) === submitted) {
                setDraft("");
                consoleDrafts.set(s.id, "");
              }
              read.refresh();
            }
          } catch (e) {
            if (!signal.aborted) setError(e as Error);
          } finally {
            if (!signal.aborted) setBusy(false);
          }
        }}
      >
        <label className="field">
          {t("text.console_command")}
          <input
            value={read.revoked ? "" : draft}
            maxLength={1024}
            disabled={busy || read.revoked}
            onChange={(e) => {
              setDraft(e.target.value);
              consoleDrafts.set(s.id, e.target.value);
            }}
          />
        </label>
        <button
          className="primary"
          disabled={busy || !canCommand || !draft.trim()}
        >
          {busy ? t("text.working") : t("text.send_command")}
        </button>
        {error && (
          <p role="alert" className="error">
            {messageError(error)}
          </p>
        )}
      </form>
    </section>
  );
}
const logDates = new PrivateCache<string>();
function Logs({ server: s }: { server: Data }) {
  const [selected, setSelected] = useState(logDates.get(s.id) ?? todayUTC());
  const read = useServerRead(
    "server_logs",
    { id: s.id, date: selected },
    readAvailable(s) && /^\d{4}-\d{2}-\d{2}$/.test(selected),
  );
  return (
    <section className="hosting-tool hosting-logs" aria-label={t("text.logs")}>
      <div className="tool-toolbar">
        <label className="field">
          {t("text.log_date_utc")}
          <input
            type="date"
            value={selected}
            max={todayUTC()}
            onChange={(e) => {
              setSelected(e.target.value);
              logDates.set(s.id, e.target.value);
            }}
          />
        </label>
        <button
          disabled={!readAvailable(s) || read.busy || read.revoked}
          onClick={read.refresh}
        >
          {t("text.refresh")}
        </button>
      </div>
      <p>
        {t(
          "text.historical_logs_use_utc_dates_this_view_does_not_switch_28f66ddb87",
        )}
      </p>
      {(read.result?.dates?.length ?? 0) > 0 && (
        <div className="actions" aria-label={t("text.available_log_dates")}>
          {read.result!.dates.map((d: string) => (
            <button
              key={d}
              aria-pressed={d === selected}
              onClick={() => {
                setSelected(d);
                logDates.set(s.id, d);
              }}
            >
              {d}
            </button>
          ))}
        </div>
      )}
      {!readAvailable(s) ? (
        <Unavailable server={s} />
      ) : (
        <ReadState read={read} />
      )}
      {selected && read.result && (
        <>
          <h3>{read.result.date ?? selected} UTC</h3>
          <Output lines={read.result.lines} />
          {read.result.truncated && (
            <p>{t("text.this_log_is_truncated_to_the_response_limit")}</p>
          )}
        </>
      )}
    </section>
  );
}
function Members({ server: s }: { server: Data }) {
  const { open, send, showJob, jobs } = useApp();
  const roles = [
    { value: "guest", label: t("text.member") },
    { value: "administrator", label: t("text.administrator") },
  ];
  return (
    <section
      className="hosting-tool hosting-members"
      aria-label={t("text.members")}
    >
      {!s.members?.length && <Empty>{t("text.no_additional_members")}</Empty>}
      {!!s.members?.length && (
        <table className="hosting-member-table">
          <thead>
            <tr>
              <th scope="col">{t("text.player")}</th>
              <th scope="col">{t("hosting.members.hosting_role")}</th>
              <th scope="col">{t("text.minecraft_operator")}</th>
              <th scope="col">{t("text.actions")}</th>
            </tr>
          </thead>
          <tbody>
            {s.members.map((m: Data) => {
              const submitted = jobs.find(
                (j) =>
                  j.server_id === s.id &&
                  j.member_id === m.account_id &&
                  j.kind?.replaceAll("_", ".") === "server.operator",
              );
              const recorded = m.minecraft_operator_job;
              const op =
                submitted && (!recorded || submitted.id === recorded.id)
                  ? { ...recorded, ...submitted }
                  : recorded;
              const pending =
                op && !["succeeded", "failed", "cancelled"].includes(op.state);
              const applied =
                op?.state === "succeeded" &&
                (op.result?.operator ?? op.operator);
              const supported = s.kind === "custom" && s.software === "paper";
              const verified = m.minecraft_identity?.ready === true;
              const owner = m.is_owner || m.account_id === s.owner;
              return (
                <tr key={m.account_id}>
                  <th scope="row">{m.name}</th>
                  <td>
                    {owner ? (
                      <span>{t("text.owner_administrator")}</span>
                    ) : (
                      <ActionForm
                        fields={[
                          {
                            name: "role",
                            label: t("hosting.members.hosting_role"),
                            type: "select",
                            value: m.role,
                            options:
                              m.role === "operator"
                                ? [
                                    ...roles,
                                    {
                                      value: "operator",
                                      label: t(
                                        "text.legacy_power_and_logs_access",
                                      ),
                                    },
                                  ]
                                : roles,
                          },
                        ]}
                        submit={t("text.save_role")}
                        onSubmit={(v) =>
                          send("server_member", {
                            id: s.id,
                            member: m.account_id,
                            ...v,
                          })
                        }
                      />
                    )}
                  </td>
                  <td>
                    <details className="operator-control">
                      <summary>{t("text.minecraft_operator")}</summary>
                      <p>
                        {op
                          ? pending
                            ? t("text.operator_change_pending")
                            : op.state === "failed"
                              ? t(
                                  "text.operator_change_failed_open_details_before_retrying",
                                )
                              : op.state === "succeeded"
                                ? applied
                                  ? t(
                                      "text.operator_grant_saved_effective_on_next_start",
                                    )
                                  : t(
                                      "text.operator_removal_saved_effective_on_next_start",
                                    )
                                : t("text.operator_state_is_unknown")
                          : t(
                              "text.no_operator_change_recorded_hosting_roles_do_not_grant_984e075385",
                            )}
                      </p>
                      {op?.id && (
                        <button
                          onClick={() =>
                            showJob(op.id, {
                              kind: "server.operator",
                              server_name: s.name,
                            })
                          }
                        >
                          {t("text.view_details")}
                        </button>
                      )}
                      {supported && verified ? (
                        <>
                          <button
                            disabled={!stopped(s) || pending}
                            onClick={() =>
                              open({
                                title: message("text.grant_minecraft_operator"),
                                note: () => (
                                  <p>
                                    {t(
                                      "text.grant_minecraft_op_to_0_on_1_it_takes_effect_on_next_st_4d6f77a129",
                                      m.name,
                                      s.name,
                                    )}
                                  </p>
                                ),
                                type: "server_operator",
                                values: {
                                  id: s.id,
                                  member: m.account_id,
                                  operator: true,
                                },
                                submit: message("text.grant_operator"),
                              })
                            }
                          >
                            {t("text.grant_operator")}
                          </button>
                          <button
                            disabled={!stopped(s) || pending}
                            onClick={() =>
                              open({
                                title: message(
                                  "text.remove_minecraft_operator",
                                ),
                                type: "server_operator",
                                values: {
                                  id: s.id,
                                  member: m.account_id,
                                  operator: false,
                                },
                                note: () => (
                                  <p>
                                    {t(
                                      "text.remove_minecraft_op_from_0_on_1_on_next_start",
                                      m.name,
                                      s.name,
                                    )}
                                  </p>
                                ),
                                submit: message("text.remove_operator"),
                              })
                            }
                          >
                            {t("text.remove_operator")}
                          </button>
                          {!stopped(s) && (
                            <small>
                              {t(
                                "text.stop_this_paper_server_before_changing_minecraft_op",
                              )}
                            </small>
                          )}
                        </>
                      ) : (
                        <p>
                          {supported
                            ? m.minecraft_identity?.reason
                              ? translateError(m.minecraft_identity.reason)
                              : t(
                                  "text.link_and_verify_a_java_account_before_changing_minecraft_op",
                                )
                            : t(
                                "text.minecraft_op_changes_are_supported_only_on_custom_paper_servers",
                              )}
                        </p>
                      )}
                    </details>
                  </td>
                  <td>
                    {!owner && (
                      <button
                        className="quiet danger small"
                        onClick={() =>
                          open({
                            title: message("text.remove_member"),
                            type: "server_member",
                            values: {
                              id: s.id,
                              member: m.account_id,
                              role: null,
                            },
                            note: () => (
                              <p>
                                {t(
                                  "text.remove_0_from_1_hosting_membership_and_minecraft_op_are_separate",
                                  m.name,
                                  s.name,
                                )}
                              </p>
                            ),
                            submit: message("text.remove_member"),
                          })
                        }
                      >
                        {t("text.remove_member")}
                      </button>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      <div className="member-add">
        <h2>{t("text.add_a_member")}</h2>
        <ActionForm
          fields={[
            { name: "member", label: t("text.player"), type: "player" },
            {
              name: "role",
              label: t("hosting.members.hosting_role"),
              type: "select",
              options: roles,
            },
          ]}
          submit={t("text.add_member")}
          onSubmit={(v) => send("server_member", { id: s.id, ...v })}
        />
      </div>
    </section>
  );
}
/** STUB: `status.since` (ISO time of the last state change) is not projected
 * by Core yet; without it the elapsed time is simply omitted. */
function startingSince(s: Data) {
  const since = Date.parse(s.status?.since ?? "");
  if (!Number.isFinite(since)) return null;
  const minutes = Math.max(0, Math.round((Date.now() - since) / 60000));
  return minutes < 1 ? t("text.less_than_a_minute") : t("text.0_min", minutes);
}
function backupSize(b: Data) {
  const bytes = Number(b.manifest?.bytes);
  if (!Number.isFinite(bytes) || bytes <= 0) return null;
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let value = bytes,
    unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return money(Math.round(value * 10) / 10) + " " + units[unit];
}
export function backupMeta(b: Data) {
  return [
    b.scheduled_for ? t("text.automatic") : t("text.manual"),
    b.pinned ? t("text.kept_until_removed") : null,
    backupSize(b),
  ]
    .filter(Boolean)
    .join(" · ");
}
function canBackUp(s: Data) {
  return !s.maintenance && ["running", "stopped"].includes(s.observed);
}
function BackupSummary({ server: s }: { server: Data }) {
  const { act, isWorking } = useApp();
  const backups: Data[] = Array.isArray(s.backups) ? s.backups : [];
  const latest = backups.find((b) => b.state === "ready");
  // Nothing to report and nothing to do: the Backups tab is enough.
  if (!latest && !Array.isArray(s.backups) && !canBackUp(s)) return null;
  return (
    <Card
      title={t("text.backups")}
      action={
        <a href={`#/hosting/servers/${s.id}/backups`}>{t("text.view_all")}</a>
      }
    >
      {(latest || Array.isArray(s.backups)) && (
        <p>
          {latest
            ? t(
                "text.last_saved_copy_0",
                date(latest.completed_at ?? latest.created_at),
              )
            : t("text.no_backups_yet")}
        </p>
      )}
      {canBackUp(s) && (
        <div className="actions">
          <button
            disabled={isWorking("server_backup", { id: s.id })}
            onClick={() => act("server_backup", { id: s.id })}
          >
            {t("text.back_up_now")}
          </button>
        </div>
      )}
    </Card>
  );
}
