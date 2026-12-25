package com.lkjsxc.lkjmc.common;

import com.google.gson.*;
import java.util.*;

/**
 * What a player sees about one world in the server directory, shared by the chat list (Velocity)
 * and the menu (Paper) so both always agree on status, badges and who can join.
 */
public final class Directory {
  /** Order in which categories are listed. */
  public static final List<String> CATEGORIES =
      List.of("survival", "creative", "minigames", "community", "modded", "other");

  public record Entry(
      String id,
      String name,
      String state,
      boolean joinable,
      String version,
      String minVersion,
      String description,
      String category,
      int players,
      boolean modded,
      String loader,
      String loaderVersion,
      String modpackName,
      String modpackLink,
      String directAddress,
      String connectionMode,
      String proxyAddress,
      boolean java,
      boolean bedrock,
      /** Core: an imported server that shares the official server's name. */
      boolean superseded,
      boolean official,
      /** Core: false when an administrator sees this world only because of that role. */
      boolean listed) {
    public String directoryCommand() {
      return "/go " + id;
    }

    public String joinAddress() {
      return "proxy".equals(connectionMode) ? proxyAddress : directAddress;
    }

    /** "NeoForge 21.1.77", or the loader name alone. */
    public String loaderLabel() {
      if (loader == null) return "";
      String pretty =
          loader.equals("neoforge")
              ? "NeoForge"
              : Character.toUpperCase(loader.charAt(0)) + loader.substring(1);
      return loaderVersion == null ? pretty : pretty + " " + loaderVersion;
    }
  }

  private Directory() {}

  /**
   * What a player typed, among all worlds the game knows by name. A world they do not see in any
   * list never makes a name ambiguous.
   */
  public static Choices.Match find(String query, List<Entry> all) {
    Choices.Match match = Choices.resolve(query, choices(all));
    if (match.kind() != Choices.Match.Kind.AMBIGUOUS) return match;
    Choices.Match seen =
        Choices.resolve(query, choices(all.stream().filter(Entry::listed).toList()));
    return seen.kind() == Choices.Match.Kind.NONE ? match : seen;
  }

  public static List<Choices.Choice> choices(List<Entry> worlds) {
    return worlds.stream().map(w -> new Choices.Choice(w.id(), w.name())).toList();
  }

  private static String string(JsonObject o, String key) {
    JsonElement v = o == null ? null : o.get(key);
    return v == null || v.isJsonNull() || !v.isJsonPrimitive() ? null : v.getAsString();
  }

  private static boolean flag(JsonObject o, String key) {
    JsonElement v = o == null ? null : o.get(key);
    return v != null && v.isJsonPrimitive() && v.getAsJsonPrimitive().isBoolean() && v.getAsBoolean();
  }

  /**
   * Builds the entry for one server of the "play" view.
   *
   * @param client "java" or "bedrock"
   * @param clientVersion the player's Minecraft version when known (Java via the proxy), else null
   * @param current the server the player is on, or null
   */
  public static Entry parse(JsonObject server, String client, String clientVersion, String current) {
    JsonObject listing =
        server.has("listing") && server.get("listing").isJsonObject()
            ? server.getAsJsonObject("listing")
            : new JsonObject();
    JsonObject status =
        server.has("status") && server.get("status").isJsonObject()
            ? server.getAsJsonObject("status")
            : null;
    JsonObject actions =
        status != null && status.has("actions") && status.get("actions").isJsonObject()
            ? status.getAsJsonObject("actions")
            : null;
    JsonObject join =
        actions != null && actions.has("join") && actions.get("join").isJsonObject()
            ? actions.getAsJsonObject("join")
            : null;
    boolean bedrockClient = "bedrock".equals(client);
    boolean modded = flag(listing, "requires_client_mods");
    boolean proxyJoin = "proxy".equals(string(listing, "connection_mode"));
    boolean bedrockOk = flag(listing, "bedrock") && !modded;
    boolean allowed = flag(join, "allowed");
    // Core's own word for why joining is closed: maintenance, provisioning, observation_stale or
    // society_link_required, which comes with the name only.
    String reason = string(join, "reason");
    boolean maintenance = flag(server, "maintenance");
    String minVersion = string(listing, "min_version");
    String observed = string(server, "observed");
    if (observed == null) observed = "unknown";
    String id = string(server, "id");
    String state;
    if (id != null && id.equals(current)) state = "here";
    else if ("society_link_required".equals(reason)) state = "society";
    else if (modded && (bedrockClient || join == null || allowed)) state = "modded";
    else if (!modded && !proxyJoin) state = "unsupported";
    else if (bedrockClient && !bedrockOk) state = "no_bedrock";
    else if (!modded && !bedrockClient && !VersionGate.atLeast(clientVersion, minVersion))
      state = "too_old";
    // Core decides: a world being started is under maintenance yet accepts a waiting player.
    else if (!allowed && (maintenance || "maintenance".equals(reason))) state = "maintenance";
    else if (!allowed)
      state =
          "provisioning".equals(reason)
              ? "provisioning"
              : observed.equals("starting") ? "starting" : "unavailable";
    else
      state =
          observed.equals("running")
              ? "online"
              : observed.equals("starting") ? "starting" : "asleep";
    JsonObject modpack =
        listing.has("modpack") && listing.get("modpack").isJsonObject()
            ? listing.getAsJsonObject("modpack")
            : null;
    String category = string(listing, "category");
    return new Entry(
        id,
        string(server, "name") == null ? "?" : string(server, "name"),
        state,
        !modded
            && proxyJoin
            && (state.equals("online")
                || state.equals("asleep")
                || state.equals("starting") && allowed),
        string(server, "version") == null ? "" : string(server, "version"),
        minVersion,
        string(listing, "description"),
        category == null ? "other" : category,
        server.has("players") && server.get("players").isJsonPrimitive()
            ? server.get("players").getAsInt()
            : 0,
        modded,
        string(listing, "loader"),
        string(listing, "loader_version"),
        modpackLabel(modpack),
        modpack == null ? null : string(modpack, "link"),
        string(listing, "direct_address"),
        string(listing, "connection_mode"),
        string(listing, "proxy_address"),
        true,
        bedrockOk,
        flag(server, "superseded"),
        "official".equals(string(server, "kind")),
        !server.has("listed") || flag(server, "listed"));
  }

