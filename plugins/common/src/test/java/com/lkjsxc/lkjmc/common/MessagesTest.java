package com.lkjsxc.lkjmc.common;

import com.google.gson.JsonPrimitive;
import java.util.Map;

/** No server or plugin boot is needed to verify the shared message contract. */
public final class MessagesTest {
  private static void equal(String expected, String actual) {
    if (!expected.equals(actual))
      throw new AssertionError("Expected " + expected + "; got " + actual);
  }

  public static void main(String[] args) {
    equal("Please sign in.", Messages.text("en", "error.login_required"));
    equal("ログインしてください。", Messages.text("ja", "error.login_required"));
    equal("Please sign in.", Messages.text("unsupported", "error.login_required"));
    String player = "日本語 {reference} $1 \\";
    equal(
        "The action failed. Reference: " + player,
        Messages.render(
            "en",
            new SystemMessage("error.internal", Map.of("reference", new JsonPrimitive(player)))));
    if (Messages.error("en", "秘密の内部診断").contains("秘密"))
      throw new AssertionError("Diagnostic leaked");
    if (!Messages.text("ja", "unknown.id").startsWith("操作を確認できませんでした。"))
      throw new AssertionError("Wrong fallback language");
    if (!Messages.text("en", "error.internal").contains("could not be verified"))
      throw new AssertionError("Missing parameter accepted");
    if (!Messages.text("en", "error.login_required", "extra").contains("could not be verified"))
      throw new AssertionError("Extra parameter accepted");
    equal(
        "Please sign in.",
        Messages.render(
            "en", SystemMessage.parse(SystemMessage.of("error.login_required").json())));
    String[][] durableMessages = {
      {
        "text.no_blocks_or_entities_obstruct_the_area_check_the_origi_fea4c451e2",
        "No blocks or entities obstruct the area. Check the origin, rotation, and bounds before"
            + " confirming.",
        "設置範囲にブロックや生き物はいません。原点・回転・範囲を確認して確定してください。"
      },
      {
        "text.clear_the_placement_area_including_empty_spaces_within_ea2fbf1c18",
        "Clear the placement area, including empty spaces within the building. Existing blocks and"
            + " entities are never overwritten.",
        "設置範囲を空にしてください。建物内の空間も含め、既存のブロックや生き物は上書きしません。"
      },
      {
        "text.waiting_for_pet_owner_consent_the_original_remains_protected",
        "Waiting for pet-owner consent. The original remains protected.",
        "ペットの飼い主の同意を待っています。原本は保護された状態で残っています。"
      },
      {
        "text.waiting_for_both_accounts_to_disconnect_and_save",
        "Waiting for both accounts to disconnect and save.",
        "連携する両アカウントの切断・保存を待っています。"
      },
      {
        "text.waiting_for_all_game_connections_and_pvp_restrictions_to_end",
        "Waiting for all game connections and PvP restrictions to end.",
        "全サーバーでの切断とPvP制限の終了を待っています。"
      }
    };
    for (String[] row : durableMessages) {
      // Preview JSON and durable exception/ack TEXT retain IDs across a locale change.
      SystemMessage durable = SystemMessage.decode(SystemMessage.of(row[0]).toString());
      equal(row[1], Messages.render("en", durable.json()));
      equal(row[2], Messages.render("ja", durable.json()));
      equal(row[1], Messages.render("en", durable.json()));
    }
    gameOverlay();
    choices();
    directory();
    listingContract();
    System.out.println("Shared Java locale contract passed");
  }

  private static java.util.Set<String> slots(String template) {
    java.util.Set<String> out = new java.util.TreeSet<>();
    var m = java.util.regex.Pattern.compile("\\{([A-Za-z_0-9]+)\\}").matcher(template);
    while (m.find()) out.add(m.group(1));
    return out;
  }

  /** The in-game overlay must keep every shared parameter contract and exist in both languages. */
  private static void gameOverlay() {
    var en = Messages.gameCatalog("en");
    var ja = Messages.gameCatalog("ja");
    if (!en.keySet().equals(ja.keySet())) throw new AssertionError("Game overlay languages differ");
    for (String id : en.keySet()) {
      var shared = Messages.sharedCatalog("en");
      for (String language : new String[] {"en", "ja"}) {
        String template = Messages.gameCatalog(language).get(id).getAsString();
        if (template.isBlank()) throw new AssertionError("Empty game message " + id);
        if (language.equals("en") && template.matches(".*[\\u3040-\\u30ff\\u3400-\\u9fff].*"))
          throw new AssertionError("Japanese in English game message " + id);
        if (shared.has(id)) {
          if (!slots(template).equals(slots(Messages.sharedCatalog(language).get(id).getAsString())))
            throw new AssertionError("Game override changes parameters of " + id);
        } else if (!id.startsWith("game.")) throw new AssertionError("Unknown shared id " + id);
        // Players never see internal jargon or identifiers.
        for (String jargon :
            new String[] {
              "fence", "lease", "session", "observed", "receipt", "UUID", "verified readiness"
            })
          if (java.util.regex.Pattern.compile(
                  "\\b" + jargon + "\\b", java.util.regex.Pattern.CASE_INSENSITIVE)
              .matcher(template)
              .find()) throw new AssertionError("Jargon '" + jargon + "' in " + id);
      }
    }
    equal("Welcome to Survival!", Messages.text("en", "text.arrived_at_0", "Survival"));
    equal("Survival へようこそ！", Messages.text("ja", "text.arrived_at_0", "Survival"));
    // A parameter mismatch still falls back to the generic localized explanation.
    if (!Messages.text("en", "text.arrived_at_0").contains("could not be verified"))
      throw new AssertionError("Missing parameter accepted in game overlay");
    equal("Cancelled.", Messages.text("en", "text.input_cancelled"));
  }

