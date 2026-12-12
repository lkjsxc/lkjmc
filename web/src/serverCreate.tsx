import { useState, type FormEvent } from "react";
import { useApp } from "./App";
import { money, type Data } from "./api";
import { t, messageError } from "./i18n";
import { creationReason, HostingAllowance } from "./pages";
import {
  family,
  loaderName,
  runtimeLabel,
  softwareHelp,
} from "./serverProfile";
import {
  builds,
  choose,
  initial,
  presetKey,
  startingDefaults,
  startingDocument,
  versions,
  worldTypes,
  type Preset,
  type StartingSettings,
} from "./runtimePicker";

const CUSTOM = "custom";
const presetLabel = (preset: Preset) =>
  runtimeLabel(preset.software, preset.version, preset.loader_version);
const buildLabel = (preset: Preset) =>
  t(
    family(preset.software) === "modded"
      ? "hosting.loader_version"
      : "hosting.build",
    {
      version: preset.loader_version ?? "",
    },
  );
const worldTypeLabels: Record<(typeof worldTypes)[number], string> = {
  "minecraft:normal": "hosting.world_type_normal",
  "minecraft:flat": "hosting.world_type_flat",
  "minecraft:large_biomes": "hosting.world_type_large_biomes",
  "minecraft:amplified": "hosting.world_type_amplified",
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
const choices = (values: string[]) =>
  values.map((value) => (
    <option key={value} value={value}>
      {t(choiceLabels[value])}
    </option>
  ));

/** What one software choice means for the people who will join. */
function softwareNote(preset: Preset) {
  return [
    softwareHelp(preset.software),
    ["fabric", "quilt"].includes(preset.software)
      ? preset.listing?.requires_client_mods === true
        ? t("hosting.import_pack")
        : t("hosting.import_server_side")
      : null,
  ]
    .filter(Boolean)
    .join(" ");
}

export function CreateServer({ data }: { data: Data }) {
  const { send, go } = useApp();
  const hosting: Data | undefined = data.hosting;
  const limits = hosting?.limits ?? {};
  const presets: Preset[] = data.presets ?? [];
  const catalogue = versions(presets);
  const [key, setKey] = useState(() => {
    const first = initial(presets);
    return first ? presetKey(first) : CUSTOM;
  });
  const selected = presets.find((p) => presetKey(p) === key);
  const custom = !selected;
  const [importExisting, setImportExisting] = useState(false);
  const [starting, setStarting] = useState<StartingSettings>(startingDefaults);
  const minima = (choice?: Preset) => ({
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
  const { memory: minimumMemory, cpu: minimumCPU } = minima(selected);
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
  const set = <K extends keyof StartingSettings>(
    field: K,
    value: StartingSettings[K],
  ) => setStarting((old) => ({ ...old, [field]: value }));
  /** Switching raises the resource draft to the new minimum; it never lowers it. */
  const select = (next?: Preset) => {
    setKey(next ? presetKey(next) : CUSTOM);
    const minimum = minima(next);
    setDraft((old) => ({
      ...old,
      memory: String(Math.max(Number(old.memory), minimum.memory)),
      cpu: String(Math.max(Number(old.cpu), minimum.cpu)),
    }));
  };
  const software = selected
    ? (catalogue.find((v) => v.version === selected.version)?.software ?? [])
    : [];
  const buildChoices = selected
    ? builds(presets, selected.version, selected.software)
    : [];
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
        software: selected ? selected.software : CUSTOM,
        version: selected ? selected.version : draft.version,
        loader_version: selected ? (selected.loader_version ?? null) : null,
        memory_mib: Number(draft.memory) * 1024,
        cpu_millis: Number(draft.cpu) * 1000,
        storage_mib: Number(draft.storage) * 1024,
        visibility: draft.visibility,
        // An imported server brings its own settings; the import replaces them.
        ...(importExisting ? {} : { settings: startingDocument(starting) }),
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
            <fieldset className="version-picker">
              <legend>{t("hosting.minecraft_version")}</legend>
              <div className="version-list">
                {catalogue.map((choice) => (
                  <label className="version-row" key={choice.version}>
                    <input
                      type="radio"
                      name="minecraft-version"
                      value={choice.version}
                      checked={selected?.version === choice.version}
                      onChange={() =>
                        select(
                          choose(presets, choice.version, selected?.software),
                        )
                      }
                    />
                    <span className="version-name">{choice.version}</span>
                    <small>{choice.software.map(loaderName).join(" · ")}</small>
                  </label>
                ))}
                <label className="version-row">
                  <input
                    type="radio"
                    name="minecraft-version"
                    value={CUSTOM}
                    checked={custom}
                    onChange={() => select(undefined)}
                  />
                  <span className="version-name">
                    {t("hosting.other_version")}
                  </span>
                  <small>{t("text.custom_jar")}</small>
                </label>
              </div>
            </fieldset>
          </section>
          <section className="hosting-form-section">
            {selected ? (
              <fieldset>
                <legend>
                  {t("hosting.software_for", { version: selected.version })}
                </legend>
                <div className="choice-list">
                  {software.map((name) => {
                    const newest = builds(presets, selected.version, name)[0];
                    return (
                      <label className="check-field" key={name}>
                        <input
                          type="radio"
                          name="server-software"
                          value={name}
                          checked={selected.software === name}
                          onChange={() => select(newest)}
                        />
                        <span>
                          {loaderName(name)}
                          <small>{softwareNote(newest)}</small>
                        </span>
                      </label>
                    );
                  })}
                </div>
                {buildChoices.length > 1 ? (
                  <label className="field build-field">
                    {family(selected.software) === "modded"
                      ? t("hosting.loader_version_label")
                      : t("hosting.build_label")}
                    <select
                      name="build"
                      value={key}
                      onChange={(event) =>
                        select(
                          presets.find(
                            (p) => presetKey(p) === event.target.value,
                          ),
                        )
                      }
                    >
                      {buildChoices.map((choice, index) => (
                        <option
                          key={presetKey(choice)}
                          value={presetKey(choice)}
                        >
                          {index === 0
                            ? t("hosting.newest_build", {
                                build: buildLabel(choice),
                              })
                            : buildLabel(choice)}
                        </option>
                      ))}
                    </select>
                  </label>
                ) : (
                  selected.loader_version && (
                    <p className="field-help build-note">
                      {buildLabel(selected)}
                    </p>
                  )
                )}
              </fieldset>
            ) : (
              <>
                <h2>{t("text.custom_jar")}</h2>
                <p className="field-help">
                  {t(
                    "text.create_an_isolated_server_and_upload_your_own_jar_afterward",
                  )}
                </p>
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
              </>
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
            {importExisting ? (
              <p className="notice import-storage-hint" role="status">
                {t("hosting.import_storage_hint")}
              </p>
            ) : (
              /* Starting settings exist only for a world Minecraft has yet to
                 generate; an imported server keeps the settings it brings. */
              <fieldset className="starting-settings">
                <legend>{t("hosting.starting_settings")}</legend>
                <p className="field-help">
                  {t("hosting.starting_settings_note")}
                </p>
                <div className="starting-grid">
                  <label className="field">
                    {t("hosting.world_seed")}
                    <input
                      name="level-seed"
                      maxLength={64}
                      value={starting.seed}
                      placeholder={t("hosting.world_seed_random")}
                      onChange={(event) => set("seed", event.target.value)}
                    />
                  </label>
                  <label className="field">
                    {t("hosting.world_type")}
                    <select
                      name="level-type"
                      value={starting.worldType}
                      onChange={(event) =>
                        set(
                          "worldType",
                          event.target.value as StartingSettings["worldType"],
                        )
                      }
                    >
                      {worldTypes.map((value) => (
                        <option key={value} value={value}>
                          {t(worldTypeLabels[value])}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="field">
                    {t("hosting.property_gamemode")}
                    <select
                      name="gamemode"
                      value={starting.gamemode}
                      onChange={(event) => set("gamemode", event.target.value)}
                    >
                      {choices([
                        "survival",
                        "creative",
                        "adventure",
                        "spectator",
                      ])}
                    </select>
                  </label>
                  <label className="field">
                    {t("hosting.property_difficulty")}
                    <select
                      name="difficulty"
                      value={starting.difficulty}
                      onChange={(event) =>
                        set("difficulty", event.target.value)
                      }
                    >
                      {choices(["peaceful", "easy", "normal", "hard"])}
                    </select>
                  </label>
                  <label className="field">
                    {t("hosting.property_max_players")}
                    <input
                      required
                      type="number"
                      name="max-players"
                      min={1}
                      max={1000}
                      value={starting.maxPlayers}
                      onChange={(event) =>
                        set("maxPlayers", event.target.value)
                      }
                    />
                  </label>
                  <label className="field">
                    {t("hosting.property_view_distance")}
                    <input
                      required
                      type="number"
                      name="view-distance"
                      min={2}
                      max={32}
                      value={starting.viewDistance}
                      onChange={(event) =>
                        set("viewDistance", event.target.value)
                      }
                    />
                  </label>
                  <label className="field">
                    {t("hosting.property_simulation_distance")}
                    <input
                      required
                      type="number"
                      name="simulation-distance"
                      min={2}
                      max={32}
                      value={starting.simulationDistance}
                      onChange={(event) =>
                        set("simulationDistance", event.target.value)
                      }
                    />
                  </label>
                </div>
                <div className="starting-flags">
                  <label className="check-field">
                    <input
                      type="checkbox"
                      name="pvp"
                      checked={starting.pvp}
                      onChange={(event) => set("pvp", event.target.checked)}
                    />
                    <span>{t("hosting.property_pvp")}</span>
                  </label>
                  <label className="check-field">
                    <input
                      type="checkbox"
                      name="hardcore"
                      checked={starting.hardcore}
                      onChange={(event) =>
                        set("hardcore", event.target.checked)
                      }
                    />
                    <span>{t("hosting.property_hardcore")}</span>
                  </label>
                </div>
              </fieldset>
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
              <dd>
                {selected
                  ? presetLabel(selected)
                  : [t("text.custom_jar"), draft.version.trim()]
                      .filter(Boolean)
                      .join(" · ")}
              </dd>
            </div>
            <div>
              <dt>{t("text.world")}</dt>
              <dd>
                {importExisting
                  ? t("text.import_an_existing_world")
                  : [
                      t(choiceLabels[starting.gamemode]),
                      t(choiceLabels[starting.difficulty]),
                      starting.hardcore ? t("hosting.property_hardcore") : null,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
              </dd>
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
