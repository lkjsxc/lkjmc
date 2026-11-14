package com.lkjsxc.lkjmc.paper;

import com.google.gson.JsonParser;
import com.lkjsxc.lkjmc.common.Directory;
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
    check(row.description().contains("Asleep"), "asleep wording");
    check(row.description().contains("Java  ·  Bedrock"), "client badges");
    check(row.hint().equals("Click to join"), "join hint");
    check(!row.description().contains("game."), "no raw ids");

    String neo =
        "{\"id\":\"n\",\"name\":\"Sky\",\"version\":\"1.21.1\",\"observed\":\"running\",\"players\":3,"
            + "\"capabilities\":{\"proxy_join\":false},\"listing\":{\"connection_mode\":\"direct\",\"category\":\"modded\",\"requires_client_mods\":true,"
            + "\"loader\":\"neoforge\",\"loader_version\":\"21.1.77\"}}";
    var modded = DirectoryRows.row("en", "modded", entry(neo, "java", null, null));
    check(modded.action() == DirectoryRows.Action.INFO, "modded opens instructions, never joins");
    check(modded.description().contains("Needs mods: NeoForge 21.1.77"), "modded badge");
    check(modded.description().contains("3 online"), "player count");
    check(!modded.description().contains("Bedrock"), "modded is not offered to Bedrock");

    var asleepBedrock =
        DirectoryRows.row(
            "en",
            "survival",
            entry(
                sleeping.replace("\"bedrock\":true", "\"bedrock\":false"), "bedrock", null, null));
    check(
        asleepBedrock.action() == DirectoryRows.Action.NONE
            && asleepBedrock.icon().equals("GRAY_DYE"),
        "Java-only world is disabled for Bedrock");
    check(asleepBedrock.description().contains("Java only"), "Java only wording");

    var ja = DirectoryRows.row("ja", "survival", entry(sleeping, "java", "1.21.4", null));
    check(ja.hint().equals("クリックして参加") && ja.description().contains("サバイバル"), "Japanese rows");

    var here = DirectoryRows.row("en", "survival", entry(sleeping, "java", "1.21.4", "a"));
    check(
        here.action() == DirectoryRows.Action.NONE && here.hint().equals("You are here"),
        "current world");

    var ordered =
        DirectoryRows.rows(
            "en", List.of(entry(neo, "java", null, null), entry(sleeping, "java", "1.21.4", null)));
    check(
        ordered.get(0).title().equals("Survival") && ordered.get(1).title().equals("Sky"),
        "category order");

    check(
        Lines.wrap("one two three four five six seven eight nine ten eleven twelve").size() == 2,
        "wrap");
    check(Lines.wrap("a\nb").equals(List.of("a", "b")), "explicit breaks");
    System.out.println("Directory menu rows passed");
  }
}
