import {
  t,
  message,
  messageError,
  renderSystemMessage,
  type SystemMessage,
} from "./i18n";
export type LocalizedText = string | SystemMessage;
export const localizedText = (value: LocalizedText) =>
  typeof value === "string" ? value : renderSystemMessage(value);
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type FormEvent,
} from "react";
import { api, type Data, states } from "./api";
import { setTheme, useTheme, type Theme } from "./theme";

/** Appearance is stored on this device only. */
export function ThemePicker() {
  const theme = useTheme();
  const choices: [Theme, string][] = [
    ["system", t("text.match_device")],
    ["light", t("text.light")],
    ["dark", t("text.dark")],
  ];
  return (
    <fieldset className="theme-picker">
      <legend>{t("text.appearance")}</legend>
      <div className="tabs" role="radiogroup" aria-label={t("text.appearance")}>
        {choices.map(([value, label]) => (
          <button
            key={value}
            type="button"
            role="radio"
            aria-checked={theme === value}
            aria-pressed={theme === value}
            onClick={() => setTheme(value)}
          >
            {label}
          </button>
        ))}
      </div>
      <small>{t("text.saved_on_this_device_only")}</small>
    </fieldset>
  );
}

export function Icon({ name }: { name: string }) {
  const paths: Record<string, ReactNode> = {
    home: (
      <>
        <path d="m3 10 9-7 9 7v10H3Z" />
        <path d="M9 20v-7h6v7" />
      </>
    ),
    play: (
      <>
        <rect x="3" y="5" width="18" height="14" rx="4" />
        <path d="M6 12h6m-3-3v6m7-4h.01m2 3h.01" />
      </>
    ),
    social: (
      <>
        <circle cx="9" cy="8" r="3" />
        <path d="M3 21v-3a6 6 0 0 1 12 0v3m2-15a3 3 0 0 1 0 6m1 3a5 5 0 0 1 3 5" />
      </>
    ),
    chat: (
      <>
        <path d="M3 4h18v12H8l-5 5Z" />
        <path d="M7 8h10M7 12h6" />
      </>
    ),
    teams: (
      <>
        <path d="M5 22V3m0 1h14l-3 5 3 5H5" />
      </>
    ),
    parties: (
      <>
        <circle cx="12" cy="7" r="3" />
        <circle cx="4" cy="10" r="2" />
        <circle cx="20" cy="10" r="2" />
        <path d="M7 21v-4a5 5 0 0 1 10 0v4M1 21v-4a3 3 0 0 1 4-3m18 7v-4a3 3 0 0 0-4-3" />
      </>
    ),
    life: (
      <>
        <path d="m12 2 9 5v10l-9 5-9-5V7Zm0 10 9-5M12 12 3 7m9 5v10" />
      </>
    ),
    market: (
      <>
        <path d="M3 8h18l-2 13H5ZM8 8V6a4 4 0 0 1 8 0v2" />
      </>
    ),
    adventure: (
      <>
        <circle cx="12" cy="12" r="9" />
        <path d="m15 9-2 4-4 2 2-4Z" />
      </>
    ),
    servers: (
      <>
        <rect x="3" y="3" width="18" height="7" rx="2" />
        <rect x="3" y="14" width="18" height="7" rx="2" />
        <path d="M7 6.5h.01M7 17.5h.01m5-11h5m-5 11h5" />
      </>
    ),
    settings: (
      <>
        <path d="M4 6h16M4 12h16M4 18h16" />
        <circle cx="8" cy="6" r="2" />
        <circle cx="16" cy="12" r="2" />
        <circle cx="10" cy="18" r="2" />
      </>
    ),
    admin: (
      <>
        <path d="m12 2 8 4v6c0 5-8 10-8 10S4 17 4 12V6Zm-4 10 3 3 5-6" />
      </>
    ),
    arrow: <path d="M4 12h16m-6-6 6 6-6 6" />,
    menu: <path d="M3 6h18M3 12h18M3 18h18" />,
    close: <path d="m6 6 12 12M6 18 18 6" />,
    voice: (
      <>
        <rect x="9" y="2" width="6" height="13" rx="3" />
        <path d="M5 10v2a7 7 0 0 0 14 0v-2M12 19v3m-4 0h8" />
      </>
    ),
    plus: <path d="M12 4v16M4 12h16" />,
  };
  return (
    <svg
      viewBox="0 0 24 24"
      width="20"
      height="20"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {paths[name] ?? paths.play}
    </svg>
  );
}
export function Status({ value, label }: { value: string; label?: string }) {
  value = value ?? "unknown";
  return (
    <span className={`status status-${value}`}>
      {label ?? t(states[value] ?? value)}
    </span>
  );
}
/** An address people type into Minecraft, with one obvious way to copy it.
 * The button confirms in place; when the clipboard is unavailable the address
 * is selected so it can still be copied by hand. */
