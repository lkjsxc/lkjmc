import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import { api, ApiError, command, money, type Data } from "./api";
import { useApp } from "./App";
import { message, messageError, t } from "./i18n";
import { ActionForm, Empty } from "./ui";
import { JoinDetails } from "./playerViews";
import { categoryLabel, visibilities } from "./serverProfile";
import { hostingStatus } from "./hostingStatus";
import { PrivateCache } from "./identity";
import {
  changeCounts,
  clone,
  commonProperties,
  heapArgument,
  heapLimit,
  leafAt,
  leaves,
  otherFlags,
  propertyKind,
  propertyNameError,
  rebase,
  same,
  snapshot,
  takeTheirs,
  validate,
  withHeap,
  withLeaf,
  type Overlap,
  type SettingsDoc,
  type Snapshot,
} from "./settingsDocument";

/** Deletions this session started, so the server list can say how they ended. */
export const deletions = new PrivateCache<{
  job: string;
  name: string;
  backup: boolean;
  state?: string;
  error?: unknown;
}>();

const propertyLabels: Record<string, string> = {
  motd: "hosting.property_motd",
  difficulty: "hosting.property_difficulty",
  gamemode: "hosting.property_gamemode",
  "max-players": "hosting.property_max_players",
  pvp: "hosting.property_pvp",
  hardcore: "hosting.property_hardcore",
  "white-list": "hosting.property_whitelist",
  "view-distance": "hosting.property_view_distance",
  "simulation-distance": "hosting.property_simulation_distance",
  "spawn-protection": "hosting.property_spawn_protection",
};
const choiceLabels: Record<string, string> = {
  peaceful: "hosting.choice_peaceful",
  easy: "hosting.choice_easy",
  normal: "hosting.choice_normal",
  hard: "hosting.choice_hard",
  survival: "hosting.choice_survival",
  creative: "hosting.choice_creative",
  adventure: "hosting.choice_adventure",
  spectator: "hosting.choice_spectator",
};

