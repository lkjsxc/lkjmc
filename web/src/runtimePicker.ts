/** Version-first choice over the configured server-presets rows, the way a
 * launcher works: pick Minecraft, then the software for it, then its build.
 * Every submitted triple is copied from exactly one configured row. */
export type Preset = {
  software: string;
  version: string;
  loader_version?: string | null;
  memory_mib?: number;
  cpu_millis?: number;
  listing?: { requires_client_mods?: boolean } | null;
  [key: string]: unknown;
};

const order = [
  "paper",
  "purpur",
  "folia",
  "fabric",
  "quilt",
  "forge",
  "neoforge",
];
const rank = (software: string) => {
  const index = order.indexOf(software);
  return index < 0 ? order.length : index;
};
const parts = (value: string) =>
  value
    .split(/[.\-+_]/)
    .map((part) => (/^\d+$/.test(part) ? Number(part) : part));

/** Newer first: 26.3 > 26.2 > 26.1.2 > 1.21.11 > 1.21.11-rc1 > 1.21.8;
 * builds 130 > 116. */
export function newerFirst(a: string, b: string) {
  const left = parts(a);
  const right = parts(b);
  for (let i = 0; i < Math.max(left.length, right.length); i++) {
    const x = left[i];
    const y = right[i];
    // A suffix after an equal release (`-rc1`, `-pre-1`, `-snapshot-2`) marks
    // a preview of that release, which is older; another number is newer.
    if (x === undefined) return typeof y === "string" ? -1 : 1;
    if (y === undefined) return typeof x === "string" ? 1 : -1;
    if (x === y) continue;
    if (typeof x === "number" && typeof y === "number") return y - x;
    // After a shared prefix, a number continues a release and a word starts a
    // preview: 26.1.1 > 26.1-snapshot-1.
    if (i > 0 && typeof x !== typeof y) return typeof x === "number" ? -1 : 1;
    return String(y).localeCompare(String(x));
  }
  return 0;
}

export const presetKey = (preset: Preset) =>
  `${preset.software}/${preset.version}/${preset.loader_version ?? ""}`;

export type VersionChoice = { version: string; software: string[] };
/** Each Minecraft version once, newest first, with the software offered for it. */
export function versions(presets: Preset[]): VersionChoice[] {
  const map = new Map<string, Set<string>>();
  for (const preset of presets) {
    if (!map.has(preset.version)) map.set(preset.version, new Set());
    map.get(preset.version)!.add(preset.software);
  }
  return [...map.entries()]
    .map(([version, software]) => ({
      version,
      software: [...software].sort(
        (a, b) => rank(a) - rank(b) || a.localeCompare(b),
      ),
    }))
    .sort((a, b) => newerFirst(a.version, b.version));
}

/** Mojang's release channel, read from the version id itself (standard):
 * `25w45a` and `26.1-snapshot-1` are snapshots, `1.21.11-pre1`, `1.21.11-rc1`
 * and `26.1-pre-1` are pre-releases; everything else is a release. */
export type Channel = "release" | "snapshot" | "pre_release";
export function channel(version: string): Channel {
  if (/^\d{2}w\d{2}[a-z]$/.test(version) || /-snapshot-?\d+$/.test(version))
    return "snapshot";
  if (/-(pre|rc)-?\d+$/.test(version)) return "pre_release";
  return "release";
}

/** Every server software the catalogue offers, in the usual order. */
export function softwareFamilies(presets: Preset[]) {
  return [...new Set(presets.map((p) => p.software))].sort(
    (a, b) => rank(a) - rank(b) || a.localeCompare(b),
  );
}

export type VersionFilter = {
  query: string;
  software: string;
  previews: boolean;
};
/** The version rows a search and filter leave, in catalogue order. A query
 * matches the version id or the name of any software offered for it. */
export function filterVersions(
  catalogue: VersionChoice[],
  filter: VersionFilter,
  name: (software: string) => string = (software) => software,
) {
  const query = filter.query.trim().toLowerCase();
  return catalogue.filter(
    (choice) =>
      (filter.previews || channel(choice.version) === "release") &&
      (!filter.software || choice.software.includes(filter.software)) &&
      (!query ||
        choice.version.toLowerCase().includes(query) ||
        choice.software.some((s) => name(s).toLowerCase().includes(query))),
  );
}

/** The builds of one software for one version, newest first. */
export function builds(presets: Preset[], version: string, software: string) {
  return presets
    .filter((p) => p.version === version && p.software === software)
    .sort((a, b) => newerFirst(a.loader_version ?? "", b.loader_version ?? ""));
}

/** Keep what still fits when the version changes: the same software, else the
 * first offered; always that software's newest build. */
export function choose(
  presets: Preset[],
  version: string,
  software?: string,
): Preset | undefined {
  const offered =
    versions(presets).find((v) => v.version === version)?.software ?? [];
  const pick = software && offered.includes(software) ? software : offered[0];
  return pick ? builds(presets, version, pick)[0] : undefined;
}

/** The newest build of one software on its newest release version, or on its
 * newest version when it offers only snapshots and pre-releases. */
export function newestFor(presets: Preset[], software: string) {
  const offered = versions(presets).filter((v) =>
    v.software.includes(software),
  );
  const version =
    offered.find((v) => channel(v.version) === "release") ?? offered[0];
  return version ? choose(presets, version.version, software) : undefined;
}

/** The first choice offered: the usual software (Paper when configured) on
 * the newest release that has it, at its newest build. */
export function initial(presets: Preset[]) {
  const usual = softwareFamilies(presets)[0];
  return usual ? newestFor(presets, usual) : undefined;
}

/** World types by the identifiers current Minecraft servers accept. */
export const worldTypes = [
  "minecraft:normal",
  "minecraft:flat",
  "minecraft:large_biomes",
  "minecraft:amplified",
] as const;

export type StartingSettings = {
  seed: string;
  worldType: (typeof worldTypes)[number];
  gamemode: string;
  difficulty: string;
  hardcore: boolean;
  pvp: boolean;
  maxPlayers: string;
  viewDistance: string;
  simulationDistance: string;
};
/** What a new lkjmc server would otherwise start with: Minecraft's defaults and
 * the host's bootstrap values for players and distances. Every value is shown
 * and submitted, because applying any settings replaces the host's file. */
export const startingDefaults: StartingSettings = {
  seed: "",
  worldType: "minecraft:normal",
  gamemode: "survival",
  difficulty: "easy",
  hardcore: false,
  pvp: true,
  maxPlayers: "40",
  viewDistance: "8",
  simulationDistance: "6",
};

/** The settings document Core stores as the server's first revision. */
export function startingDocument(settings: StartingSettings) {
  return {
    properties: {
      "level-seed": settings.seed.trim(),
      "level-type": settings.worldType,
      gamemode: settings.gamemode,
      difficulty: settings.difficulty,
      hardcore: String(settings.hardcore),
      pvp: String(settings.pvp),
      "max-players": settings.maxPlayers,
      "view-distance": settings.viewDistance,
      "simulation-distance": settings.simulationDistance,
    },
    configs: {},
    jvm_args: null,
  };
}