  private static void choices() {
    var all =
        java.util.List.of(
            new Choices.Choice("a1", "Survival"),
            new Choices.Choice("b2", "Survival Creative"),
            new Choices.Choice("c3", "Parkour Lab"),
            new Choices.Choice("d4", "ＳＭＰ"));
    equal("a1", Choices.resolve("survival", all).found().id());
    equal("c3", Choices.resolve("park", all).found().id());
    equal("c3", Choices.resolve("lab", all).found().id());
    equal("d4", Choices.resolve("smp", all).found().id());
    equal("b2", Choices.resolve("b2", all).found().id());
    if (Choices.resolve("sur", all).kind() != Choices.Match.Kind.AMBIGUOUS)
      throw new AssertionError("Ambiguous prefix not reported");
    if (Choices.resolve("nothing", all).kind() != Choices.Match.Kind.NONE)
      throw new AssertionError("Unknown name matched");
    if (Choices.resolve("  ", all).kind() != Choices.Match.Kind.NONE)
      throw new AssertionError("Blank query matched");
    equal(
        "[Parkour_Lab, Survival, Survival_Creative]",
        Choices.complete(new String[] {""}, all, 3).toString());
    equal(
        "[Survival, Survival_Creative]",
        Choices.complete(new String[] {"sur"}, all, 10).toString());
    equal("[Creative]", Choices.complete(new String[] {"Survival", "c"}, all, 10).toString());
    equal("b2", Choices.resolve("survival_creative", all).found().id());
    equal("b2", Choices.resolve("Survival  Creative", all).found().id());
    equal("0:07", Choices.clock(7));
    equal("2:05", Choices.clock(125));
    equal("0:00", Choices.clock(-3));
  }

  private static com.google.gson.JsonObject json(String text) {
    return com.google.gson.JsonParser.parseString(text).getAsJsonObject();
  }

