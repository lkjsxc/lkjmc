import { t } from "./i18n";

/** The editable settings document Core stores for a server. Unknown keys and
 * mappings pass through untouched; only what the owner changes is rewritten. */
export type SettingsDoc = {
  properties: Record<string, string>;
  configs: Record<string, unknown>;
  jvm_args: string[] | null;
};
export type Snapshot = {
  doc: SettingsDoc | null;
  revision: number;
  applied: number;
};
export type Overlap = {
  id: string;
  label: string;
  theirs: string;
  mine: string;
  target:
    | { kind: "property"; key: string; value: string | undefined }
    | { kind: "jvm"; value: string[] | null }
    | { kind: "config"; file: string; path: string[]; value: unknown };
};

/** Network, RCON and sign-in keys stay with the host and are never editable. */
export const managedProperties = new Set([
  "server-ip",
  "server-port",
  "query.port",
  "enable-query",
  "enable-rcon",
  "rcon.port",
  "rcon.password",
  "management-server-enabled",
  "management-server-secret",
  "management-server-port",
  "management-server-host",
  "management-server-tls-enabled",
  "online-mode",
  "prevent-proxy-connections",
  "enforce-secure-profile",
  "accepts-transfers",
]);

export type PropertyKind =
  | { type: "text" }
  | { type: "flag" }
  | { type: "choice"; options: string[] }
  | { type: "number"; min?: number; max?: number };
const flag: PropertyKind = { type: "flag" };
const known: Record<string, PropertyKind> = {
  difficulty: {
    type: "choice",
    options: ["peaceful", "easy", "normal", "hard"],
  },
  gamemode: {
    type: "choice",
    options: ["survival", "creative", "adventure", "spectator"],
  },
  "max-players": { type: "number", min: 1, max: 1000 },
  "view-distance": { type: "number", min: 2, max: 32 },
  "simulation-distance": { type: "number", min: 2, max: 32 },
  "spawn-protection": { type: "number", min: 0, max: 100000 },
  "max-world-size": { type: "number", min: 1, max: 29999984 },
  pvp: flag,
  hardcore: flag,
  "white-list": flag,
  "enforce-whitelist": flag,
  "allow-flight": flag,
  "allow-nether": flag,
  "force-gamemode": flag,
  "generate-structures": flag,
  "spawn-monsters": flag,
};
/** Free text even when the value happens to look like a number. */
const textual = /seed|name|motd|pack|sha1|prompt|password|secret|id$/;
/** The settings most owners change, in the order they are shown. */
export const commonProperties = [
  "motd",
  "difficulty",
  "gamemode",
  "max-players",
  "pvp",
  "hardcore",
  "white-list",
  "view-distance",
  "simulation-distance",
  "spawn-protection",
];
/** Typed by what Minecraft accepts; other keys by the value they hold now. */
export function propertyKind(key: string, value = ""): PropertyKind {
  if (known[key]) return known[key];
  if (value === "true" || value === "false") return flag;
  if (/^-?\d{1,9}$/.test(value) && !textual.test(key))
    return { type: "number" };
  return { type: "text" };
}

export const clone = <T>(value: T): T =>
  value === undefined ? value : JSON.parse(JSON.stringify(value));
export const same = (a: unknown, b: unknown) =>
  JSON.stringify(a) === JSON.stringify(b);
const mapping = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

export function snapshot(body: Record<string, any>): Snapshot {
  const settings = body.settings;
  const doc =
    mapping(settings) && mapping(settings.properties)
      ? {
          properties: Object.fromEntries(
            Object.entries(settings.properties).map(([key, value]) => [
              key,
              String(value),
            ]),
          ),
          configs: mapping(settings.configs) ? clone(settings.configs) : {},
          jvm_args: Array.isArray(settings.jvm_args)
            ? settings.jvm_args.map(String)
            : null,
        }
      : null;
  return {
    doc,
    revision: Number(body.revision) || 0,
    applied: Number(body.applied_revision) || 0,
  };
}

export type Leaf = { path: string[]; value: unknown };
/** Every editable value of a configuration mapping, in file order. */
export function leaves(
  value: unknown,
  path: string[] = [],
  out: Leaf[] = [],
): Leaf[] {
  if (mapping(value) && Object.keys(value).length)
    for (const [key, child] of Object.entries(value))
      leaves(child, [...path, key], out);
  else if (path.length) out.push({ path, value });
  return out;
}
export const leafAt = (root: unknown, path: string[]) =>
  path.reduce<unknown>(
    (node, key) => (mapping(node) ? node[key] : undefined),
    root,
  );