type SaveProblem = "busy" | "invalid" | { cause: unknown } | null;
function useSettingsDocument(server: Data, enabled: boolean) {
  const { refresh } = useApp();
  const [base, setBase] = useState<Snapshot | null>(null);
  const [draft, setDraft] = useState<SettingsDoc | null>(null);
  const [readError, setReadError] = useState<unknown>(null);
  const [problem, setProblem] = useState<SaveProblem>(null);
  const [overlaps, setOverlaps] = useState<Overlap[] | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [discarded, setDiscarded] = useState<SettingsDoc | null>(null);
  const [version, setVersion] = useState(0);
  const [attempt, setAttempt] = useState(0);
  const live = useRef({ base, draft, saving });
  live.current = { base, draft, saving };
  const read = (signal?: AbortSignal) =>
    api(`/api/v1/servers/${server.id}/settings`, { signal }).then(snapshot);
  /** Take a newer revision; unsaved edits are carried onto it, never dropped. */
  function adopt(next: Snapshot) {
    const { base, draft } = live.current;
    if (!base) {
      setBase(next);
      setDraft(clone(next.doc));
    } else if (next.revision <= base.revision || !next.doc) {
      if (next.revision === base.revision && next.applied !== base.applied)
        setBase({ ...base, applied: next.applied });
      return;
    } else if (
      !base.doc ||
      !draft ||
      !Object.values(changeCounts(base.doc, draft)).some(Boolean)
    ) {
      setBase(next);
      setDraft(clone(next.doc));
    } else {
      const merged = rebase(base.doc, draft, next.doc);
      setBase(next);
      setDraft(merged.doc);
      setOverlaps(
        Object.values(changeCounts(next.doc, merged.doc)).some(Boolean)
          ? merged.overlaps
          : null,
      );
    }
    setVersion((value) => value + 1);
  }
  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function load() {
      if (!document.hidden && !live.current.saving)
        try {
          const next = await read(controller.signal);
          if (controller.signal.aborted) return;
          if (!live.current.saving) adopt(next);
          setReadError(null);
        } catch (cause) {
          if (controller.signal.aborted) return;
          setReadError(cause);
          if (cause instanceof ApiError && [403, 404].includes(cause.status)) {
            setBase(null);
            setDraft(null);
          }
        }
      timer = setTimeout(load, 15000);
    }
    void load();
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [server.id, enabled, attempt]);
  const errors = useMemo(
    () => (draft ? validate(draft, Number(server.memory_mib) || 0) : {}),
    [draft, server.memory_mib],
  );
  const counts =
    base?.doc && draft
      ? changeCounts(base.doc, draft)
      : { game: 0, startup: 0, files: 0 };
  const changes = counts.game + counts.startup + counts.files;
  /** Which tabs hold unsaved edits. */
  const changed: Record<string, boolean> = {
    game: counts.game > 0,
    startup: counts.startup > 0,
    files: counts.files > 0,
  };
  function update(change: (doc: SettingsDoc) => void) {
    setDraft((current) => {
      if (!current) return current;
      const next = clone(current);
      change(next);
      return next;
    });
    setSaved(false);
    setDiscarded(null);
    setProblem(null);
  }
  async function save() {
    const { base, draft } = live.current;
    if (!base?.doc || !draft || live.current.saving) return;
    setSaving(true);
    live.current.saving = true;
    setProblem(null);
    setDiscarded(null);
    try {
      const result = await command("server_settings", {
        id: server.id,
        expected_revision: base.revision,
        settings: draft,
      });
      setBase({
        doc: clone(draft),
        revision: Number(result.revision),
        applied: base.applied,
      });
      setOverlaps(null);
      setSaved(true);
      refresh();
    } catch (cause) {
      const status = cause instanceof ApiError ? cause.status : 0;
      if (status === 409) {
        // The same refusal covers a newer revision and a busy server: read
        // again to tell them apart.
        const next = await read().catch(() => null);
        live.current.saving = false;
        if (next?.doc && next.revision > base.revision) adopt(next);
        else setProblem("busy");
      } else setProblem(status === 400 ? "invalid" : { cause });
    } finally {
      live.current.saving = false;
      setSaving(false);
    }
  }
  return {
    base,
    draft,
    readError,
    retry: () => setAttempt((value) => value + 1),
    problem,
    overlaps,
    saving,
    saved,
    discarded,
    version,
    errors,
    changes,
    changed,
    update,
    save,
    keepTheirs(overlap: Overlap) {
      setDraft((current) => current && takeTheirs(current, overlap));
      setOverlaps(
        (current) => current?.filter((entry) => entry !== overlap) ?? null,
      );
      setVersion((value) => value + 1);
    },
    dismissMerge: () => setOverlaps(null),
    discard() {
      if (!base?.doc || !draft) return;
      setDiscarded(draft);
      setDraft(clone(base.doc));
      setOverlaps(null);
      setProblem(null);
      setVersion((value) => value + 1);
    },
    restore() {
      if (!discarded) return;
      setDraft(discarded);
      setDiscarded(null);
      setVersion((value) => value + 1);
    },
  };
}
type Settings = ReturnType<typeof useSettingsDocument>;

export function ServerSettings({ server }: { server: Data }) {
  const { route } = useApp();
  const custom = server.kind === "custom";
  const settings = useSettingsDocument(server, custom);
  const requested =
    new URLSearchParams(route.path.split("?")[1] ?? "").get("tab") ?? "";
  const hasFiles = Object.keys(settings.draft?.configs ?? {}).length > 0;
  const tabs = [
    ["general", "hosting.settings_general"],
    ...(custom
      ? [
          ["game", "hosting.settings_game"],
          ["startup", "hosting.settings_startup"],
          ...(hasFiles || requested === "files"
            ? [["files", "hosting.settings_files"]]
            : []),
          ["managed", "hosting.settings_managed"],
        ]
      : []),
  ];
  const tab = tabs.some(([id]) => id === requested) ? requested : "general";
  const base = `#/hosting/servers/${server.id}/settings`;
  return (
    <>
      {tabs.length > 1 && (
        <nav className="task-tabs" aria-label={t("text.settings")}>
          {tabs.map(([id, label]) => (
            <a
              key={id}
              href={id === "general" ? base : `${base}?tab=${id}`}
              aria-current={id === tab ? "page" : undefined}
            >
              {t(label)}
              {settings.changed[id] && (
                <span className="unsaved-dot" aria-hidden="true" />
              )}
            </a>
          ))}
        </nav>
      )}
      {["game", "startup", "files"].includes(tab) && (
        <RestartNotice server={server} settings={settings} />
      )}
      {tab === "general" && <General server={server} />}
      {tab === "managed" && <Managed server={server} />}
      {["game", "startup", "files"].includes(tab) && (
        <SettingsFrame server={server} settings={settings}>
          {tab === "game" && <GameSettings settings={settings} />}
          {tab === "startup" && (
            <StartupSettings server={server} settings={settings} />
          )}
          {tab === "files" && <ConfigFiles settings={settings} />}
        </SettingsFrame>
      )}
    </>
  );
}

