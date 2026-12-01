import { useEffect, useState, type FormEvent } from "react";
import { useApp } from "./App";
import { jobTitle, date, money, readJob, type Data } from "./api";
import {
  t,
  message,
  messageError,
  renderSystemMessage,
  translateError,
} from "./i18n";
import { CopyAddress, Empty, ModsTag, Status, SupersededTag } from "./ui";
import { jobTarget, terminal } from "./jobs";
import { deletions } from "./serverSettings";
import { RetainedServers } from "./serverBackups";
import { HostingRuntimeBadge, hostingStatus } from "./hostingStatus";
import {
  family,
  joinProfile,
  runtimeLabel,
  softwareHelp,
  softwareName,
} from "./serverProfile";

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
function creationReason(hosting?: Data) {
  return hosting?.creation_blocked_reason
    ? renderSystemMessage(hosting.creation_blocked_reason)
    : t("hosting.creation_not_allowed");
}
/** Limits matter when something is refused, not on every visit. */
function HostingAllowance({ hosting }: { hosting?: Data }) {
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
/** Say what each group means for the people who will join. */
function groupLabel(kind: "plugins" | "modded" | "vanilla" | "other") {
  return kind === "plugins"
    ? t("hosting.group_plugins")
    : kind === "modded"
      ? t("hosting.group_modded")
      : kind === "vanilla"
        ? t("text.vanilla")
        : t("text.server_software");
}
function presetKey(preset: Data) {
  return `${preset.software}/${preset.version}/${preset.loader_version ?? ""}`;
}
function presetLabel(preset: Data) {
  return runtimeLabel(preset.software, preset.version, preset.loader_version);
}
export function CreateServer({ data }: { data: Data }) {
  const { send, go } = useApp();
  const hosting: Data | undefined = data.hosting;
  const limits = hosting?.limits ?? {};
  const [preset, setPreset] = useState("");
  const [importExisting, setImportExisting] = useState(false);
  const choices: Data[] = data.presets ?? [];
  const selected = choices.find((p) => presetKey(p) === preset) ?? choices[0];
  const custom = preset === "custom" || !selected;
  const minima = (choice?: Data) => ({
    memory:
      Math.max(
        Number(hosting?.minimum_server_memory_mib ?? 0),
        Number(choice?.memory_mib ?? 0),
      ) / 1024,
    cpu:
      Math.max(
        Number(hosting?.minimum_server_cpu_millis ?? 0),
        Number(choice?.cpu_millis ?? 0),
      ) / 1000,
  });
  const { memory: minimumMemory, cpu: minimumCPU } = minima(
    custom ? undefined : selected,
  );
  const cpuStep = Number(hosting?.server_cpu_step_millis ?? 0) / 1000;
  const minimumStorage =
    Number(hosting?.minimum_server_storage_mib ?? 0) / 1024;
  const maximumMemory = Number(limits.memory_mib ?? 0) / 1024;
  const maximumCPU = Number(limits.cpu_millis ?? 0) / 1000;
  const maximumStorage = Number(hosting?.remaining?.storage_mib ?? 0) / 1024;
  const [draft, setDraft] = useState(() => ({
    name: "",
    version: "",
    memory: String(Math.max(minimumMemory, Math.min(2, maximumMemory))),
    cpu: String(minimumCPU),
    storage: String(minimumStorage),
    visibility: "private",
  }));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const canCreate = hosting?.can_create === true;
  const update = (field: keyof typeof draft, value: string) =>
    setDraft((old) => ({ ...old, [field]: value }));
  const selectPreset = (key: string) => {
    setPreset(key);
    const minimum = minima(choices.find((p) => presetKey(p) === key));
    setDraft((old) => ({
      ...old,
      memory: String(Math.max(Number(old.memory), minimum.memory)),
      cpu: String(Math.max(Number(old.cpu), minimum.cpu)),
    }));
  };
  const access = [
    ["private", "text.you_and_administrators"],
    ["invite", "text.invited_players"],
    ["public", "text.public"],
  ];
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || !canCreate) return;
    setBusy(true);
    setError(null);
    try {
      const result = await send("server_create", {
        community: null,
        name: draft.name,
        software: custom ? "custom" : selected.software,
        version: custom ? draft.version : selected.version,
        loader_version: custom ? null : (selected.loader_version ?? null),
        memory_mib: Number(draft.memory) * 1024,
        cpu_millis: Number(draft.cpu) * 1000,
        storage_mib: Number(draft.storage) * 1024,
        visibility: draft.visibility,
      });
      go(
        result.server_id
          ? "/hosting/servers/" +
              result.server_id +
              (importExisting ? "/import" : "")
          : "/hosting/servers",
      );
    } catch (cause) {
      setError(cause);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="hosting-create">
      {!canCreate && (
        <p className="hosting-eligibility" role="status">
          {creationReason(hosting)}
        </p>
      )}
      <form
        className="hosting-create-form"
        onSubmit={(event) => void submit(event)}
      >
        <fieldset disabled={busy || !canCreate}>
          <section className="hosting-form-section">
            <label className="field">
              {t("text.name")}
              <input
                required
                name="name"
                maxLength={64}
                value={draft.name}
                onChange={(event) => update("name", event.target.value)}
              />
            </label>
          </section>
          <section className="hosting-form-section">
            <label className="field">
              {t("text.server_software")}
              <select
                value={custom ? "custom" : presetKey(selected)}
                onChange={(event) => selectPreset(event.target.value)}
              >
                {(["plugins", "modded", "vanilla", "other"] as const).map(
                  (kind) => {
                    const group = choices.filter(
                      (choice) => family(choice.software) === kind,
                    );
                    return group.length ? (
                      <optgroup key={kind} label={groupLabel(kind)}>
                        {group.map((choice) => (
                          <option
                            key={presetKey(choice)}
                            value={presetKey(choice)}
                          >
                            {presetLabel(choice)}
                          </option>
                        ))}
                      </optgroup>
                    ) : null;
                  },
                )}
                <option value="custom">{t("text.custom_jar")}</option>
              </select>
            </label>
            {/* One sentence about what the choice means for friends. */}
            {custom ? (
              <p className="field-help">
                {t(
                  "text.create_an_isolated_server_and_upload_your_own_jar_afterward",
                )}
              </p>
            ) : (
              <p className="field-help">
                {[
                  softwareHelp(selected.software),
                  ["fabric", "quilt"].includes(selected.software)
                    ? selected.listing?.requires_client_mods === true
                      ? t("hosting.import_pack")
                      : t("hosting.import_server_side")
                    : null,
                ]
                  .filter(Boolean)
                  .join(" ")}
              </p>
            )}
            {custom && (
              <label className="field">
                {t("hosting.custom_version")}
                <input
                  required
                  name="version"
                  maxLength={32}
                  value={draft.version}
                  onChange={(event) => update("version", event.target.value)}
                />
                <small>{t("text.match_this_to_the_jar_you_will_use")}</small>
              </label>
            )}
          </section>
          <section className="hosting-form-section">
            <h2>{t("hosting.create_resources")}</h2>
            <div
              className="memory-profiles"
              role="group"
              aria-label={t("text.memory_profile")}
            >
              {(
                [
                  [4, t("hosting.standard_worlds")],
                  [8, t("hosting.large_worlds")],
                  [12, t("hosting.client_modpacks")],
                ] as const
              ).map(([gib, label]) => (
                <button
                  type="button"
                  key={gib}
                  className="small"
                  aria-pressed={Number(draft.memory) === gib}
                  disabled={
                    Number(gib) > maximumMemory || Number(gib) < minimumMemory
                  }
                  onClick={() => update("memory", String(gib))}
                >
                  {gib} GiB · {label}
                </button>
              ))}
            </div>
            <div className="hosting-resource-fields">
              <label className="field">
                {t("hosting.memory_gib")}
                <input
                  required
                  type="number"
                  name="memory"
                  min={minimumMemory}
                  max={maximumMemory}
                  step={1 / 1024}
                  value={draft.memory}
                  onChange={(event) => update("memory", event.target.value)}
                />
                <small>
                  {t("hosting.storage_minimum", {
                    amount: `${money(minimumMemory)} GiB`,
                  })}{" "}
                  ·{" "}
                  {t("hosting.resource_max", {
                    amount: `${money(maximumMemory)} GiB`,
                  })}
                </small>
              </label>
              <label className="field">
                {t("hosting.cpu_vcpu")}
                <input
                  required
                  type="number"
                  name="cpu"
                  min={minimumCPU}
                  max={maximumCPU}
                  step={cpuStep || 1}
                  value={draft.cpu}
                  onChange={(event) => update("cpu", event.target.value)}
                />
                <small>
                  {t("hosting.storage_minimum", {
                    amount: `${money(minimumCPU)} vCPU`,
                  })}{" "}
                  ·{" "}
                  {t("hosting.resource_max", {
                    amount: `${money(maximumCPU)} vCPU`,
                  })}
                </small>
              </label>
              <label className="field">
                {t("hosting.storage_gib")}
                <input
                  required
                  type="number"
                  name="storage"
                  min={minimumStorage}
                  max={maximumStorage}
                  step={1 / 1024}
                  value={draft.storage}
                  onChange={(event) => update("storage", event.target.value)}
                />
                <small>
                  {t("hosting.storage_minimum", {
                    amount: `${money(minimumStorage)} GiB`,
                  })}{" "}
                  ·{" "}
                  {t("hosting.resource_max", {
                    amount: `${money(maximumStorage)} GiB`,
                  })}
                </small>
              </label>
            </div>
          </section>
          <section className="hosting-form-section">
            <h2>{t("text.world")}</h2>
            <fieldset className="choice-list">
              <legend className="sr-only">{t("text.world")}</legend>
              <label className="check-field">
                <input
                  type="radio"
                  name="world-source"
                  checked={!importExisting}
                  onChange={() => setImportExisting(false)}
                />
                <span>
                  {t("text.start_with_a_new_world")}
                  <small>
                    {t("text.minecraft_generates_a_fresh_world_on_first_start")}
                  </small>
                </span>
              </label>
              <label className="check-field">
                <input
                  type="radio"
                  name="world-source"
                  checked={importExisting}
                  onChange={() => setImportExisting(true)}
                />
                <span>
                  {t("text.import_an_existing_world")}
                  <small>{t("hosting.import_prepare")}</small>
                </span>
              </label>
            </fieldset>
            {importExisting && (
              <p className="notice import-storage-hint" role="status">
                {t("hosting.import_storage_hint")}
              </p>
            )}
          </section>
          <section className="hosting-form-section">
            <label className="field">
              {t("text.visibility")}
              <select
                value={draft.visibility}
                onChange={(event) => update("visibility", event.target.value)}
              >
                {access.map(([value, label]) => (
                  <option key={value} value={value}>
                    {t(label)}
                  </option>
                ))}
              </select>
            </label>
          </section>
        </fieldset>
        <aside
          className="hosting-create-summary"
          aria-label={t("hosting.create_summary")}
        >
          <h2>{t("hosting.create_summary")}</h2>
          <dl className="compact-details">
            <div>
              <dt>{t("text.name")}</dt>
              <dd>{draft.name || "—"}</dd>
            </div>
            <div>
              <dt>{t("text.server_software")}</dt>
              <dd>{custom ? t("text.custom_jar") : presetLabel(selected)}</dd>
            </div>
            <div>
              <dt>{t("text.memory")}</dt>
              <dd>
                {draft.memory ? `${money(Number(draft.memory))} GiB` : "—"}
              </dd>
            </div>
            <div>
              <dt>{t("text.cpu")}</dt>
              <dd>{draft.cpu ? `${money(Number(draft.cpu))} vCPU` : "—"}</dd>
            </div>
            <div>
              <dt>{t("hosting.storage")}</dt>
              <dd>
                {draft.storage ? `${money(Number(draft.storage))} GiB` : "—"}
              </dd>
            </div>
            <div>
              <dt>{t("text.visibility")}</dt>
              <dd>
                {t(access.find(([value]) => value === draft.visibility)![1])}
              </dd>
            </div>
          </dl>
          <button
            className="primary"
            disabled={busy || !canCreate}
            type="submit"
          >
            {busy ? t("hosting.create_loading") : t("text.create_server")}
          </button>
          {!!error && (
            <p className="error" role="alert">
              {messageError(error)}
            </p>
          )}
          <HostingAllowance hosting={hosting} />
        </aside>
      </form>
    </div>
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