  private static void directory() {
    // Version gate: unknown versions never block; older clients do.
    if (!VersionGate.atLeast("1.21.4", "1.21.1") || !VersionGate.atLeast("1.21", "1.21.0")
        || VersionGate.atLeast("1.20.6", "1.21") || !VersionGate.atLeast(null, "1.21")
        || !VersionGate.atLeast("1.21.4", "garbage"))
      throw new AssertionError("Version gate");
    // Forced hosts: ports, case, trailing dots and Forge markers are ignored.
    var hosts = java.util.Map.of("mods.example.com", "neo");
    equal("neo", Hosts.resolve("MODS.example.com.:25565", hosts).orElse(""));
    equal("neo", Hosts.resolve("mods.example.com\0FML3\0", hosts).orElse(""));
    if (Hosts.resolve("other.example.com", hosts).isPresent()
        || Hosts.resolve(null, hosts).isPresent())
      throw new AssertionError("Unmapped host matched");
    String paper =
        "{\"id\":\"p\",\"name\":\"Survival\",\"version\":\"1.21.4\",\"observed\":\"stopped\",\"players\":0,"
            + "\"capabilities\":{\"proxy_join\":true,\"bedrock\":true},"
            + "\"status\":{\"actions\":{\"join\":{\"allowed\":true}}},"
            + "\"listing\":{\"connection_mode\":\"proxy\",\"bedrock\":true,\"category\":\"survival\",\"min_version\":\"1.21.1\",\"requires_client_mods\":false,\"description\":\"Friendly\"}}";
    var entry = Directory.parse(json(paper), "java", "1.21.4", null);
    equal("asleep", entry.state());
    if (!entry.joinable() || !entry.bedrock())
      throw new AssertionError("Sleeping world must be joinable");
    equal("here", Directory.parse(json(paper), "java", "1.21.4", "p").state());
    equal("too_old", Directory.parse(json(paper), "java", "1.20.4", null).state());
    equal("asleep", Directory.parse(json(paper), "bedrock", null, null).state());
    // A Society world is known by name only: never in a list, but naming it says how to get in.
    var society =
        Directory.parse(
            json(
                "{\"id\":\"s\",\"name\":\"Circle\",\"kind\":\"custom\",\"listed\":false,\"status\":{\"actions\":{\"join\":{\"allowed\":false,\"reason\":\"society_link_required\"}}}}"),
            "java",
            "1.21.4",
            null);
    equal("society", society.state());
    if (society.joinable() || !Directory.shown(java.util.List.of(society), null, false).entries().isEmpty())
      throw new AssertionError("An unlinked player must not be offered a Society world");
    // Its name never gets in the way of a world the player does see.
    var shown =
        Directory.parse(
            json("{\"id\":\"c\",\"name\":\"Circle club\",\"kind\":\"custom\",\"listed\":true}"),
            "java",
            "1.21.4",
            null);
    var both = java.util.List.of(society, shown);
    equal("c", Directory.find("circ", both).found().id());
    equal("s", Directory.find("circle", both).found().id());
    equal(
        "AMBIGUOUS",
        Directory.find("circ", java.util.List.of(society, society)).kind().name());
    for (boolean bedrock : new boolean[] {false, true}) {
      String how = DirectoryText.blocked("ja", society, bedrock, null);
      if (!how.contains("Circle") || !how.contains("/lkjmc discord"))
        throw new AssertionError("Says how to get in: " + how);
    }
    String neo =
        "{\"id\":\"n\",\"name\":\"Sky\",\"version\":\"1.21.1\",\"observed\":\"running\",\"players\":3,"
            + "\"capabilities\":{\"proxy_join\":false},"
            + "\"listing\":{\"connection_mode\":\"direct\",\"category\":\"modded\",\"requires_client_mods\":true,\"loader\":\"neoforge\",\"loader_version\":\"21.1.77\",\"modpack\":{\"name\":\"Sky"
            + " Pack\",\"link\":\"https://example.com/p\"},\"direct_address\":\"mods.example.com:25570\"}}";
    var modded = Directory.parse(json(neo), "java", "1.21.4", null);
    equal("modded", modded.state());
    if (modded.joinable())
      throw new AssertionError("Modded choices open instructions before any connection");
    equal("NeoForge 21.1.77", modded.loaderLabel());
    var lines = ModdedCard.lines("en", modded);
    if (lines.stream().noneMatch(l -> "mods.example.com:25570".equals(l.copy())))
      throw new AssertionError("Card lacks a copyable address");
    if (lines.stream().noneMatch(l -> "/connect n".equals(l.command())))
      throw new AssertionError("Card lacks the connect action");
    if (lines.stream().noneMatch(l -> "https://example.com/p".equals(l.url())))
      throw new AssertionError("Card lacks the modpack link");
    if (lines.stream()
        .anyMatch(l -> l.text().contains("game.") || l.text().contains("could not be verified")))
      throw new AssertionError("Card shows an unrendered message");
    equal(
        "no_bedrock",
        Directory.parse(
                json(paper.replace("\"bedrock\":true", "\"bedrock\":false")), "bedrock", null, null)
            .state());
    var groups = Directory.group(java.util.List.of(modded, entry));
    equal("[survival, modded]", groups.keySet().toString());
    // Without a listing the entry still works (older Core): plain "other" world.
    equal(
        "other",
        Directory.parse(
                json("{\"id\":\"x\",\"name\":\"X\",\"capabilities\":{\"proxy_join\":true}}"),
                "java",
                null,
                null)
            .category());
  }

  private static void listingContract() {
    try {
      var cases =
          com.google.gson.JsonParser.parseString(
                  java.nio.file.Files.readString(
                      java.nio.file.Path.of(System.getProperty("listingContract"))))
              .getAsJsonArray();
      for (var value : cases) {
        var c = value.getAsJsonObject();
        var server = c.getAsJsonObject("server").deepCopy();
        server.add("listing", c.get("listing"));
        var entry = Directory.parse(server, "java", "1.21.1", null);
        var listing = server.getAsJsonObject("listing");
        if (listing.has("modpack") && listing.get("modpack").isJsonObject()) {
          var pack = listing.getAsJsonObject("modpack");
          if (pack.has("version") && !pack.get("version").isJsonNull()
              && !entry.modpackName().contains(pack.get("version").getAsString()))
            throw new AssertionError("Exact modpack version missing from directory card");
        }
        equal("/go " + entry.id(), entry.directoryCommand());
        var lines = ModdedCard.lines("en", entry, true);
        for (var line : lines) {
          if (line.command() != null && !line.command().equals("/connect " + entry.id()))
            throw new AssertionError("Command used a name");
        }
        if (ModdedCard.lines("en", entry, false).stream().anyMatch(l -> l.command() != null))
          throw new AssertionError("Transfer offered to an ineligible client");
        if (entry.modded() && "proxy".equals(entry.connectionMode())) {
          if (lines.stream()
              .anyMatch(
                  l ->
                      l.command() != null
                          || entry.directAddress() != null
                              && entry.directAddress().equals(l.copy())))
            throw new AssertionError("Proxy card leaked direct handoff");
          if (lines.stream().noneMatch(l -> entry.proxyAddress().equals(l.copy())))
            throw new AssertionError("Missing forced proxy host");
        }
      }
    } catch (java.io.IOException e) {
      throw new AssertionError(e);
    }
  }
}
