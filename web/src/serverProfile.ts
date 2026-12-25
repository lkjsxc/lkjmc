/** Core server_listing::Listing is the sole public join-information contract. */
import { t, type MessageId } from "./i18n";

/** The name to show for a server. Core marks an imported server that shares the
 * official server's name as `superseded`; it reads "lkjmcsmp (old)" wherever a
 * plain string is needed. The stored name stays as the owner set it. */
export const serverName = (
  server?: {
    name?: string;
    superseded?: boolean;
  } | null,
) =>
  server?.name == null
    ? undefined
    : server.superseded
      ? t("server.superseded_name", { name: server.name })
      : server.name;

/** Who a server is for, in the order the settings offer it. */
export const visibilities: Record<string, MessageId> = {
  private: "text.you_and_administrators",
  invite: "text.invited_players",
  society: "text.society_members",
  public: "text.public",
  closed: "text.nobody_kept_only",
};

/** The worlds a list offers: those that can be joined now, and the one the
 * player is in. Closed ones are only counted, so a missing world stays
 * explainable; the official one is returned, because everyone looks for it. A world an administrator sees only by role is neither listed nor
 * counted; Hosting has it. */
export function shownWorlds<
  T extends {
    id?: string;
    kind?: string;
    listed?: boolean;
    status?: { actions?: { join?: { allowed?: boolean } } };
  },
>(servers: T[], current?: string | null) {
  const mine = servers.filter((server) => server.listed !== false);
  const worlds = mine.filter(
    (server) =>
      server.id === current || server.status?.actions?.join?.allowed !== false,
  );
  const official = mine.find(
    (server) => server.kind === "official" && !worlds.includes(server),
  );
  return {
    worlds,
    official,
    closed: mine.length - worlds.length - (official ? 1 : 0),
  };
}

export type ServerListing = {
  description: string | null;
  category:
    | "survival"
    | "creative"
    | "minigames"
    | "modded"
    | "community"
    | "other";
  min_version: string | null;
  loader: "neoforge" | "forge" | "fabric" | "quilt" | null;
  loader_version: string | null;
  modpack: {
    name: string | null;
    version?: string | null;
    link: string | null;
  } | null;
  requires_client_mods: boolean;
  vanilla_client: boolean;
  direct_address: string | null;
  bedrock: boolean;
  connection_mode: "proxy" | "direct";
  proxy_address: string | null;
};

export type ListedServer = {
  listing?: ServerListing;
  kind?: string;
  software?: string;
  version?: string;
};

export type Family = "plugins" | "modded" | "vanilla" | "other";
const pluginLoaders = ["paper", "purpur", "folia", "spigot", "bukkit"];
const moddedLoaders = ["neoforge", "forge", "fabric", "quilt"];
const loaderNames: Record<string, string> = {
  paper: "Paper",
  purpur: "Purpur",
  folia: "Folia",
  spigot: "Spigot",
  neoforge: "NeoForge",
  forge: "Forge",
  fabric: "Fabric",
  quilt: "Quilt",
  vanilla: "Vanilla",
  custom: "Custom",
};
export const family = (software?: string): Family => {
  const value = String(software ?? "").toLowerCase();
  if (pluginLoaders.includes(value)) return "plugins";
  if (moddedLoaders.includes(value)) return "modded";
  if (value === "vanilla") return "vanilla";
  return "other";
};
export const familyLabel = (value: Family) =>
  value === "plugins"
    ? t("text.plugins")
    : value === "modded"
      ? t("text.modded")
      : value === "vanilla"
        ? t("text.vanilla")
        : null;
const categoryMessages: Record<ServerListing["category"], MessageId> = {
  survival: "world.category.survival",
  creative: "world.category.creative",
  minigames: "world.category.minigames",
  modded: "world.category.modded",
  community: "world.category.community",
  other: "world.category.other",
};
export const categoryLabel = (value: ServerListing["category"]) =>
  t(categoryMessages[value]);
