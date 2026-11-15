import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, ApiError, type Data } from "./api";
import { useApp } from "./App";
import { t, messageError } from "./i18n";
import { CopyAddress, Status } from "./ui";
import { runtimeLabel } from "./serverProfile";
import { Overrides } from "./serverSettings";

const GIB = 1073741824;
const activeStates = ["queued", "leased", "waiting"];

/** Remaining time from the progress this page has itself watched; a restart
 * or a stalled transfer simply shows no estimate. */
function useRemaining(done: number, total: number) {
  const first = useRef<{ at: number; done: number } | null>(null);
  if (!first.current || done < first.current.done)
    first.current = { at: Date.now(), done };
  const elapsed = (Date.now() - first.current.at) / 1000;
  const moved = done - first.current.done;
  if (elapsed < 10 || moved <= 0 || done >= total) return null;
  return Math.max(1, Math.round((total - done) / (moved / elapsed) / 60));
}

export function ImportProgress({ progress }: { progress?: Data }) {
  const known = !!progress && typeof progress.bytes_total === "number";
  const total = known ? Math.max(0, progress.bytes_total) : 0;
  const done = Math.max(0, Math.min(total, Number(progress?.bytes_done) || 0));
  const minutes = useRemaining(done, total);
  if (!known) return null;
  const percent = total ? Math.floor((done / total) * 100) : 0;
  return (
    <div className="import-progress" role="status">
      <p className="import-percent">
        {t("hosting.import_percent", { percent })}
      </p>
      <progress aria-label={t("text.progress")} max={total || 1} value={done} />
      <p>
        {t("hosting.import_transfer", {
          done: (done / GIB).toFixed(2),
          total: (total / GIB).toFixed(2),
          phase: t(
            progress.phase === "committing"
              ? "hosting.import_committing"
              : "hosting.import_receiving",
          ),
        })}
        {minutes != null &&
          " · " +
            (minutes >= 60
              ? t("hosting.import_eta_hours", {
                  hours: Math.floor(minutes / 60),
                  minutes: minutes % 60,
                })
              : t("hosting.import_eta", { minutes }))}
      </p>
    </div>
  );
}

function Check({ met, children }: { met: boolean; children: string }) {
  return (
    <li className={met ? "check met" : "check"}>
      <span aria-hidden="true">{met ? "✓" : "○"}</span>
      <span>
        {children}
        <span className="sr-only">
          {" — "}
          {t(met ? "hosting.check_met" : "hosting.check_unmet")}
        </span>
      </span>
    </li>
  );
}

const identitySources: Record<string, string> = {
  "ops.json": "hosting.import_source_ops",
  "whitelist.json": "hosting.import_source_whitelist",
  "banned-players.json": "hosting.import_source_banned",
};

