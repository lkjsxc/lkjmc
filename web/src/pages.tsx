import { useState, type FormEvent } from "react";
import { useApp } from "./App";
import { jobTitle, api, date, money, type Data } from "./api";
import { t, messageError, renderSystemMessage, translateError } from "./i18n";
import { Card, Empty, Status } from "./ui";
import { jobTarget } from "./jobs";
import { HostingRuntimeBadge, hostingStatus } from "./hostingStatus";
import { family, familyLabel, joinProfile, loaderName } from "./serverProfile";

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
export function ManagedList({ data }: { data: Data }) {
  const hosting = data.hosting;
  const servers: Data[] = data.servers ?? [];
  const canCreate = hosting?.can_create === true;
  return (
    <section className="hosting-collection">
      <div className="hosting-collection-toolbar">
        <HostingCapacity hosting={hosting} />
        {canCreate ? (
          <a className="button primary" href="#/hosting/servers/new">
            {t("text.create_a_server")}
          </a>
        ) : (
          <button disabled aria-describedby="hosting-creation-reason">
            {t("text.create_a_server")}
          </button>
        )}
      </div>
      {!canCreate && (
        <p className="hosting-eligibility" id="hosting-creation-reason">
          {creationReason(hosting)}
        </p>
      )}
      {servers.length ? (
        <table className="hosting-inventory">
          <thead>
            <tr>
              <th scope="col">{t("hosting.inventory_name")}</th>
              <th scope="col">{t("hosting.inventory_runtime")}</th>
              <th scope="col">{t("text.players_online_ae9bb529")}</th>
              <th scope="col">{t("hosting.inventory_software")}</th>
              <th scope="col">{t("hosting.inventory_allocation")}</th>
              <th scope="col">{t("hosting.inventory_observed")}</th>
            </tr>
          </thead>
          <tbody>
            {servers.map((server) => (
              <tr className="server-row linked-row" key={server.id}>
                <th scope="row">
                  <a
                    className="row-link"
                    href={"#/hosting/servers/" + server.id}
                  >
                    {server.name}
                  </a>
                </th>
                <td className="inventory-runtime">
                  <HostingRuntimeBadge server={server} />
                </td>
                <td className="inventory-players">
                  {hostingStatus(server).game_state === "running" &&
                  Number.isFinite(server.players)
                    ? money(server.players)
                    : "—"}
                </td>
                <td className="inventory-software">
                  {joinProfile(server).loader ?? loaderName(server.software)}{" "}
                  {server.version}
                  {joinProfile(server).loaderVersion
                    ? ` · ${joinProfile(server).loaderVersion}`
                    : ""}
                  {joinProfile(server).needsMods && (
                    <span className="tag mods">{t("text.mods_required")}</span>
                  )}
                </td>
                <td className="inventory-allocation">
                  <span>
                    <small>{t("text.memory")}</small>
                    {allocated(server.memory_mib, 1024, "GiB")}
                  </span>
                  <span>
                    <small>{t("text.cpu")}</small>
                    {allocated(server.cpu_millis, 1000, "vCPU")}
                  </span>
                  <span>
                    <small>{t("text.storage")}</small>
                    {allocated(server.storage_mib, 1024, "GiB")}
                  </span>
                </td>
                <td className="inventory-observed">
                  {server.last_observed_at ? (
                    <time dateTime={server.last_observed_at}>
                      {date(server.last_observed_at)}
                    </time>
                  ) : (
                    t("text.not_observed_yet")
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <div className="hosting-empty">
          <h2>{t("hosting.inventory_empty_title")}</h2>
          <p>
            {canCreate
              ? t("hosting.inventory_empty_detail")
              : t("hosting.inventory_access_detail")}
          </p>
        </div>
      )}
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
function presetKey(preset: Data) {
  return `${preset.software}/${preset.version}/${preset.loader_version ?? ""}`;
}
function presetLabel(preset: Data) {
  return `${loaderName(preset.software)} ${preset.version}${preset.loader_version ? ` · ${preset.loader_version}` : ""}`;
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
      <HostingCapacity hosting={hosting} />
      <p className="hosting-capacity-note">{t("hosting.capacity_note")}</p>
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
            <h2>{t("hosting.create_identity")}</h2>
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
            <h2>{t("hosting.create_software")}</h2>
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
                      <optgroup
                        key={kind}
                        label={familyLabel(kind) ?? t("text.server_software")}
                      >
                        {group.map((choice) => (
                          <option
                            key={presetKey(choice)}
                            value={presetKey(choice)}
                          >
                            {presetLabel(choice)} · Java {choice.java}
                          </option>
                        ))}
                      </optgroup>
                    ) : null;
                  },
                )}
                <option value="custom">{t("text.custom_jar")}</option>
              </select>
            </label>
            {!custom && selected.listing?.requires_client_mods === true && (
              <p className="notice">{t("hosting.import_pack")}</p>
            )}
            {!custom &&
              selected.software === "fabric" &&
              !selected.listing?.requires_client_mods && (
                <p className="notice">{t("hosting.import_server_side")}</p>
              )}
            {!choices.some(
              (choice) => family(choice.software) === "modded",
            ) && (
              <small className="field-note">
                {t(
                  "text.modded_loaders_such_as_neoforge_forge_and_fabric_appear_6891a7a9bf",
                )}
              </small>
            )}
            <p>
              {custom
                ? t(
                    "text.create_an_isolated_server_and_upload_your_own_jar_afterward",
                  )
                : t(
                    "text.the_selected_software_and_java_runtime_are_installed_au_d141a95789",
                  )}
            </p>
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
          </section>
          <section className="hosting-form-section">
            <h2>{t("hosting.create_access")}</h2>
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
              <dt>{t("text.storage")}</dt>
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