export const loaderName = (software?: string) => {
  const value = String(software ?? "");
  return loaderNames[value.toLowerCase()] ?? value;
};

export type JoinProfile = {
  address: string | null;
  direct: boolean;
  connectionMode: "proxy" | "direct" | null;
  editions: string;
  bedrock: boolean;
  version: string | null;
  minVersion: string | null;
  loader: string | null;
  loaderVersion: string | null;
  family: Family;
  needsMods: boolean;
  modpack: {
    name: string | null;
    version?: string | null;
    link: string | null;
  } | null;
  description: string | null;
  category: ServerListing["category"] | null;
};

const text = (value: unknown) =>
  typeof value === "string" && value.trim() ? value.trim() : null;
export function joinProfile(
  world: ListedServer,
  communityAddress?: string | null,
): JoinProfile {
  const listing = world.listing;
  const software = listing?.loader ?? world.software;
  const direct = listing?.connection_mode === "direct";
  // A modded client should enter its forced host directly, avoiding an incompatible lobby.
  const address = direct
    ? (listing?.direct_address ?? null)
    : listing?.connection_mode === "proxy"
      ? (listing.proxy_address ??
        (listing.requires_client_mods ? null : text(communityAddress)))
      : null;
  return {
    address,
    direct,
    connectionMode: listing?.connection_mode ?? null,
    editions: listing?.bedrock ? "Java · Bedrock" : "Java",
    bedrock: listing?.bedrock === true,
    version: text(world.version),
    minVersion: listing?.min_version ?? null,
    loader: software && software !== "custom" ? loaderName(software) : null,
    loaderVersion: listing?.loader_version ?? null,
    family: family(software),
    needsMods: listing?.requires_client_mods === true,
    modpack: listing?.modpack ?? null,
    // The name of the official world does not say what it is, so it always has
    // a description, in the reader's language.
    description:
      listing?.description ??
      (world.kind === "official" ? t("world.official_description") : null),
    category: listing?.category ?? null,
  };
}

/** "Paper 1.21.11": the short name people recognise. */
export const softwareName = (server: ListedServer) =>
  [
    joinProfile(server).loader ?? loaderName(server.software),
    text(server.version),
  ]
    .filter(Boolean)
    .join(" ");

/** The exact build in words: "Paper 1.21.11 · build 116",
 * "NeoForge 1.21.1 · loader 21.1.265". Owners need it; players do not. */
export function runtimeLabel(
  software?: string,
  version?: string | null,
  build?: string | null,
) {
  const name = [loaderName(software), text(version)].filter(Boolean).join(" ");
  if (!text(build)) return name;
  return (
    name +
    " · " +
    t(
      family(software) === "modded"
        ? "hosting.loader_version"
        : "hosting.build",
      { version: build },
    )
  );
}
const softwareHelpMessages: Record<string, MessageId> = {
  paper: "hosting.software_help.paper",
  purpur: "hosting.software_help.purpur",
  folia: "hosting.software_help.folia",
  fabric: "hosting.software_help.fabric",
  quilt: "hosting.software_help.fabric",
  forge: "hosting.software_help.forge",
  neoforge: "hosting.software_help.forge",
};
/** One plain sentence about a server software, or null when we have none. */
export const softwareHelp = (software?: string) => {
  const id = softwareHelpMessages[String(software ?? "").toLowerCase()];
  return id ? t(id) : null;
};
/** Bedrock asks for the host and the port separately. An address without a
 * port is the default entrance (Java 25565, Bedrock 19132); a custom port
 * serves both editions. */
export const bedrockEndpoint = (address: string) => {
  const port = /:(\d+)$/.exec(address);
  return {
    host: port ? address.slice(0, port.index) : address,
    port: port ? port[1] : "19132",
  };
};

/** "1.20.1 – 1.21.11" when older clients are accepted. */
export const versionRange = (profile: JoinProfile) =>
  profile.version
    ? profile.minVersion && profile.minVersion !== profile.version
      ? profile.minVersion + " – " + profile.version
      : profile.version
    : null;