/** Saved settings only reach Minecraft on its next start; say so until then. */
export function RestartNotice({
  server,
  settings,
}: {
  server: Data;
  settings?: Settings;
}) {
  const { act, open, isWorking } = useApp();
  const saved = settings?.base?.revision ?? server.settings_revision;
  const applied = settings?.base?.applied ?? server.settings_applied_revision;
  if (typeof saved !== "number" || typeof applied !== "number") return null;
  if (saved === applied) return null;
  const status = hostingStatus(server);
  const busy =
    isWorking("server_start", { id: server.id }) ||
    isWorking("server_stop", { id: server.id });
  return (
    <div className="notice restart-notice" role="status">
      <p>
        {t(
          status.game_state === "stopped"
            ? "hosting.restart_stopped"
            : "hosting.restart_running",
        )}
        <small>{t("hosting.restart_revisions", { saved, applied })}</small>
      </p>
      {status.game_state === "stopped" && status.actions.start.allowed && (
        <button
          disabled={busy}
          onClick={() => act("server_start", { id: server.id })}
        >
          {t("text.start_minecraft")}
        </button>
      )}
      {status.game_state === "running" && status.actions.stop.allowed && (
        <button
          disabled={busy}
          onClick={() =>
            open({
              title: message("text.stop_server"),
              type: "server_stop",
              values: { id: server.id },
              note: () => (
                <p>
                  {t(
                    "text.save_and_stop_0_connected_players_will_be_disconnected",
                    server.name,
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
    </div>
  );
}

function General({ server: s }: { server: Data }) {
  const { send } = useApp();
  return (
    <div className="settings-general">
      <section className="hosting-tool" aria-labelledby="settings-server">
        <h2 id="settings-server">{t("hosting.settings_server")}</h2>
        <ActionForm
          fields={[
            { name: "name", label: t("text.name"), value: s.name, max: 64 },
            {
              name: "visibility",
              label: t("text.visibility"),
              type: "select",
              value: s.visibility,
              options: Object.entries(visibilities)
                // The lobby and the official world stay open to everyone.
                .filter(
                  ([value]) =>
                    s.kind === "custom" ||
                    (value !== "society" && value !== "closed"),
                )
                .map(([value, label]) => ({ value, label: t(label) })),
            },
          ]}
          onSubmit={(v) => send("server_configure", { id: s.id, ...v })}
        />
        <DeleteServer server={s} />
      </section>
      <section className="hosting-tool" aria-labelledby="settings-join">
        <h2 id="settings-join">{t("text.how_players_join")}</h2>
        <ServerMetadataForm server={s} />
        <details className="hosting-details">
          <summary>{t("hosting.join_preview")}</summary>
          <JoinDetails world={s} />
        </details>
      </section>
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

/** Deleting is confirmed once, here. With the final backup the server can be
 * brought back as a new one; without it the name must be typed. */
function DeleteServer({ server: s }: { server: Data }) {
  const { me, go } = useApp();
  const [asking, setAsking] = useState(false);
  const [backup, setBackup] = useState(true);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const first = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (asking) first.current?.focus();
  }, [asking]);
  if (
    s.kind !== "custom" ||
    !(s.owner === me.account.id || me.account.administrator === true)
  )
    return null;
  const blocked = s.inspection
    ? "hosting.delete_close_files"
    : ["unprovisioned", "provisioning"].includes(s.observed)
      ? "hosting.delete_creating"
      : s.maintenance || s.active_operation
        ? "hosting.delete_busy"
        : null;
  const cancel = () => {
    setAsking(false);
    setTyped("");
    setBackup(true);
    setError(null);
    trigger.current?.focus();
  };
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy || blocked || (!backup && typed !== s.name)) return;
    setBusy(true);
    setError(null);
    try {
      const result = await command("server_delete", {
        id: s.id,
        skip_backup: !backup,
      });
      deletions.set(s.id, { job: result.job_id, name: s.name, backup });
      go("/hosting/servers");
    } catch (cause) {
      setError(cause);
      setBusy(false);
    }
  }
  return (
    <div className="danger-zone">
      {!asking ? (
        <>
          <button
            ref={trigger}
            className="quiet danger"
            disabled={!!blocked}
            aria-describedby={blocked ? "delete-blocked" : undefined}
            onClick={() => setAsking(true)}
          >
            {t("hosting.delete_open")}
          </button>
          {blocked && (
            <small id="delete-blocked">
              {t(blocked)}{" "}
              {s.inspection && (
                <a href={`#/hosting/servers/${s.id}/files`}>
                  {t("text.open_files")}
                </a>
              )}
            </small>
          )}
        </>
      ) : (
        <form
          className="delete-confirm"
          onSubmit={(event) => void submit(event)}
          onKeyDown={(event) => {
            if (event.key === "Escape" && !busy) cancel();
          }}
        >
          <h3>{t("hosting.delete_title", { name: s.name })}</h3>
          <p>
            {t(
              hostingStatus(s).game_state === "running"
                ? "hosting.delete_effect_running"
                : "hosting.delete_effect",
            )}
          </p>
          <label className="field check-field">
            <input
              ref={first}
              type="checkbox"
              checked={backup}
              disabled={busy}
              onChange={(event) => setBackup(event.target.checked)}
            />
            <span>
              {t("hosting.delete_backup")}
              <small>{t("hosting.delete_backup_hint")}</small>
            </span>
          </label>
          {!backup && (
            <label className="field">
              {t("hosting.delete_type_name", { name: s.name })}
              <input
                value={typed}
                disabled={busy}
                autoComplete="off"
                spellCheck={false}
                aria-describedby="delete-loss"
                onChange={(event) => setTyped(event.target.value)}
              />
              <small id="delete-loss" className="danger-text">
                {t("hosting.delete_loss")}
              </small>
            </label>
          )}
          {!!error && (
            <p className="error" role="alert">
              {error instanceof ApiError && error.status === 409
                ? t("hosting.delete_busy")
                : messageError(error)}
            </p>
          )}
          <div className="actions">
            <button
              className="primary danger"
              disabled={busy || !!blocked || (!backup && typed !== s.name)}
            >
              {busy
                ? t("text.working")
                : t(
                    backup ? "hosting.delete_submit" : "hosting.delete_forever",
                  )}
            </button>
            <button type="button" disabled={busy} onClick={cancel}>
              {t("text.cancel")}
            </button>
          </div>
        </form>
      )}
    </div>
  );
}

function SettingsFrame({
  server,
  settings,
  children,
}: {
  server: Data;
  settings: Settings;
  children: ReactNode;
}) {
  const {
    base,
    draft,
    readError,
    problem,
    overlaps,
    saving,
    saved,
    discarded,
    errors,
    changes,
  } = settings;
  const invalid = Object.keys(errors).length;
  const form = useRef<HTMLFormElement>(null);
  if (!base)
    return readError ? (
      <p className="error" role="alert">
        {messageError(readError)}
        <button onClick={settings.retry}>{t("text.retry")}</button>
      </p>
    ) : (
      <p className="loading" role="status">
        {t("text.loading")}
      </p>
    );
  if (!base.doc || !draft)
    return (
      <section className="hosting-tool">
        <Empty>
          {t("hosting.settings_unrecorded")}{" "}
          <a href={`#/hosting/servers/${server.id}/files`}>
            {t("text.open_files")}
          </a>
        </Empty>
      </section>
    );
  const waiting = server.inspection
    ? "hosting.settings_close_files"
    : server.maintenance || server.active_operation
      ? "hosting.settings_wait"
      : null;
  return (
    <form
      ref={form}
      className="hosting-tool settings-document"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        // A config value that cannot be read yet is only marked in its row.
        const unread = form.current?.querySelector<HTMLElement>(
          ".setting-row [aria-invalid=true]",
        );
        if (invalid || unread) {
          (
            unread ??
            form.current?.querySelector<HTMLElement>("[aria-invalid=true]")
          )?.focus();
          return;
        }
        if (changes && !waiting) void settings.save();
      }}
    >
      {!!readError && (
        <p className="error" role="alert">
          {messageError(readError)}{" "}
          {t("text.previously_loaded_data_is_still_shown")}
        </p>
      )}
      {overlaps && (
        <div className="notice merge-notice" role="alert">
          <p>
            {t(
              overlaps.length
                ? "hosting.settings_merged_overlap"
                : "hosting.settings_merged",
            )}
          </p>
          {overlaps.length > 0 && (
            <ul>
              {overlaps.map((overlap) => (
                <li key={overlap.id}>
                  <code>{overlap.label}</code>
                  <span>
                    {t("hosting.settings_theirs_mine", {
                      theirs: overlap.theirs,
                      mine: overlap.mine,
                    })}
                  </span>
                  <button
                    type="button"
                    className="small"
                    onClick={() => settings.keepTheirs(overlap)}
                  >
                    {t("hosting.settings_use_theirs")}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <button
            type="button"
            className="small quiet"
            onClick={settings.dismissMerge}
          >
            {t("hosting.dismiss")}
          </button>
        </div>
      )}
      <div key={settings.version}>{children}</div>
      <div className="save-bar">
        <p role="status">
          {saving
            ? t("text.saving")
            : invalid
              ? t("hosting.settings_invalid_count", { count: money(invalid) })
              : changes
                ? t("hosting.settings_unsaved", { count: money(changes) })
                : saved
                  ? t("hosting.settings_saved")
                  : discarded
                    ? t("hosting.settings_discarded")
                    : ""}
          {!!changes && waiting && (
            <small>
              {t(waiting)}{" "}
              {server.inspection && (
                <a href={`#/hosting/servers/${server.id}/files`}>
                  {t("text.open_files")}
                </a>
              )}
            </small>
          )}
        </p>
        {problem && (
          <p className="error" role="alert">
            {problem === "busy"
              ? t("hosting.settings_busy")
              : problem === "invalid"
                ? t("hosting.settings_refused")
                : messageError(problem.cause)}
          </p>
        )}
        {discarded && !changes && (
          <button type="button" className="quiet" onClick={settings.restore}>
            {t("hosting.undo")}
          </button>
        )}
        {changes > 0 && (
          <button
            type="button"
            className="quiet"
            disabled={saving}
            onClick={settings.discard}
          >
            {t("hosting.settings_discard")}
          </button>
        )}
        <button
          className="primary"
          disabled={!changes || saving || (!!waiting && !invalid)}
        >
          {t("hosting.settings_save")}
        </button>
      </div>
    </form>
  );
}

/** A one-line input deletes line breaks, so a value that has them gets a
 * textarea. */
const multiline = (...values: unknown[]) =>
  values.some((value) => typeof value === "string" && /[\r\n]/.test(value));

function PropertyRow({ name, settings }: { name: string; settings: Settings }) {
  const id = useId();
  const draft = settings.draft!;
  const original = settings.base!.doc!.properties[name];
  const value = draft.properties[name];
  const label = propertyLabels[name];
  const title = (
    <>
      {label && <span>{t(label)}</span>}
      <code>{name}</code>
    </>
  );
  if (value === undefined)
    return (
      <div className="setting-row removed">
        <span className="setting-name">{title}</span>
        <div className="setting-control">
          <span>{t("hosting.settings_removed")}</span>
          <button
            type="button"
            className="small"
            onClick={() =>
              settings.update((doc) => {
                doc.properties[name] = original;
              })
            }
          >
            {t("hosting.undo")}
          </button>
        </div>
      </div>
    );
  const kind = propertyKind(name, original ?? value);
  const error = settings.errors["p:" + name];
  const set = (next: string) =>
    settings.update((doc) => {
      doc.properties[name] = next;
    });
  const shared = {
    id,
    "aria-invalid": error ? true : undefined,
    "aria-describedby": error ? id + "-error" : undefined,
  };
  return (
    <div className={value !== original ? "setting-row changed" : "setting-row"}>
      <label className="setting-name" htmlFor={id}>
        {title}
      </label>
      <div className="setting-control">
        {kind.type === "flag" && ["true", "false"].includes(value) ? (
          <input
            {...shared}
            type="checkbox"
            checked={value === "true"}
            onChange={(event) => set(event.target.checked ? "true" : "false")}
          />
        ) : kind.type === "choice" ? (
          <select
            {...shared}
            value={value}
            onChange={(event) => set(event.target.value)}
          >
            {[
              ...kind.options,
              ...(kind.options.includes(value) ? [] : [value]),
            ].map((option) => (
              <option key={option} value={option}>
                {choiceLabels[option] ? t(choiceLabels[option]) : option}
              </option>
            ))}
          </select>
        ) : kind.type === "number" ? (
          <input
            {...shared}
            type="number"
            inputMode="numeric"
            step={1}
            min={kind.min}
            max={kind.max}
            value={value}
            onChange={(event) => set(event.target.value)}
          />
        ) : multiline(original, value) ? (
          <textarea
            {...shared}
            rows={3}
            value={value}
            maxLength={1024}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => set(event.target.value)}
          />
        ) : (
          <input
            {...shared}
            value={value}
            maxLength={1024}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => set(event.target.value)}
          />
        )}
        <button
          type="button"
          className="icon-button remove"
          aria-label={t("hosting.settings_remove", { name })}
          title={t("hosting.settings_remove", { name })}
          onClick={() =>
            settings.update((doc) => {
              delete doc.properties[name];
            })
          }
        >
          ×
        </button>
      </div>
      {error && (
        <small className="field-error" id={id + "-error"} role="alert">
          {error}
        </small>
      )}
    </div>
  );
}
function GameSettings({ settings }: { settings: Settings }) {
  const [filter, setFilter] = useState("");
  const draft = settings.draft!;
  const names = Array.from(
    new Set([
      ...Object.keys(settings.base!.doc!.properties),
      ...Object.keys(draft.properties),
    ]),
  );
  const common = commonProperties.filter((name) => names.includes(name));
  const rest = names
    .filter((name) => !commonProperties.includes(name))
    .sort((a, b) => a.localeCompare(b));
  const wanted = filter.trim().toLowerCase();
  const shown = rest.filter((name) => name.toLowerCase().includes(wanted));
  return (
    <>
      {common.length > 0 && (
        <div className="setting-rows">
          {common.map((name) => (
            <PropertyRow key={name} name={name} settings={settings} />
          ))}
        </div>
      )}
      <div className="setting-head">
        <h2>{t("hosting.settings_all", { count: money(rest.length) })}</h2>
        {rest.length > 8 && (
          <input
            type="search"
            value={filter}
            placeholder={t("hosting.settings_filter")}
            aria-label={t("hosting.settings_filter")}
            onChange={(event) => setFilter(event.target.value)}
          />
        )}
      </div>
      <div className="setting-rows">
        {shown.map((name) => (
          <PropertyRow key={name} name={name} settings={settings} />
        ))}
      </div>
      {wanted && !shown.length && (
        <p className="setting-none">{t("hosting.settings_no_match")}</p>
      )}
      <AddProperty settings={settings} />
    </>
  );
}
function AddProperty({ settings }: { settings: Settings }) {
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [error, setError] = useState("");
  const list = useId();
  const field = useRef<HTMLInputElement>(null);
  const draft = settings.draft!;
  function add() {
    const key = name.trim();
    const refused = propertyNameError(draft, key);
    setError(refused);
    if (refused) return field.current?.focus();
    settings.update((doc) => {
      doc.properties[key] = value;
    });
    setName("");
    setValue("");
    field.current?.focus();
  }
  const enter = (event: React.KeyboardEvent) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    add();
  };
  return (
    <div className="setting-add">
      <label className="field">
        {t("hosting.settings_add_name")}
        <input
          ref={field}
          className="mono"
          list={list}
          value={name}
          maxLength={1024}
          autoComplete="off"
          spellCheck={false}
          aria-invalid={error ? true : undefined}
          onKeyDown={enter}
          onChange={(event) => {
            setName(event.target.value);
            setError("");
          }}
        />
        <datalist id={list}>
          {commonProperties
            .filter((key) => !(key in draft.properties))
            .map((key) => (
              <option key={key} value={key} />
            ))}
        </datalist>
      </label>
      <label className="field">
        {t("hosting.settings_add_value")}
        <input
          value={value}
          maxLength={1024}
          autoComplete="off"
          spellCheck={false}
          onKeyDown={enter}
          onChange={(event) => setValue(event.target.value)}
        />
      </label>
      <button type="button" disabled={!name.trim()} onClick={add}>
        {t("hosting.settings_add")}
      </button>
      {error && (
        <small className="field-error" role="alert">
          {error}
        </small>
      )}
    </div>
  );
}

function HeapField({
  prefix,
  label,
  settings,
}: {
  prefix: "-Xms" | "-Xmx";
  label: string;
  settings: Settings;
}) {
  const id = useId();
  const args = settings.draft!.jvm_args!;
  const heap = heapArgument(args, prefix);
  const error = settings.errors[prefix === "-Xms" ? "jvm:xms" : "jvm:xmx"];
  const set = (amount: string, unit: string) =>
    settings.update((doc) => {
      doc.jvm_args = withHeap(doc.jvm_args ?? [], prefix, amount, unit);
    });
  return (
    <div className="field heap-field">
      <label htmlFor={id}>{label}</label>
      <div>
        <input
          id={id}
          type="number"
          inputMode="numeric"
          min={1}
          step={1}
          value={heap.amount}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? id + "-error" : undefined}
          onChange={(event) => set(event.target.value, heap.unit)}
        />
        <select
          aria-label={t("hosting.settings_unit", { name: label })}
          value={heap.unit}
          onChange={(event) => set(heap.amount, event.target.value)}
        >
          {heap.unit === "" && <option value="">B</option>}
          {heap.unit === "k" && <option value="k">KiB</option>}
          <option value="m">MiB</option>
          <option value="g">GiB</option>
        </select>
      </div>
      {error && (
        <small className="field-error" id={id + "-error"} role="alert">
          {error}
        </small>
      )}
    </div>
  );
}
function StartupSettings({
  server,
  settings,
}: {
  server: Data;
  settings: Settings;
}) {
  const args = settings.draft!.jvm_args;
  const [flags, setFlags] = useState(() => otherFlags(args ?? []).join("\n"));
  const id = useId();
  if (!args)
    return (
      <div className="setting-unrecorded">
        <p>{t("hosting.settings_jvm_unrecorded")}</p>
        <button
          type="button"
          onClick={() =>
            settings.update((doc) => {
              doc.jvm_args = ["-Xms", "-Xmx"];
            })
          }
        >
          {t("hosting.settings_jvm_set")}
        </button>
      </div>
    );
  const error = settings.errors["jvm:flags"];
  const memory = Number(server.memory_mib);
  return (
    <>
      <div className="heap-fields">
        <HeapField
          prefix="-Xms"
          label={t("hosting.settings_heap_initial")}
          settings={settings}
        />
        <HeapField
          prefix="-Xmx"
          label={t("hosting.settings_heap_maximum")}
          settings={settings}
        />
      </div>
      {memory > 0 && (
        <p className="field-help">
          {t("hosting.settings_heap_help", {
            limit: heapLimit(memory),
            memory,
          })}
        </p>
      )}
      <label className="field" htmlFor={id}>
        {t("hosting.settings_flags")}
      </label>
      <textarea
        id={id}
        className="mono jvm-flags"
        rows={Math.min(14, Math.max(4, flags.split("\n").length + 1))}
        value={flags}
        spellCheck={false}
        autoComplete="off"
        autoCapitalize="off"
        aria-invalid={error ? true : undefined}
        aria-describedby={id + "-hint"}
        onChange={(event) => {
          const text = event.target.value;
          setFlags(text);
          settings.update((doc) => {
            const current = doc.jvm_args ?? [];
            doc.jvm_args = [
              ...current.filter(
                (arg) => arg.startsWith("-Xms") || arg.startsWith("-Xmx"),
              ),
              ...text
                .split("\n")
                .map((line) => line.trim())
                .filter(Boolean),
            ];
          });
        }}
      />
      <small
        id={id + "-hint"}
        className={error ? "field-error" : "field-help"}
        role={error ? "alert" : undefined}
      >
        {error ?? t("hosting.settings_flags_hint")}
      </small>
    </>
  );
}

function LeafRow({
  file,
  path,
  settings,
}: {
  file: string;
  path: string[];
  settings: Settings;
}) {
  const id = useId();
  const [invalid, setInvalid] = useState(false);
  const value = leafAt(settings.draft!.configs[file], path);
  const original = leafAt(settings.base!.doc!.configs[file], path);
  const set = (next: unknown) =>
    settings.update((doc) => {
      doc.configs[file] = withLeaf(doc.configs[file], path, next);
    });
  const kind =
    typeof original === "boolean" || typeof original === "number"
      ? typeof original
      : typeof original === "string"
        ? "string"
        : "json";
  return (
    <div
      className={same(value, original) ? "setting-row" : "setting-row changed"}
    >
      <label className="setting-name" htmlFor={id}>
        <code>{path.join(".")}</code>
      </label>
      <div className="setting-control">
        {kind === "boolean" ? (
          <input
            id={id}
            type="checkbox"
            checked={value === true}
            onChange={(event) => set(event.target.checked)}
          />
        ) : kind === "number" ? (
          <input
            id={id}
            type="number"
            step="any"
            defaultValue={String(value)}
            aria-invalid={invalid ? true : undefined}
            onChange={(event) => {
              const number = event.target.valueAsNumber;
              setInvalid(!Number.isFinite(number));
              // Never keep a half-typed number as the edit.
              set(Number.isFinite(number) ? number : original);
            }}
          />
        ) : kind === "string" && multiline(original, value) ? (
          <textarea
            id={id}
            rows={3}
            value={String(value ?? "")}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => set(event.target.value)}
          />
        ) : kind === "string" ? (
          <input
            id={id}
            value={String(value ?? "")}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => set(event.target.value)}
          />
        ) : (
          <input
            id={id}
            className="mono"
            defaultValue={JSON.stringify(value)}
            spellCheck={false}
            autoComplete="off"
            aria-invalid={invalid ? true : undefined}
            onChange={(event) => {
              try {
                set(JSON.parse(event.target.value));
                setInvalid(false);
              } catch {
                setInvalid(true);
                set(original);
              }
            }}
          />
        )}
      </div>
      {invalid && (
        <small className="field-error" role="alert">
          {t(
            kind === "number"
              ? "hosting.settings_number"
              : "hosting.settings_json",
          )}
        </small>
      )}
    </div>
  );
}
function ConfigFiles({ settings }: { settings: Settings }) {
  const files = Object.keys(settings.draft!.configs).sort();
  const [chosen, setChosen] = useState(files[0] ?? "");
  const [filter, setFilter] = useState("");
  const file = files.includes(chosen) ? chosen : (files[0] ?? "");
  if (!file) return <Empty>{t("hosting.settings_no_files")}</Empty>;
  const all = leaves(settings.base!.doc!.configs[file]);
  const wanted = filter.trim().toLowerCase();
  const shown = all.filter((leaf) =>
    leaf.path.join(".").toLowerCase().includes(wanted),
  );
  return (
    <>
      <div className="setting-head">
        <label className="field">
          {t("text.file")}
          <select
            className="mono"
            value={file}
            onChange={(event) => {
              setChosen(event.target.value);
              setFilter("");
            }}
          >
            {files.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </label>
        {all.length > 8 && (
          <input
            type="search"
            value={filter}
            placeholder={t("hosting.settings_filter")}
            aria-label={t("hosting.settings_filter")}
            onChange={(event) => setFilter(event.target.value)}
          />
        )}
      </div>
      <div className="setting-rows" key={file}>
        {shown.map((leaf) => (
          <LeafRow
            key={JSON.stringify(leaf.path)}
            file={file}
            path={leaf.path}
            settings={settings}
          />
        ))}
      </div>
      {!shown.length && (
        <p className="setting-none">
          {t(
            all.length
              ? "hosting.settings_no_match"
              : "hosting.settings_empty_file",
          )}
        </p>
      )}
    </>
  );
}

const hidden = (value: unknown) => value === "<redacted>";
const overrideValue = (value: unknown) =>
  hidden(value) ? (
    <span className="tag">{t("hosting.override_hidden")}</span>
  ) : value === null || value === undefined || value === "" ? (
    <span className="override-unset">{t("hosting.settings_not_set")}</span>
  ) : (
    <code>{typeof value === "string" ? value : JSON.stringify(value)}</code>
  );
/** What the host replaced in an imported server, value by value. */
export function Overrides({ overrides }: { overrides: Data[] }) {
  return (
    <table className="override-table">
      <thead>
        <tr>
          <th scope="col">{t("hosting.override_setting")}</th>
          <th scope="col">{t("hosting.override_imported")}</th>
          <th scope="col">{t("hosting.override_in_use")}</th>
        </tr>
      </thead>
      <tbody>
        {overrides.map((entry, index) => (
          <tr key={index}>
            <th scope="row">
              <code>{String(entry.key)}</code>
              <small>{String(entry.path)}</small>
            </th>
            <td data-label={t("hosting.override_imported")}>
              {overrideValue(entry.old)}
            </td>
            <td data-label={t("hosting.override_in_use")}>
              {overrideValue(entry.new)}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
function Managed({ server }: { server: Data }) {
  const [report, setReport] = useState<Data | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    setError(null);
    api(`/api/v1/servers/${server.id}/import-report`, {
      signal: controller.signal,
    })
      .then(setReport)
      .catch((cause) => {
        if (!controller.signal.aborted) setError(cause);
      });
    return () => controller.abort();
  }, [server.id, attempt]);
  const overrides = report?.verification?.overrides;
  return (
    <section
      className="hosting-tool"
      aria-label={t("hosting.settings_managed")}
    >
      <p className="managed-lead">{t("hosting.override_lead")}</p>
      {error ? (
        <p className="error" role="alert">
          {messageError(error)}
          <button onClick={() => setAttempt((value) => value + 1)}>
            {t("text.retry")}
          </button>
        </p>
      ) : !report ? (
        <p className="loading" role="status">
          {t("text.loading")}
        </p>
      ) : !Array.isArray(overrides) ? (
        <Empty>{t("hosting.override_no_import")}</Empty>
      ) : !overrides.length ? (
        <Empty>{t("hosting.override_none")}</Empty>
      ) : (
        <Overrides overrides={overrides} />
      )}
    </section>
  );
}