export function withLeaf(root: unknown, path: string[], value: unknown) {
  const next = mapping(root) ? clone(root) : {};
  let node: Record<string, unknown> = next;
  path.forEach((key, index) => {
    if (index === path.length - 1) node[key] = value;
    else {
      if (!mapping(node[key])) node[key] = {};
      node = node[key] as Record<string, unknown>;
    }
  });
  return next;
}

const propertyKeys = (...docs: SettingsDoc[]) =>
  Array.from(new Set(docs.flatMap((doc) => Object.keys(doc.properties))));
/** Unsaved edits per settings tab; key order never counts as a change. */
export function changeCounts(base: SettingsDoc, draft: SettingsDoc) {
  const game = propertyKeys(base, draft).filter(
    (key) => base.properties[key] !== draft.properties[key],
  ).length;
  let files = 0;
  for (const [file, value] of Object.entries(draft.configs))
    files += leaves(value).filter(
      (leaf) => !same(leafAt(base.configs[file], leaf.path), leaf.value),
    ).length;
  return { game, startup: same(base.jvm_args, draft.jvm_args) ? 0 : 1, files };
}

const shown = (value: unknown) =>
  value === undefined
    ? t("hosting.settings_not_set")
    : typeof value === "string"
      ? value
      : JSON.stringify(value);
/** Carry my unsaved edits onto a revision someone else saved. Edits that do
 * not touch the same setting merge silently; the rest are listed, mine kept. */
export function rebase(
  base: SettingsDoc,
  mine: SettingsDoc,
  theirs: SettingsDoc,
): { doc: SettingsDoc; overlaps: Overlap[] } {
  const doc = clone(theirs);
  const overlaps: Overlap[] = [];
  for (const key of propertyKeys(base, mine)) {
    const before = base.properties[key];
    const my = mine.properties[key];
    const their = theirs.properties[key];
    if (my === before || my === their) continue;
    if (their !== before)
      overlaps.push({
        id: "p:" + key,
        label: key,
        theirs: shown(their),
        mine: shown(my),
        target: { kind: "property", key, value: their },
      });
    if (my === undefined) delete doc.properties[key];
    else doc.properties[key] = my;
  }
  if (
    !same(mine.jvm_args, base.jvm_args) &&
    !same(mine.jvm_args, theirs.jvm_args)
  ) {
    if (!same(theirs.jvm_args, base.jvm_args))
      overlaps.push({
        id: "jvm",
        label: t("hosting.settings_startup"),
        theirs: (theirs.jvm_args ?? []).join(" "),
        mine: (mine.jvm_args ?? []).join(" "),
        target: { kind: "jvm", value: theirs.jvm_args },
      });
    doc.jvm_args = clone(mine.jvm_args);
  }
  for (const [file, value] of Object.entries(mine.configs)) {
    if (!(file in doc.configs)) continue;
    for (const leaf of leaves(value)) {
      const before = leafAt(base.configs[file], leaf.path);
      const their = leafAt(theirs.configs[file], leaf.path);
      if (same(leaf.value, before) || same(leaf.value, their)) continue;
      if (!same(their, before))
        overlaps.push({
          id: "c:" + file + ":" + JSON.stringify(leaf.path),
          label: file + " · " + leaf.path.join("."),
          theirs: shown(their),
          mine: shown(leaf.value),
          target: { kind: "config", file, path: leaf.path, value: their },
        });
      doc.configs[file] = withLeaf(doc.configs[file], leaf.path, leaf.value);
    }
  }
  return { doc, overlaps };
}
export function takeTheirs(doc: SettingsDoc, overlap: Overlap): SettingsDoc {
  const next = clone(doc);
  const target = overlap.target;
  if (target.kind === "jvm") next.jvm_args = clone(target.value);
  else if (target.kind === "config")
    next.configs[target.file] = withLeaf(
      next.configs[target.file],
      target.path,
      target.value,
    );
  else if (target.value === undefined) delete next.properties[target.key];
  else next.properties[target.key] = target.value;
  return next;
}

const units: Record<string, number> = {
  k: 1024,
  m: 1048576,
  g: 1073741824,
};
export type HeapArgument = { index: number; amount: string; unit: string };
export function heapArgument(
  args: string[],
  prefix: "-Xms" | "-Xmx",
): HeapArgument {
  const index = args.findIndex((arg) => arg.startsWith(prefix));
  if (index < 0) return { index, amount: "", unit: "m" };
  const raw = args[index].slice(prefix.length);
  const unit = raw.slice(-1).toLowerCase();
  return unit in units
    ? { index, amount: raw.slice(0, -1), unit }
    : { index, amount: raw, unit: "" };
}
const heapBytes = (heap: HeapArgument) =>
  /^\d+$/.test(heap.amount)
    ? Number(heap.amount) * (units[heap.unit] ?? 1)
    : NaN;
