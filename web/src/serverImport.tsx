import { useEffect, useState, type FormEvent } from "react";
import { api, ApiError, type Data } from "./api";
import { useApp } from "./App";
import { t, messageError } from "./i18n";
import { Status } from "./ui";
import { JoinDetails } from "./playerViews";

export function ImportProgress({ progress }: { progress?: Data }) {
  if (!progress || typeof progress.bytes_total !== "number") return null;
  const total = Math.max(0, progress.bytes_total);
  const done = Math.max(0, Math.min(total, Number(progress.bytes_done) || 0));
  return (
    <div role="status">
      <p>
        {t("hosting.import_transfer", {
          done: (done / 1073741824).toFixed(2),
          total: (total / 1073741824).toFixed(2),
          phase: t(
            progress.phase === "committing"
              ? "hosting.import_committing"
              : "hosting.import_receiving",
          ),
        })}
      </p>
      <progress aria-label={t("text.progress")} max={total || 1} value={done} />
    </div>
  );
}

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
  const canImport =
    me.account.administrator &&
    server.observed === "stopped" &&
    server.desired === "stopped" &&
    !server.maintenance &&
    !server.inspection &&
    !server.active_operation;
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
    <section className="hosting-tool hosting-settings">
      <h2>{t("hosting.import_title")}</h2>
      <p>{t("hosting.import_transport")}</p>
      {job && (
        <div className="hosting-operation">
          <Status value={job.state} />
          <ImportProgress progress={job.progress} />
          {job.can_inspect && (
            <button onClick={() => showJob(job.id, job)}>
              {t("text.view_details")}
            </button>
          )}
        </div>
      )}

      <p>{t("hosting.import_stopped")}</p>
      <JoinDetails world={server} />
      <dl className="compact-details">
        <div>
          <dt>{t("hosting.import_runtime")}</dt>
          <dd>
            {server.software} {server.version} ·{" "}
            {server.listing?.loader_version ?? "—"}
          </dd>
        </div>
      </dl>
      {me.account.administrator ? (
        <details open={!report?.job_id}>
          <summary>{t("hosting.import_bundle")}</summary>
          <form onSubmit={(event) => void submit(event)}>
            <p>{t("hosting.import_prepare_command")}</p>
            <pre
              style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}
            >{`python3 ops/import_server.py /READ_ONLY_SNAPSHOT/SERVER /PRIVATE/BUNDLE_UUID --storage-mib ${server.storage_mib} --runtime-ref '${runtime}'`}</pre>
            <label className="field">
              {t("hosting.import_runtime")}
              <input
                required
                maxLength={240}
                value={runtime}
                readOnly={!!server.runtime_ref}
                onChange={(event) => setRuntime(event.target.value)}
              />
            </label>
            <label className="field">
              {t("hosting.import_bundle")}
              <input
                required
                pattern="[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}"
                value={bundle}
                onChange={(event) => setBundle(event.target.value)}
              />
            </label>
            <label className="field">
              {t("hosting.import_hash")}
              <input
                required
                pattern="[0-9a-f]{64}"
                value={hash}
                onChange={(event) => setHash(event.target.value)}
              />
            </label>
            <button className="primary" disabled={busy || !canImport}>
              {t("hosting.import_submit")}
            </button>
          </form>
        </details>
      ) : (
        <p className="notice">{t("hosting.import_admin")}</p>
      )}
      {!!(error || readError) && (
        <p role="alert" className="error">
          {messageError(error || readError)}
        </p>
      )}
      {report?.state === "verified" ? (
        <p className="notice">{t("hosting.import_verified")}</p>
      ) : report && !report.job_id ? (
        <p>{t("hosting.import_none")}</p>
      ) : null}
      {!!report?.identities?.length && (
        <details>
          <summary>{t("hosting.import_identities")}</summary>
          <ul>
            {report.identities.map((identity: Data) => (
              <li key={`${identity.source}/${identity.native_uuid}`}>
                {identity.display_name} · {identity.source} · {identity.status}
              </li>
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}