  /**
   * What a list shows, and what the same place leaves out: how many worlds are closed, how many
   * need mods, and the official world when it is closed, because everyone looks for that one.
   */
  public record Shown(List<Entry> entries, int closed, int modded, Entry official) {}

  /**
   * The worlds a list offers: those the player can enter now, and the one they are in. A list of
   * places to go should not be padded with places they cannot go; the count keeps a missing world
   * explainable, and {@code /go NAME} still says why.
   *
   * <p>Worlds that need mods cannot be entered from here, so only their own lectern lists them,
   * with instructions, and never for Bedrock. Worlds an administrator sees only by role are
   * neither listed nor counted; Hosting has them.
   */
  public static Shown shown(Collection<Entry> all, String district, boolean bedrock) {
    List<Entry> entries = new ArrayList<>();
    int closed = 0, modded = 0;
    Entry official = null;
    for (Entry e : all) {
      if (!e.listed() || !inDistrict(district, e.category(), e.modded())) continue;
      if (e.joinable() || e.state().equals("here")) entries.add(e);
      else if (e.state().equals("modded") && !bedrock && "modded".equals(district)) entries.add(e);
      else if (e.state().equals("modded")) modded++;
      else if (e.official()) official = e;
      else closed++;
    }
    return new Shown(List.copyOf(entries), closed, modded, official);
  }

  private static String modpackLabel(JsonObject modpack) {
    String name = string(modpack, "name"), version = string(modpack, "version");
    if (version == null) return name;
    return name == null ? version : name + " " + version;
  }

  /**
   * Which lobby lectern lists this world. Modded worlds have their own district; creative and
   * minigames share one; everything else is with survival. No district means the full list.
   */
  public static boolean inDistrict(String district, String category, boolean modded) {
    if (district == null) return true;
    if (district.equals("modded")) return modded || category.equals("modded");
    if (modded || category.equals("modded")) return false;
    boolean creative = Set.of("creative", "minigames").contains(category);
    return district.equals("creative") ? creative : district.equals("survival") && !creative;
  }

  /** The lobby districts, in the order a full list names them. */
  public static final List<String> DISTRICTS = List.of("survival", "creative", "modded");

  /** Entries grouped in category order; empty categories are left out. */
  public static LinkedHashMap<String, List<Entry>> group(Collection<Entry> entries) {
    LinkedHashMap<String, List<Entry>> out = new LinkedHashMap<>();
    for (String category : CATEGORIES) {
      List<Entry> in = entries.stream().filter(e -> category.equals(e.category())).toList();
      if (!in.isEmpty()) out.put(category, in);
    }
    List<Entry> rest = entries.stream().filter(e -> !CATEGORIES.contains(e.category())).toList();
    if (!rest.isEmpty()) out.computeIfAbsent("other", k -> new ArrayList<>()).addAll(rest);
    return out;
  }
}