export function BulkImport({ server }: { server: Data }) {
  const { me, send, showJob } = useApp();
  const [report, setReport] = useState<Data | null>(null);
  const [job, setJob] = useState<Data | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [readError, setReadError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const [revision, setRevision] = useState(0);
  const [bundle, setBundle] = useState("");
  const [hash, setHash] = useState("");
  const [runtime, setRuntime] = useState(server.runtime_ref ?? "");
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function load() {
      try {
        const next = await api(`/api/v1/servers/${server.id}/import-report`, {
          signal: controller.signal,
        });
        const nextJob = next.job ?? null;
        if (!controller.signal.aborted) {
          setReport(next);
          setJob(nextJob);
          setReadError(null);
        }
      } catch (cause) {
        if (!controller.signal.aborted) {
          setReadError(cause);
          if (cause instanceof ApiError && [403, 404].includes(cause.status)) {
            setReport(null);
            setJob(null);
          }
        }
      }
      if (!controller.signal.aborted) timer = setTimeout(load, 2500);
    }
    void load();
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [server.id, revision]);
  const administrator = me.account.administrator === true;
  const running = !!job && activeStates.includes(job.state);
  const verified = report?.state === "verified";
  const stopped = server.observed === "stopped" && server.desired === "stopped";
  const idle = !server.maintenance && !server.active_operation;
  const filesClosed = !server.inspection;
  const ready = stopped && idle && filesClosed;
  const canImport = administrator && ready;
  const failed =
    !running &&
    !verified &&
    String(server.operation_status?.kind).replaceAll("_", ".") ===
      "server.import" &&
    server.operation_status?.state === "failed"
      ? server.operation_status
      : null;
  const stage = verified ? 2 : running ? 1 : 0;
  const storage =
    typeof server.storage_mib === "number"
      ? String(Math.round(server.storage_mib / 1024))
      : "—";
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!canImport || busy) return;
    setBusy(true);
    setError(null);
    try {
      await send("server_import", {
        id: server.id,
        bundle,
        manifest_sha256: hash,
        runtime_ref: runtime,
      });
      setRevision((v) => v + 1);
    } catch (cause) {
      setError(cause);
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="hosting-tool hosting-import">
      <ol className="import-stages" aria-label={t("text.progress")}>
        {[
          "hosting.import_stage_prepare",
          "hosting.import_stage_copy",
          "hosting.import_stage_review",
        ].map((label, index) => (
          <li
            key={label}
            className={
              index < stage ? "done" : index === stage ? "current" : undefined
            }
            aria-current={index === stage ? "step" : undefined}
          >
            <span aria-hidden="true">{index < stage ? "✓" : index + 1}</span>
            {t(label)}
          </li>
        ))}
      </ol>
      {!report && !readError && (
        <p className="loading" role="status">
          {t("text.loading")}
        </p>
      )}
      {!!(error || readError) && (
        <p role="alert" className="error">
          {messageError(error || readError)}
        </p>
      )}
      {running && job && (
        <div className="hosting-operation import-running">
          <ImportProgress progress={job.progress} />
          {job.state !== "leased" && <Status value={job.state} />}
          <p>{t("hosting.import_background")}</p>
          {job.can_inspect && (
            <div className="actions">
              <button onClick={() => showJob(job.id, job)}>
                {t("text.view_details")}
              </button>
            </div>
          )}
        </div>
      )}
      {verified && (
        <div className="notice import-verified" role="status">
          <p>{t("hosting.import_verified")}</p>
          <a className="button" href={`#/hosting/servers/${server.id}`}>
            {t("hosting.import_go_overview")}
          </a>
        </div>
      )}
      {failed && (
        <div className="error import-failed" role="alert">
          <span>{t("hosting.import_failed")}</span>
          {failed.can_inspect && (
            <button onClick={() => showJob(failed.id, failed)}>
              {t("text.view_details")}
            </button>
          )}
        </div>
      )}
      {report && !running && !verified && (
        <>
          <h3>{t("hosting.import_ready_title")}</h3>
          <ul className="import-checks">
            <Check met={stopped}>{t("hosting.import_check_stopped")}</Check>
            <Check met={idle}>{t("hosting.import_check_idle")}</Check>
            <Check met={filesClosed}>{t("hosting.import_check_files")}</Check>
            <li className="check fact">
              <span aria-hidden="true">·</span>
              <span>{t("hosting.import_check_space", { storage })}</span>
            </li>
          </ul>
        </>
      )}
      {!administrator && report && !running && !verified && (
        <>
          <h3>{t("hosting.import_admin_needed")}</h3>
          <p>{t("hosting.import_admin")}</p>
          <dl className="details-list import-reference">
            <div>
              <dt>{t("hosting.server_id")}</dt>
              <dd>
                <CopyAddress value={server.id} />
              </dd>
            </div>
            <div>
              <dt>{t("hosting.import_runtime")}</dt>
              <dd>
                {runtime ? <CopyAddress value={runtime} /> : "—"}
                <small>
                  {runtimeLabel(
                    server.listing?.loader ?? server.software,
                    server.version,
                    server.listing?.loader_version,
                  )}
                </small>
              </dd>
            </div>
          </dl>
        </>
      )}
      {administrator && !running && !verified && (
        <form className="import-form" onSubmit={(event) => void submit(event)}>
          <h3>{t("hosting.import_admin_title")}</h3>
          <p>{t("hosting.import_prepare_command")}</p>
          <pre className="output import-command">{`python3 ops/import_server.py /READ_ONLY_SNAPSHOT/SERVER /PRIVATE/BUNDLE_UUID --storage-mib ${server.storage_mib} --runtime-ref '${runtime}'`}</pre>
          {!server.runtime_ref && (
            <label className="field">
              {t("hosting.import_runtime")}
              <input
                required
                maxLength={240}
                value={runtime}
                onChange={(event) => setRuntime(event.target.value)}
              />
            </label>
          )}
          <label className="field">
            {t("hosting.import_bundle")}
            <input
              required
              className="mono"
              autoComplete="off"
              spellCheck={false}
              pattern="[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}"
              value={bundle}
              onChange={(event) => setBundle(event.target.value)}
            />
            <small>{t("hosting.import_bundle_hint")}</small>
          </label>
          <label className="field">
            {t("hosting.import_hash")}
            <input
              required
              className="mono"
              autoComplete="off"
              spellCheck={false}
              pattern="[0-9a-f]{64}"
              value={hash}
              onChange={(event) => setHash(event.target.value)}
            />
            <small>{t("hosting.import_hash_hint")}</small>
          </label>
          {!ready && (
            <p className="notice" id="import-blocked">
              {t("hosting.import_blocked")}
            </p>
          )}
          <button
            className="primary"
            disabled={busy || !canImport}
            aria-describedby={!ready ? "import-blocked" : undefined}
          >
            {busy ? t("text.working") : t("hosting.import_submit")}
          </button>
        </form>
      )}
      {!!report?.identities?.length && (
        <details className="import-identities" open={verified || undefined}>
          <summary>
            {t("hosting.import_identities")} ({report.identities.length})
          </summary>
          <ul>
            {report.identities.map((identity: Data) => (
              <li key={`${identity.source}/${identity.native_uuid}`}>
                <strong>{identity.display_name}</strong>
                <span className="tag">
                  {identitySources[identity.source]
                    ? t(identitySources[identity.source])
                    : identity.source}
                </span>
                <small>
                  {t(
                    identity.status === "mapped"
                      ? "hosting.import_identity_mapped"
                      : "hosting.import_identity_pending",
                  )}
                </small>
              </li>
            ))}
          </ul>
        </details>
      )}
      {!!report?.verification?.overrides?.length && (
        <details className="import-identities import-overrides">
          <summary>
            {t("hosting.override_title")} (
            {report.verification.overrides.length})
          </summary>
          <Overrides overrides={report.verification.overrides} />
        </details>
      )}
    </section>
  );
}
