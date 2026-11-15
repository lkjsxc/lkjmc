import { useEffect, useRef, useState } from "react";
import { api, bytes, command, date, day, money, type Data } from "./api";
import { useApp } from "./App";
import { messageError, t } from "./i18n";
import { Empty, Status } from "./ui";
import { PrivateCache } from "./identity";

/** Restores this session started: backup id to the server it became. */
const restores = new PrivateCache<{ server: string; job: string }>();

export function backupMeta(b: Data) {
  return [
    // The retained list does not say how a backup was made; say nothing then.
    "scheduled_for" in b
      ? b.scheduled_for
        ? t("text.automatic")
        : t("text.manual")
      : null,
    b.pinned ? t("text.kept_until_removed") : null,
    bytes(b.manifest?.bytes),
  ]
    .filter(Boolean)
    .join(" · ");
}
/** A backup carries its own runtime and settings, or it cannot become a
 * server. Lists without the manifest leave that to Core. */
export const backupCount = (count: number) =>
  count === 1
    ? t("hosting.backup_count_one")
    : t("hosting.backup_count", { count: money(count) });
const restorable = (b: Data) =>
  b.state === "ready" &&
  (!("manifest" in b) ||
    (typeof b.manifest?.configuration?.software === "string" &&
      typeof b.manifest.configuration.settings === "object" &&
      b.manifest.configuration.settings !== null));

function BackupRow({
  source,
  backup: b,
  live,
}: {
  source: string;
  backup: Data;
  live: boolean;
}) {
  const { refresh } = useApp();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [made, setMade] = useState(() => restores.get(b.id));
  const trigger = useRef<HTMLButtonElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (asking) confirm.current?.focus();
  }, [asking]);
  const when = date(b.completed_at ?? b.created_at);
  const meta = backupMeta(b);
  const cancel = () => {
    setAsking(false);
    setError(null);
    trigger.current?.focus();
  };
  async function restore() {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const result = await command("server_restore", {
        id: source,
        backup: b.id,
      });
      const next = { server: result.server_id, job: result.job_id };
      restores.set(b.id, next);
      setMade(next);
      setAsking(false);
      refresh();
    } catch (cause) {
      setError(cause);
    } finally {
      setBusy(false);
    }
  }
  return (
    <li className="backup-row">
      <div className="backup-main">
        <div className="grow">
          <strong>{when}</strong>
          {meta && <small>{meta}</small>}
        </div>
        {b.state !== "ready" && <Status value={b.state} />}
        {made ? (
          <a className="button" href={`#/hosting/servers/${made.server}`}>
            {t("hosting.restore_open")}
          </a>
        ) : restorable(b) ? (
          !asking && (
            <button ref={trigger} onClick={() => setAsking(true)}>
              {t("hosting.restore_as_new")}
            </button>
          )
        ) : (
          b.state === "ready" && (
            <small className="backup-unrestorable">
              {t("hosting.restore_unavailable")}
            </small>
          )
        )}
      </div>
      {made && (
        <p className="backup-note" role="status">
          {t("hosting.restore_started")}
        </p>
      )}
      {asking && !made && (
        <div
          className="row-confirm"
          role="group"
          aria-label={t("hosting.restore_as_new")}
          onKeyDown={(event) => {
            if (event.key === "Escape" && !busy) cancel();
          }}
        >
          <p>
            {t(
              live
                ? "hosting.restore_confirm"
                : "hosting.restore_confirm_deleted",
              {
                date: when,
              },
            )}
          </p>
          <div className="actions">
            <button
              ref={confirm}
              className="primary"
              disabled={busy}
              onClick={() => void restore()}
            >
              {busy ? t("text.working") : t("hosting.restore_submit")}
            </button>
            <button disabled={busy} onClick={cancel}>
              {t("text.cancel")}
            </button>
          </div>
          {!!error && (
            <p className="error" role="alert">
              {(error as { systemMessage?: { id?: string } }).systemMessage
                ?.id === "text.backup_verification_is_missing"
                ? t("hosting.restore_unavailable")
                : messageError(error)}
            </p>
          )}
        </div>
      )}
    </li>
  );
}
export function BackupRows({
  source,
  backups,
  live = true,
}: {
  source: string;
  backups: Data[];
  live?: boolean;
}) {
  return (
    <ul className="backup-list">
      {backups.map((backup) => (
        <BackupRow
          key={backup.id}
          source={source}
          backup={backup}
          live={live}
        />
      ))}
    </ul>
  );
}