export function withHeap(
  args: string[],
  prefix: "-Xms" | "-Xmx",
  amount: string,
  unit: string,
) {
  const next = [...args];
  const value = prefix + amount + unit.toUpperCase();
  const index = heapArgument(args, prefix).index;
  if (index >= 0) next[index] = value;
  else if (prefix === "-Xms") next.unshift(value);
  else next.splice(heapArgument(next, "-Xms").index + 1, 0, value);
  return next;
}
export const otherFlags = (args: string[]) =>
  args.filter((arg) => !arg.startsWith("-Xms") && !arg.startsWith("-Xmx"));
/** Heap the launch template leaves to Minecraft, as Core computes it (MiB). */
export const heapLimit = (memoryMib: number) =>
  Math.max(256, memoryMib - Math.max(1024, Math.ceil((memoryMib * 15) / 100)));

const refusedFlags = [
  "-jar",
  "-cp",
  "-classpath",
  "--class-path",
  "--module-path",
  "-p",
  "-m",
  "--module",
];
const refusedPrefixes = [
  "--module=",
  "--class-path=",
  "--module-path=",
  "-XX:MaxRAM",
  "-XX:InitialRAM",
  "-XX:MinRAM",
  "-XX:MaxHeapSize",
  "-XX:InitialHeapSize",
  "-XX:Flags=",
  "-XX:VMOptionsFile=",
];
const control = /[\u0000-\u001f\u007f-\u009f]/;

/** The same bounds Core enforces, said per field before anything is sent. */
export function validate(doc: SettingsDoc, memoryMib: number) {
  const errors: Record<string, string> = {};
  for (const [key, value] of Object.entries(doc.properties)) {
    const kind = known[key] ?? { type: "text" };
    let error = "";
    if (value.length > 1024) error = t("hosting.settings_too_long");
    else if (kind.type === "number") {
      const number = Number(value);
      if (
        !/^\d+$/.test(value) ||
        number < (kind.min ?? 0) ||
        number > (kind.max ?? Infinity)
      )
        error = t("hosting.settings_range", {
          min: kind.min ?? 0,
          max: kind.max ?? "",
        });
    } else if (kind.type === "choice" && !kind.options.includes(value))
      error = t("hosting.settings_choice", {
        options: kind.options.join(", "),
      });
    else if (kind.type === "flag" && value !== "true" && value !== "false")
      error = t("hosting.settings_choice", { options: "true, false" });
    else if (
      key === "level-name" &&
      (!value ||
        value.startsWith("/") ||
        value.length > 240 ||
        value.includes("\\") ||
        value.split("/").some((part) => !part || part.startsWith(".")))
    )
      error = t("hosting.settings_level_name");
    if (error) errors["p:" + key] = error;
  }
  if (doc.jvm_args) {
    const limit = heapLimit(memoryMib) * 1048576;
    const initial = heapArgument(doc.jvm_args, "-Xms");
    const maximum = heapArgument(doc.jvm_args, "-Xmx");
    for (const [id, heap] of [
      ["jvm:xms", initial],
      ["jvm:xmx", maximum],
    ] as const) {
      const size = heapBytes(heap);
      if (!(size > 0)) errors[id] = t("hosting.settings_whole_number");
      else if (size > limit)
        errors[id] = t("hosting.settings_heap_limit", {
          limit: heapLimit(memoryMib),
        });
    }
    if (
      !errors["jvm:xms"] &&
      !errors["jvm:xmx"] &&
      heapBytes(initial) > heapBytes(maximum)
    )
      errors["jvm:xms"] = t("hosting.settings_heap_order");
    const flags = otherFlags(doc.jvm_args);
    const heapFlags = doc.jvm_args.length - flags.length;
    const refused = flags.find(
      (arg) =>
        refusedFlags.includes(arg) ||
        refusedPrefixes.some((prefix) => arg.startsWith(prefix)),
    );
    const malformed = flags.find(
      (arg) => !arg.startsWith("-") || control.test(arg),
    );
    if (heapFlags > 2) errors["jvm:flags"] = t("hosting.settings_heap_once");
    else if (malformed)
      errors["jvm:flags"] = t("hosting.settings_flag_dash", {
        flag: malformed,
      });
    else if (refused)
      errors["jvm:flags"] = t("hosting.settings_flag_managed", {
        flag: refused,
      });
    else if (doc.jvm_args.length > 256)
      errors["jvm:flags"] = t("hosting.settings_too_long");
  }
  return errors;
}
/** Why a new property name cannot be added, or "" when it can. */
export function propertyNameError(doc: SettingsDoc, name: string) {
  if (!name || name.length > 1024 || control.test(name) || /[=\s]/.test(name))
    return t("hosting.settings_name_invalid");
  if (managedProperties.has(name)) return t("hosting.settings_name_managed");
  if (name in doc.properties) return t("hosting.settings_name_exists");
  return "";
}
