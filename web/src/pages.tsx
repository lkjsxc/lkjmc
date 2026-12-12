import { useEffect, useState } from "react";
import { useApp } from "./App";
import { jobTitle, date, money, readJob, type Data } from "./api";
import { t, message, renderSystemMessage, translateError } from "./i18n";
import { CopyAddress, Empty, ModsTag, Status, SupersededTag } from "./ui";
import { jobTarget, terminal } from "./jobs";
import { deletions } from "./serverSettings";
import { RetainedServers } from "./serverBackups";
import { HostingRuntimeBadge, hostingStatus } from "./hostingStatus";
import { joinProfile, softwareName } from "./serverProfile";

export function PageNavigation({ data }: { data: Data }) {
  const { route } = useApp();
  const expeditionJournal =
    route.component === "expeditions" && route.section === "journal";
  if (route.component !== "feed" && !expeditionJournal) return null;
  const base = expeditionJournal
    ? "/worlds/" + route.id + "/expeditions/journal"
    : "/play/" + route.section;
  const query = route.unread ? "unread=true&" : "";
  return (
    <nav className="pagination" aria-label={t("text.history_pages")}>
      {route.section === "notifications" && (
        <>
          <a
            href="#/play/notifications"
            aria-current={!route.unread ? "page" : undefined}
          >
            {t("text.all")}
          </a>
          <a
            href="#/play/notifications?unread=true"
            aria-current={route.unread ? "page" : undefined}
          >
            {t("text.unread")}
          </a>
        </>
      )}
      {route.cursor && (
        <a href={"#" + base + (route.unread ? "?unread=true" : "")}>
          {t("text.latest")}
        </a>
      )}
      {data.next_cursor && (
        <a
          href={
            "#" +
            base +
            "?" +
            query +
            "cursor=" +
            encodeURIComponent(data.next_cursor)
          }
        >
          {t("text.older")}
        </a>
      )}
    </nav>
  );
}
/** A server on its way out: no tools, only what is happening to it. */
function DeletingRow({
  server,
  onSettled,
}: {
  server: Data;
  onSettled: () => void;
}) {
  const { showJob } = useApp();
  const id: string = server.delete_job_id;
  const [state, setState] = useState<string>(
    server.active_operation?.state ?? "queued",
  );
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const job = document.hidden ? null : await readJob(id);
        if (!alive) return;
        if (job) setState(job.state);
        if (job && terminal(job.state)) {
          const known = deletions.get(server.id);
          deletions.set(server.id, {
            job: id,
            name: known?.name ?? server.name,
            backup: known?.backup ?? job.result?.backup?.verified === true,
            state: job.state,
            error: job.error,
          });
          return onSettled();
        }
      } catch {
        /* Members who did not start the deletion follow the list instead. */
      }
      if (alive) timer = setTimeout(poll, 2500);
    }
    void poll();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [id]);
  const known = deletions.get(server.id);
  return (
    <li className="server-row deleting" aria-busy="true">
      <div className="card-head">
        <h2>{server.name}</h2>
        <span className="status status-stopping">{t("hosting.deleting")}</span>
      </div>
      <progress aria-label={t("hosting.deleting")} />
      <p>
        {t(
          state === "queued"
            ? "hosting.delete_queued"
            : known?.backup === false
              ? "hosting.delete_running_no_backup"
              : "hosting.delete_running",
        )}
      </p>
      {(server.active_operation?.can_inspect || known) && (
        <button
          className="small"
          onClick={() =>
            showJob(id, { kind: "server.delete", server_name: server.name })
          }
        >
          {t("text.view_details")}
        </button>
      )}
    </li>
  );
}
export function ManagedList({ data }: { data: Data }) {
  const { me, showToast, showJob, refresh } = useApp();
  const [, settle] = useState(0);
  const hosting = data.hosting;
  const servers: Data[] = data.servers ?? [];
  const retained: Data[] = Array.isArray(data.retained) ? data.retained : [];
  const finished = [...deletions].filter(
    ([id, entry]) =>
      entry.state && !servers.some((s) => s.id === id && s.delete_job_id),
  );
  const forget = (id: string) => {
    deletions.delete(id);
    settle((value) => value + 1);
  };
  const canCreate = hosting?.can_create === true;
  const create = canCreate ? (
    <a className="button primary" href="#/hosting/servers/new">
      {t("text.create_a_server")}
    </a>
  ) : (
    <button disabled aria-describedby="hosting-creation-reason">
      {t("text.create_a_server")}
    </button>
  );
  return (
    <section className="hosting-collection">
      {servers.length > 0 && (
        <div className="hosting-collection-toolbar">
          <p>
            {hosting
              ? t("hosting.list_count", {
                  count: money(hosting.owned?.server_count),
                  limit: money(hosting.limits?.server_count),
                })
              : ""}
          </p>
          {create}
        </div>
      )}
      {!canCreate && (
        <p className="hosting-eligibility" id="hosting-creation-reason">
          {creationReason(hosting)}
        </p>
      )}
      {finished.map(([id, entry]) =>
        entry.state === "succeeded" ? (
          <p className="notice deletion-result" role="status" key={id}>
            <span>
              {t(
                entry.backup
                  ? "hosting.deleted_with_backup"
                  : "hosting.deleted_without_backup",
                { name: entry.name },
              )}
            </span>
            <button className="small quiet" onClick={() => forget(id)}>
              {t("hosting.dismiss")}
            </button>
          </p>
        ) : (
          <p className="error deletion-result" role="alert" key={id}>
            <span>
              {t("hosting.delete_failed", { name: entry.name })}{" "}
              {entry.error ? translateError(entry.error) : ""}
            </span>
            <button
              onClick={() =>
                showJob(entry.job, {
                  kind: "server.delete",
                  server_name: entry.name,
                })
              }
            >
              {t("text.view_details")}
            </button>
            <button onClick={() => forget(id)}>
              {t("text.dismiss_error")}
            </button>
          </p>
        ),
      )}
      {servers.length ? (
        <ul className="server-cards">
          {servers.map((server) => {
            if (server.delete_job_id)
              return (
                <DeletingRow
                  key={server.id}
                  server={server}
                  onSettled={() => {
                    settle((value) => value + 1);
                    refresh();
                  }}
                />
              );
            const status = hostingStatus(server);
            const profile = joinProfile(server, me.game_address);
            const playing =
              status.game_state === "running" &&
              Number.isFinite(server.players);
            return (
              <li
                className={
                  server.superseded
                    ? "server-row linked-row superseded"
                    : "server-row linked-row"
                }
                key={server.id}
              >
                <div className="card-head">
                  <h2>
                    <a
                      className="row-link"
                      href={"#/hosting/servers/" + server.id}
                    >
                      {server.name}
                    </a>
                    {server.superseded && <SupersededTag />}
                  </h2>
                  <HostingRuntimeBadge server={server} />
                </div>
                <p className="inventory-software">
                  {softwareName(server)}
                  {profile.needsMods && <ModsTag />}
                </p>
                {playing && (
                  <p className="inventory-players">
                    {server.players > 0
                      ? t("hosting.players_now", {
                          count: money(server.players),
                        })
                      : t("hosting.nobody_playing")}
                  </p>
                )}
                {/* Lobby-routed servers share the community address in the
                    top bar; only a server's own address belongs on its card. */}
                {profile.address && profile.address !== me.game_address && (
                  <CopyAddress
                    value={profile.address}
                    onCopied={() =>
                      showToast(message("text.server_address_copied"))
                    }
                  />
                )}
              </li>
            );
          })}
        </ul>
      ) : (
        <div className="hosting-empty">
          <h2>{t("hosting.inventory_empty_title")}</h2>
          <p>
            {canCreate
              ? t("hosting.inventory_empty_detail")
              : t("hosting.inventory_access_detail")}
          </p>
          {create}
        </div>
      )}
      <RetainedServers
        retained={retained}
        opened={
          finished.find(
            ([id, entry]) =>
              entry.state === "succeeded" &&
              entry.backup &&
              retained.some((r) => r.id === id),
          )?.[0]
        }
      />
      <HostingAllowance hosting={hosting} />
    </section>
  );
}
function allocated(value: unknown, divisor: number, unit: string) {
  return typeof value === "number" && Number.isFinite(value)
    ? `${money(value / divisor)} ${unit}`
    : "—";
}
export function creationReason(hosting?: Data) {
  return hosting?.creation_blocked_reason
    ? renderSystemMessage(hosting.creation_blocked_reason)
    : t("hosting.creation_not_allowed");
}
/** Limits matter when something is refused, not on every visit. */
export function HostingAllowance({ hosting }: { hosting?: Data }) {
  if (!hosting) return null;
  return (
    <details className="hosting-allowance">
      <summary>{t("hosting.allowance_title")}</summary>
      <HostingCapacity hosting={hosting} />
      <p className="hosting-capacity-note">{t("hosting.capacity_note")}</p>
    </details>
  );
}
function HostingCapacity({ hosting }: { hosting?: Data }) {
  if (!hosting) return null;
  const limits = hosting.limits ?? {};
  const owned = hosting.owned ?? {};
  const reserved = hosting.reserved ?? {};
  const facts = [
    [
      "hosting.capacity_servers",
      money(owned.server_count),
      money(limits.server_count),
    ],
    [
      "hosting.capacity_storage",
      allocated(owned.storage_mib, 1024, "GiB"),
      allocated(limits.storage_mib, 1024, "GiB"),
    ],
    [
      "hosting.capacity_running",
      money(reserved.server_count),
      money(limits.concurrent_servers),
    ],
    [
      "hosting.capacity_memory",
      allocated(reserved.memory_mib, 1024, "GiB"),
      allocated(limits.memory_mib, 1024, "GiB"),
    ],
    [
      "hosting.capacity_cpu",
      allocated(reserved.cpu_millis, 1000, "vCPU"),
      allocated(limits.cpu_millis, 1000, "vCPU"),
    ],
  ];
  return (
    <dl className="hosting-capacity" aria-label={t("text.server_allowance")}>
      {facts.map(([label, used, limit]) => (
        <div key={label}>
          <dt>{t(label)}</dt>
          <dd>{t("hosting.capacity_used_limit", { used, limit })}</dd>
        </div>
      ))}
    </dl>
  );
}
export function AdminHome({ data }: { data: Data }) {
  return (
    <div className="overview-links">
      {[
        ["ranks", "text.hosting_access_tiers"],
        ["backups", "text.official_backups"],
        ["operations", "text.operations"],
        ["audit", "text.audit_log"],
      ].map(([key, label]) => (
        <a className="card overview-link" key={key} href={"#/admin/" + key}>
          <strong>{t(label)}</strong>
          {data.counts?.[key] != null && <span>{money(data.counts[key])}</span>}
        </a>
      ))}
    </div>
  );
}
export function JobList({ jobs = [] }: { jobs?: Data[] }) {
  const { showJob } = useApp();
  jobs = jobs.filter(
    (j) =>
      !["server.logs", "server.files", "server.file.read"].includes(j.kind),
  );
  return jobs.length ? (
    <div className="list">
      {jobs.map((j) => (
        <div className="list-row" key={j.id}>
          <div className="grow">
            <strong>
              {jobTitle(j)}
              {jobTarget(j) ? " · " + jobTarget(j) : ""}
            </strong>
            <small>{date(j.updated_at ?? j.created_at)}</small>
            {j.error && <p className="error">{translateError(j.error)}</p>}
          </div>
          <Status value={j.state} />
          <button onClick={() => showJob(j.id, j)}>
            {t("text.view_details")}
          </button>
        </div>
      ))}
    </div>
  ) : (
    <Empty>{t("text.no_recent_actions")}</Empty>
  );
}