export const canBackUp = (s: Data) =>
  !s.maintenance && ["running", "stopped"].includes(s.observed);
export function Backups({ server: s }: { server: Data }) {
  const { act, isWorking } = useApp();
  const backups: Data[] | null = Array.isArray(s.backups) ? s.backups : null;
  return (
    <section
      className="hosting-tool hosting-backups"
      aria-label={t("text.backups")}
    >
      {s.kind === "custom" ? (
        <div className="backup-head">
          <p>{backups?.length ? backupCount(backups.length) : ""}</p>
          <button
            className="primary"
            disabled={!canBackUp(s) || isWorking("server_backup", { id: s.id })}
            onClick={() => act("server_backup", { id: s.id })}
          >
            {t("text.back_up_now")}
          </button>
        </div>
      ) : (
        <p>{t("text.use_administration_to_manage_official_backups")}</p>
      )}
      {!backups ? (
        <p className="loading" role="status">
          {t("text.loading")}
        </p>
      ) : !backups.length ? (
        <Empty>{t("text.no_backups_yet")}</Empty>
      ) : s.kind === "custom" ? (
        <BackupRows source={s.id} backups={backups} />
      ) : (
        <ul className="backup-list">
          {backups.map((b) => (
            <li className="backup-row" key={b.id}>
              <div className="backup-main">
                <div className="grow">
                  <strong>{date(b.completed_at ?? b.created_at)}</strong>
                  {backupMeta(b) && <small>{backupMeta(b)}</small>}
                </div>
                {b.state !== "ready" && <Status value={b.state} />}
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
function RetainedBackups({ id }: { id: string }) {
  const [backups, setBackups] = useState<Data[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    setError(null);
    api(`/api/v1/servers/${id}/backups`, { signal: controller.signal })
      .then((body) =>
        setBackups(Array.isArray(body.backups) ? body.backups : []),
      )
      .catch((cause) => {
        if (!controller.signal.aborted) setError(cause);
      });
    return () => controller.abort();
  }, [id, attempt]);
  if (error)
    return (
      <p className="error" role="alert">
        {messageError(error)}
        <button onClick={() => setAttempt((value) => value + 1)}>
          {t("text.retry")}
        </button>
      </p>
    );
  if (!backups)
    return (
      <p className="loading" role="status">
        {t("text.loading")}
      </p>
    );
  const ready = backups.filter((b) => b.state === "ready");
  return ready.length ? (
    <BackupRows source={id} backups={ready} live={false} />
  ) : (
    <Empty>{t("text.no_backups_yet")}</Empty>
  );
}
/** Deleted servers keep their backups; each can come back as a new server. */
export function RetainedServers({
  retained,
  opened,
}: {
  retained: Data[];
  opened?: string;
}) {
  const [open, setOpen] = useState<string | null>(opened ?? null);
  useEffect(() => {
    if (opened) setOpen(opened);
  }, [opened]);
  if (!retained.length) return null;
  return (
    <section className="retained" aria-labelledby="retained-title">
      <h2 id="retained-title">{t("hosting.retained_title")}</h2>
      <ul className="retained-list">
        {retained.map((entry) => (
          <li key={entry.id}>
            <details
              open={open === entry.id}
              onToggle={(event) => {
                const shown = (event.target as HTMLDetailsElement).open;
                setOpen((current) =>
                  shown ? entry.id : current === entry.id ? null : current,
                );
              }}
            >
              <summary>
                <strong>{entry.name || t("hosting.retained_unnamed")}</strong>
                <small>
                  {t("hosting.retained_meta", {
                    date: day(entry.deleted_at),
                    backups: backupCount(Number(entry.backups)),
                  })}
                </small>
              </summary>
              {open === entry.id && <RetainedBackups id={entry.id} />}
            </details>
          </li>
        ))}
      </ul>
    </section>
  );
}
