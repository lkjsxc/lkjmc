package com.lkjsxc.lkjmc.paper;

import com.google.gson.JsonParser;
import com.lkjsxc.lkjmc.common.Directory;
import com.lkjsxc.lkjmc.common.DirectoryText;
import com.lkjsxc.lkjmc.common.Lines;
import java.util.List;

/** Menu wording and layout rules for the server directory; needs no server. */
public final class DirectoryRowsTest {
  private static void check(boolean ok, String message) {
    if (!ok) throw new AssertionError(message);
  }

  private static Directory.Entry entry(String json, String client, String version, String current) {
    return Directory.parse(JsonParser.parseString(json).getAsJsonObject(), client, version, current);
  }

  public static void main(String[] args) {
    String sleeping =
        "{\"id\":\"a\",\"name\":\"Survival\",\"version\":\"1.21.4\",\"observed\":\"stopped\",\"players\":0,"
            + "\"capabilities\":{\"proxy_join\":true,\"bedrock\":true},\"status\":{\"actions\":{\"join\":{\"allowed\":true}}},\"listing\":{\"connection_mode\":\"proxy\",\"bedrock\":true,\"category\":\"survival\",\"description\":\"Long-lived"
            + " world\"}}";
    var row = DirectoryRows.row("en", "survival", entry(sleeping, "java", "1.21.4", null));
    check(row.action() == DirectoryRows.Action.JOIN, "sleeping world joins");
    check(row.icon().equals("GRASS_BLOCK"), "category icon");
    check(row.description().startsWith("Asleep\n"), "the state comes first, named as on the Web");
    check(row.description().contains("Survival · Java · Bedrock"), "category and editions");
    check(row.hint().equals("Click to wake it and join. Takes a minute or two"), "wake hint");
    check(!row.description().contains("game."), "no raw ids");
    check(row.title().equals("Survival"), "a current server keeps its plain name");

    String old = sleeping.replace("\"name\":\"Survival\"", "\"name\":\"lkjmcsmp\",\"superseded\":true");
    var oldJa = DirectoryRows.row("ja", "survival", entry(old, "java", "1.21.4", null));
    check(oldJa.title().equals("lkjmcsmp（旧）"), "the old server is named as old: " + oldJa.title());
    check(
        oldJa.description().contains("移行前の旧サーバーです。現在の公式のlkjmcsmpとは別のワールドです。"),
        "the old server says what it is");
    var oldEn = DirectoryRows.row("en", "survival", entry(old, "java", "1.21.4", null));
    check(oldEn.title().equals("lkjmcsmp (old)"), "English old label");
    check(oldEn.id().equals("a") && oldEn.action() == DirectoryRows.Action.JOIN, "still joinable");

    var starting =
        DirectoryRows.row(
            "ja",
            null,
            entry(sleeping.replace("\"stopped\"", "\"starting\""), "java", "1.21.4", null));
    check(starting.action() == DirectoryRows.Action.JOIN, "a world that is starting can be picked");
    check(starting.description().startsWith("起動中\n"), "starting state");
    check(starting.hint().equals("クリックで参加。起動が終わりしだい移動します"), "starting hint");
    check(!starting.description().contains("サバイバル"), "a lectern does not repeat its district");

    String neo =
        "{\"id\":\"n\",\"name\":\"Sky\",\"version\":\"1.21.1\",\"observed\":\"running\",\"players\":3,"
            + "\"capabilities\":{\"proxy_join\":false},\"listing\":{\"connection_mode\":\"direct\",\"category\":\"modded\",\"requires_client_mods\":true,"
            + "\"loader\":\"neoforge\",\"loader_version\":\"21.1.77\"}}";
    var modded = DirectoryRows.row("en", "modded", entry(neo, "java", null, null));
    check(modded.action() == DirectoryRows.Action.INFO, "modded opens instructions, never joins");
    check(modded.description().contains("Needs NeoForge 21.1.77"), "modded badge");
    check(modded.description().contains("3 online"), "player count");
    check(!modded.description().contains("Bedrock"), "modded is not offered to Bedrock");

    var javaOnly =
        DirectoryRows.row(
            "en",
            "survival",
            entry(
                sleeping.replace("\"bedrock\":true", "\"bedrock\":false"), "bedrock", null, null));
    check(
        javaOnly.action() == DirectoryRows.Action.NONE && javaOnly.icon().equals("GRAY_DYE"),
        "Java-only world is disabled for Bedrock");
    check(javaOnly.description().startsWith("Java Edition only"), "Java only wording");
    check(javaOnly.hint().contains("Bedrock cannot join"), "a closed row says why");

    var ja = DirectoryRows.row("ja", "survival", entry(sleeping, "java", "1.21.4", null));
    check(
        ja.hint().equals("クリックで起動して参加。1〜2分かかります")
            && ja.description().startsWith("休止中\n")
            && ja.description().contains("サバイバル · Java版 · 統合版"),
        "Japanese rows");

    var here = DirectoryRows.row("en", "survival", entry(sleeping, "java", "1.21.4", "a"));
    check(
        here.action() == DirectoryRows.Action.NONE
            && here.description().startsWith("You are here")
            && here.hint().equals("You are already in Survival."),
        "current world");

    var longName =
        DirectoryRows.row(
            "ja",
            null,
            entry(
                sleeping.replace("\"Survival\"", "\"" + "長い名前".repeat(20) + "\""),
                "java",
                "1.21.4",
                null));
    check(longName.title().endsWith("…") && longName.title().length() <= 20, "long names are cut");

    var ordered =
        DirectoryRows.rows(
            "en",
            List.of(entry(neo, "java", null, null), entry(sleeping, "java", "1.21.4", null)),
            true);
    check(
        ordered.get(0).title().equals("Survival") && ordered.get(1).title().equals("Sky"),
        "category order");

    // The official world says what it is even when nobody has described it.
    String smp =
        sleeping.replace("\"id\":\"a\"", "\"id\":\"s\",\"kind\":\"official\"")
            .replace(",\"description\":\"Long-lived world\"", "");
    check(
        DirectoryRows.row("ja", null, entry(smp, "java", null, null)).description().contains("サバイバルのワールドです"),
        "official description");

    // A list offers what can be entered, and counts the rest instead of showing it.
    String closed = sleeping.replace("\"a\"", "\"m\"").replace("\"allowed\":true", "\"allowed\":false");
    String others = sleeping.replace("\"id\":\"a\"", "\"id\":\"p\",\"listed\":false");
    List<Directory.Entry> all =
        List.of(
            entry(sleeping, "java", null, null),
            entry(closed, "java", null, null),
            entry(others, "java", null, null),
            entry(neo, "java", null, null));
    var full = Directory.shown(all, null, false);
    check(
        full.entries().size() == 1 && full.closed() == 1 && full.modded() == 1,
        "only joinable worlds are listed; an administrator's extra view is not counted");
    check(Directory.shown(all, "modded", false).entries().size() == 1, "the modded lectern keeps its worlds");
    check(Directory.shown(all, "modded", true).entries().isEmpty(), "Bedrock is never offered them");
    check(
        Directory.shown(List.of(entry(closed, "java", null, "m")), null, false).entries().size() == 1,
        "the world the player is in stays listed");

    // A world being started accepts a waiting player, so its maintenance fence does not hide it.
    var waking =
        entry(
            sleeping
                .replace("\"id\":\"a\"", "\"id\":\"w\",\"maintenance\":true")
                .replace("\"observed\":\"stopped\"", "\"observed\":\"starting\""),
            "java", null, null);
    check(waking.joinable() && waking.state().equals("starting"), "a waking world: " + waking.state());
    // The official world is named when it is closed, since everyone looks for it.
    var shut =
        Directory.shown(
            List.of(entry(smp.replace("\"allowed\":true", "\"allowed\":false"), "java", null, null)),
            null, false);
    check(shut.official() != null && shut.closed() == 0, "the closed official world is named");
    check(DirectoryText.hidden("en", shut, false).get(0).startsWith("Survival cannot be joined"), "named");
    // A closed modded world is closed, not an invitation; the one the player is in says so.
    String shutMods = neo.replaceFirst("\\{", "{\"status\":{\"actions\":{\"join\":{\"allowed\":false,\"reason\":\"maintenance\"}}},");
    var closedMods = entry(shutMods, "java", null, null);
    check(closedMods.state().equals("maintenance"), "closed modded world: " + closedMods.state());
    check(Directory.shown(List.of(closedMods), "modded", false).entries().isEmpty(), "not offered");
    check(DirectoryText.blocked("en", closedMods, false, null) != null, "and says why");

    // Every page fits a book page: 14 lines of 114 pixels, about 6 per letter and 9 per kana.
    for (String language : List.of("ja", "en"))
      for (var page : com.lkjsxc.lkjmc.common.Guide.pages(language, true)) {
        int lines = 1 + page.commands().size();
        for (String text : page.lines())
          lines += 1 + (int) Math.ceil(text.codePoints().map(c -> c > 0x2E80 ? 9 : 6).sum() / 100.0);
        check(lines <= 14, language + " guide page too long: " + page.title() + " " + lines);
      }

    // The lobby: five lines the very first time, one after that, and only what works here.
    for (String language : List.of("ja", "en")) {
      check(GameText.greeting(language, true).size() == 5, "first greeting");
      // Practical help first; whose server this is comes at the end of the guide.
      String about = com.lkjsxc.lkjmc.common.Messages.text(language, "game.guide.about.title");
      for (boolean adapter : new boolean[] {true, false}) {
        var pages = com.lkjsxc.lkjmc.common.Guide.pages(language, adapter);
        check(pages.get(pages.size() - 1).title().equals(about), "about is the last guide page");
      }
      List<String> back = GameText.greeting(language, false);
      check(back.size() == 1 && back.get(0).contains("/worlds"), "returning greeting");
      check(GameText.helpText(language, false).stream().noneMatch(l -> l.contains("/home")), "lobby help");
      check(GameText.helpText(language, true).stream().anyMatch(l -> l.contains("/hub")), "world help");
      check(!GameText.rescued(language, true).equals(GameText.rescued(language, false)), "rescue");
    }
    check(GameText.lectern("ja", "survival", true).equals("サバイバルのワールド · 書見台をタップ"), "tap");
    check(GameText.lectern("en", "modded", false).equals("Modded worlds · right-click the lectern"), "click");
    check(GameText.languageHint("en", "ja").contains("/lkjmc language"), "language hint");
    check(GameText.languageHint("ja", "ja") == null && GameText.languageHint("en", "fr") == null, "no hint");

    check(
        Lines.wrap("one two three four five six seven eight nine ten eleven twelve").size() == 2,
        "wrap");
    check(Lines.wrap("a\nb").equals(List.of("a", "b")), "explicit breaks");
    System.out.println("Directory menu rows passed");
  }
}