export function CopyAddress({
  value,
  label = t("text.copy"),
  size = "normal",
  primary = false,
  onCopied,
}: {
  value: string;
  label?: string;
  size?: "normal" | "large";
  primary?: boolean;
  onCopied?: () => void;
}) {
  const [copied, setCopied] = useState(false);
  const code = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2500);
    return () => clearTimeout(timer);
  }, [copied]);
  const copy = () => {
    const done = () => {
      setCopied(true);
      onCopied?.();
    };
    const select = () => {
      const selection = window.getSelection();
      if (!selection || !code.current) return;
      selection.removeAllRanges();
      const range = document.createRange();
      range.selectNodeContents(code.current);
      selection.addRange(range);
    };
    try {
      navigator.clipboard.writeText(value).then(done, select);
    } catch {
      select();
    }
  };
  return (
    <span className={`copy-address ${size === "large" ? "large" : ""}`}>
      <code ref={code}>{value}</code>
      <button
        type="button"
        className={primary ? "primary" : undefined}
        onClick={copy}
      >
        <span aria-live="polite">{copied ? t("join.copied") : label}</span>
      </button>
    </span>
  );
}
/** Beside a heading that shows the stored name of the old server. */
export function SupersededTag() {
  return <span className="tag superseded">{t("server.superseded_tag")}</span>;
}
/** "Needs mods" always travels with its plain-language meaning. */
export function ModsTag() {
  return (
    <span className="tag mods" title={t("join.mods_help")}>
      {t("text.mods_required")}
      <span className="sr-only">. {t("join.mods_help")}</span>
    </span>
  );
}
export function Empty({ children }: { children: ReactNode }) {
  return <div className="empty">{children}</div>;
}
/** `quiet` keeps the heading for assistive technology when the selected tab
 * directly above already shows the same words. */
export function Card({
  title,
  children,
  action,
  quiet = false,
}: {
  title: string;
  children: ReactNode;
  action?: ReactNode;
  quiet?: boolean;
}) {
  return (
    <section className="card">
      {quiet && !action ? (
        <h2 className="sr-only">{title}</h2>
      ) : (
        <div className="card-head">
          <h2>{title}</h2>
          {action}
        </div>
      )}
      {children}
    </section>
  );
}
export function Modal({
  title,
  children,
  onClose,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-labelledby={id}
      onCancel={onClose}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-head">
        <h2 id={id}>{title}</h2>
        <button
          className="icon-button"
          onClick={onClose}
          aria-label={t("text.close")}
        >
          <Icon name="close" />
        </button>
      </div>
      {children}
    </dialog>
  );
}
export type Field = {
  name: string;
  label: LocalizedText;
  type?: "text" | "number" | "checkbox" | "textarea" | "select" | "player";
  options?: { value: string; label: LocalizedText }[];
  value?: string | number | boolean;
  min?: number;
  step?: number;
  max?: number;
  required?: boolean;
  hint?: LocalizedText;
};
export function PlayerPicker({
  name,
  label,
  required = true,
}: {
  name: string;
  label: string;
  required?: boolean;
}) {
  const inputId = useId(),
    listId = useId();
  const resultList = useRef<HTMLDivElement>(null);
  const searchInput = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Data[]>([]);
  const [chosen, setChosen] = useState<Data | null>(null);
  const [active, setActive] = useState(0);
  const [error, setError] = useState<unknown>(null);
  const choose = (player: Data) => {
    searchInput.current?.setCustomValidity("");
    setChosen(player);
    setQuery(player.name);
    setResults([]);
    setError(null);
  };
  useEffect(() => {
    let alive = true;
    const controller = new AbortController();
    const timer = setTimeout(
      () => {
        if (!chosen)
          api(`/api/v1/players?q=${encodeURIComponent(query)}`, {
            signal: controller.signal,
          })
            .then((value) => {
              if (alive) {
                setResults(value.players);
                setActive(0);
              }
            })
            .catch((reason) => {
              if (alive && !controller.signal.aborted) {
                setResults([]);
                setError(reason);
              }
            });
        else setResults([]);
      },
      query.trim() ? 250 : 0,
    );
    return () => {
      alive = false;
      clearTimeout(timer);
      controller.abort();
    };
  }, [query, chosen]);
  useEffect(() => {
    const list = resultList.current;
    const option = list?.children.item(active) as HTMLElement | null;
    if (!list || !option || chosen) return;
    // Scroll only the bounded choices, not the page/dialog or the focused
    // search input. aria-activedescendant must identify a visible choice.
    const outer = list.getBoundingClientRect();
    const inner = option.getBoundingClientRect();
    if (inner.top < outer.top) list.scrollTop += inner.top - outer.top;
    else if (inner.bottom > outer.bottom)
      list.scrollTop += inner.bottom - outer.bottom;
  }, [active, results, chosen]);
  return (
    <div className="field player-picker">
      <label htmlFor={inputId}>{label}</label>
      <input type="hidden" name={name} value={chosen?.id ?? ""} />
      {chosen ? (
        <small>
          {t("text.selected")} {chosen.name}
        </small>
      ) : (
        <div
          className="search-results"
          ref={resultList}
          role="listbox"
          id={listId}
          aria-label={label}
        >
          {results.map((player, index) => (
            <button
              type="button"
              role="option"
              aria-selected={index === active}
              tabIndex={-1}
              id={listId + "-" + index}
              key={player.id}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => choose(player)}
            >
              {player.name}
              <small>
                {player.rank_message
                  ? renderSystemMessage(player.rank_message)
                  : player.rank}
              </small>
            </button>
          ))}
        </div>
      )}
      <input
        id={inputId}
        ref={searchInput}
        aria-label={label}
        role="combobox"
        aria-expanded={!!results.length && !chosen}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={
          results.length && !chosen ? listId + "-" + active : undefined
        }
        value={query}
        required={required}
        placeholder={t("text.search_player_names")}
        autoComplete="off"
        onChange={(event) => {
          event.currentTarget.setCustomValidity("");
          setQuery(event.target.value);
          setResults([]);
          setChosen(null);
          setError(null);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" && results.length) {
            setActive((value) => (value + 1) % results.length);
            event.preventDefault();
          }
          if (event.key === "ArrowUp" && results.length) {
            setActive((value) => (value + results.length - 1) % results.length);
            event.preventDefault();
          }
          if (event.key === "Enter" && results.length && !chosen) {
            choose(results[active]);
            event.preventDefault();
          }
          if (event.key === "Escape" && results.length) {
            setResults([]);
            event.preventDefault();
            event.stopPropagation();
          }
        }}
        onInvalid={(event) =>
          event.currentTarget.setCustomValidity(t("text.choose_a_player"))
        }
      />
      {!!error && <small role="alert">{messageError(error)}</small>}
    </div>
  );
}

