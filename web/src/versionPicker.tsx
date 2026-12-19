import { useState, type ReactNode } from "react";
import { t } from "./i18n";
import { family, loaderName, softwareHelp } from "./serverProfile";
import {
  builds,
  channel,
  filterVersions,
  newestFor,
  presetKey,
  softwareFamilies,
  versions,
  choose,
  type Channel,
  type Preset,
} from "./runtimePicker";

const channelLabels: Record<Exclude<Channel, "release">, string> = {
  snapshot: "hosting.channel_snapshot",
  pre_release: "hosting.channel_pre_release",
};

const buildLabel = (preset: Preset) =>
  preset.loader_version
    ? t(
        family(preset.software) === "modded"
          ? "hosting.loader_version"
          : "hosting.build",
        { version: preset.loader_version },
      )
    : t("hosting.build_pinned");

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

const description = (preset: Preset) => {
  const capabilities = preset.capabilities as
    | { description?: unknown }
    | undefined;
  const value = capabilities?.description ?? preset.description;
  return typeof value === "string" && value.trim() ? value.trim() : null;
};

/** Launcher-style choice over the configured runtime rows: a searchable,
 * filterable Minecraft version list beside the software and build offered for
 * the selected version. Each submitted triple is one configured row. */
export function VersionPicker({
  presets,
  selected,
  custom,
  onSelect,
  customFields,
}: {
  presets: Preset[];
  selected?: Preset;
  custom: boolean;
  onSelect: (next?: Preset) => void;
  customFields: ReactNode;
}) {
  const catalogue = versions(presets);
  const families = softwareFamilies(presets);
  const [query, setQuery] = useState("");
  const [software, setSoftware] = useState("");
  const [previews, setPreviews] = useState(false);
  const visible = filterVersions(
    catalogue,
    { query, software, previews },
    loaderName,
  );
  // The preview toggle reveals rows only when the catalogue has snapshots or
  // pre-releases; with none it would be a control that changes nothing.
  const hasPreviews = catalogue.some((v) => channel(v.version) !== "release");
  /** Filtering by a software also chooses it, as a launcher's loader choice
   * does: keep the selected version when it offers that software. */
  const filterBy = (value: string) => {
    setSoftware(value);
    if (!value || custom) return;
    const offered = catalogue
      .find((v) => v.version === selected?.version)
      ?.software.includes(value);
    onSelect(
      offered && selected
        ? choose(presets, selected.version, value)
        : newestFor(presets, value),
    );
  };
  const clear = () => {
    setQuery("");
    setSoftware("");
    setPreviews(false);
  };
  const offered = selected
    ? (catalogue.find((v) => v.version === selected.version)?.software ?? [])
    : [];
  const buildChoices = selected
    ? builds(presets, selected.version, selected.software)
    : [];
  return (
    <div className="version-picker-frame">
      <div className="version-picker">
        <fieldset className="version-browser">
          <legend>{t("hosting.minecraft_version")}</legend>
          <div className="version-tools">
            <input
              type="search"
              name="version-search"
              aria-label={t("hosting.version_search")}
              placeholder={t("hosting.version_search")}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
            {hasPreviews && (
              <label className="check-field version-previews">
                <input
                  type="checkbox"
                  checked={previews}
                  onChange={(event) => setPreviews(event.target.checked)}
                />
                <span>{t("hosting.show_previews")}</span>
              </label>
            )}
          </div>
          <div
            className="software-filter"
            role="group"
            aria-label={t("hosting.version_filter")}
          >
            {["", ...families].map((value) => (
              <button
                type="button"
                key={value || "all"}
                className="small"
                aria-pressed={software === value}
                onClick={() => filterBy(value)}
              >
                {value ? loaderName(value) : t("hosting.version_filter_all")}
              </button>
            ))}
          </div>
          <p className="version-count" aria-live="polite">
            {t("hosting.version_count", {
              shown: visible.length,
              total: catalogue.length,
            })}
          </p>
          <div className="version-scroll">
            {visible.map((choice) => {
              const kind = channel(choice.version);
              return (
                <label className="version-row" key={choice.version}>
                  <input
                    type="radio"
                    name="minecraft-version"
                    value={choice.version}
                    checked={!custom && selected?.version === choice.version}
                    onChange={() =>
                      onSelect(
                        choose(
                          presets,
                          choice.version,
                          software || selected?.software,
                        ),
                      )
                    }
                  />
                  <span className="version-name">{choice.version}</span>
                  {kind !== "release" && (
                    <span className="tag">{t(channelLabels[kind])}</span>
                  )}
                  <small>{choice.software.map(loaderName).join(" · ")}</small>
                </label>
              );
            })}
            {visible.length === 0 && (
              <div className="version-empty">
                <p>{t("hosting.version_none")}</p>
                <button type="button" className="small" onClick={clear}>
                  {t("hosting.clear_filters")}
                </button>
              </div>
            )}
          </div>
          <label className="version-row version-custom">
            <input
              type="radio"
              name="minecraft-version"
              value="custom"
              checked={custom}
              onChange={() => onSelect(undefined)}
            />
            <span className="version-name">{t("hosting.other_version")}</span>
            <small>{t("text.custom_jar")}</small>
          </label>
        </fieldset>
        <div className="version-detail">
          {selected ? (
            <>
              <fieldset>
                <legend>
                  {t("hosting.software_for", { version: selected.version })}
                </legend>
                <div className="choice-list">
                  {offered.map((name) => {
                    const newest = builds(presets, selected.version, name)[0];
                    return (
                      <label className="check-field" key={name}>
                        <input
                          type="radio"
                          name="server-software"
                          value={name}
                          checked={selected.software === name}
                          onChange={() => onSelect(newest)}
                        />
                        <span>
                          {loaderName(name)}
                          <small>{softwareNote(newest)}</small>
                        </span>
                      </label>
                    );
                  })}
                </div>
              </fieldset>
              <fieldset className="build-list">
                <legend>
                  {family(selected.software) === "modded"
                    ? t("hosting.loader_version_label")
                    : t("hosting.build_label")}
                </legend>
                {buildChoices.map((choice, index) => {
                  const note = description(choice);
                  return (
                    <label className="build-row" key={presetKey(choice)}>
                      <input
                        type="radio"
                        name="build"
                        value={presetKey(choice)}
                        checked={presetKey(choice) === presetKey(selected)}
                        onChange={() => onSelect(choice)}
                      />
                      <span className="build-name">{buildLabel(choice)}</span>
                      {index === 0 && (
                        <span className="tag">{t("hosting.newest_tag")}</span>
                      )}
                      <small>
                        {[
                          typeof choice.java === "number"
                            ? t("hosting.build_java", { java: choice.java })
                            : null,
                          note,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </small>
                    </label>
                  );
                })}
              </fieldset>
            </>
          ) : (
            customFields
          )}
        </div>
      </div>
    </div>
  );
}