export function ActionForm({
  fields,
  onSubmit,
  submit = message("text.save"),
  children,
}: {
  fields: Field[];
  onSubmit: (data: Data) => Promise<unknown>;
  submit?: LocalizedText;
  children?: ReactNode;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  async function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const values = new FormData(event.currentTarget);
    const data: Data = {};
    for (const field of fields) {
      const raw = values.get(field.name);
      if (field.type === "checkbox") data[field.name] = raw === "on";
      else if (field.type === "number") data[field.name] = Number(raw);
      else data[field.name] = String(raw ?? "");
      if (
        field.required !== false &&
        field.type === "player" &&
        !data[field.name]
      ) {
        setError(message("text.choose_a_player_from_the_search_results"));
        return;
      }
    }
    setBusy(true);
    setError("");
    try {
      await onSubmit(data);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  }
  return (
    <form onSubmit={send} className="action-form">
      <fieldset disabled={busy}>
        {fields.map((field) =>
          field.type === "player" ? (
            <PlayerPicker
              key={field.name}
              name={field.name}
              label={localizedText(field.label)}
              required={field.required}
            />
          ) : (
            <label
              className={`field ${field.type === "checkbox" ? "check-field" : ""}`}
              key={field.name}
            >
              {field.type !== "checkbox" && localizedText(field.label)}
              {field.type === "select" ? (
                <select
                  aria-label={localizedText(field.label)}
                  name={field.name}
                  defaultValue={String(
                    field.value ?? field.options?.[0]?.value ?? "",
                  )}
                  required={field.required !== false}
                >
                  {field.options?.map((o) => (
                    <option key={o.value} value={o.value}>
                      {localizedText(o.label)}
                    </option>
                  ))}
                </select>
              ) : field.type === "textarea" ? (
                <textarea
                  aria-label={localizedText(field.label)}
                  name={field.name}
                  defaultValue={String(field.value ?? "")}
                  required={field.required !== false}
                  maxLength={field.max ?? 4000}
                />
              ) : (
                <input
                  aria-label={localizedText(field.label)}
                  name={field.name}
                  type={field.type ?? "text"}
                  defaultValue={
                    field.type === "checkbox"
                      ? undefined
                      : String(field.value ?? "")
                  }
                  defaultChecked={
                    field.type === "checkbox" ? Boolean(field.value) : undefined
                  }
                  min={field.min}
                  step={field.step}
                  max={field.max}
                  maxLength={
                    field.type === "number" ? undefined : (field.max ?? 128)
                  }
                  required={
                    field.type !== "checkbox" && field.required !== false
                  }
                />
              )}{" "}
              {field.type === "checkbox" && localizedText(field.label)}
              {field.hint && <small>{localizedText(field.hint)}</small>}
            </label>
          ),
        )}
        {children}
        {!!error && (
          <p role="alert" className="error">
            {messageError(error)}
          </p>
        )}
        <button type="submit" className="primary">
          {busy ? t("text.working") : localizedText(submit)}
        </button>
      </fieldset>
    </form>
  );
}
