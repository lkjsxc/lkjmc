package com.lkjsxc.lkjmc.paper;

import com.lkjsxc.lkjmc.common.Messages;
import com.google.gson.JsonElement;
import java.util.*;

/**
 * What the lobby and the command help say, as plain text with no Bukkit types, so each line can be
 * read in a test exactly as a player reads it.
 */
final class GameText {
  private GameText() {}

  /**
   * Chat lines for arriving in the lobby. The very first time gets a short orientation: where you
   * are and whose server it is, how to pick a world, where the menu is, where to read more. Every later arrival gets the one line that
   * matters, how to pick a world: the tab list already says "Lobby", and after a lost connection
   * the proxy has just said what happened.
   */
  static List<String> greeting(String language, boolean first) {
    if (!first) return List.of(Messages.text(language, "game.lobby.first_worlds"));
    return List.of(
        Messages.text(language, "game.lobby.first_welcome"),
        Messages.text(language, "game.lobby.first_about"),
        Messages.text(language, "game.lobby.first_worlds"),
        Messages.text(language, "game.lobby.first_menu"),
        Messages.text(language, "game.lobby.first_guide"));
  }

  /** Shown above the hotbar on walking up to a directory lectern: what it lists and how to open it. */
  static String lectern(String language, String district, boolean bedrock) {
    return Messages.text(
        language,
        bedrock ? "game.lobby.lectern_tap" : "game.lobby.lectern_click",
        Messages.text(language, "game.dir.category." + district));
  }

  /** Shown after the lobby puts a player back on the square, so the jump is not a surprise. */
  static String rescued(String language, boolean fell) {
    return Messages.text(language, fell ? "game.lobby.rescued_fall" : "game.lobby.rescued_edge");
  }

  /**
   * One line in the language of the player's own game when the account is set to another one.
   * The account language is never changed by guessing; the player is only told how to change it.
   *
   * @param client the language of the Minecraft client, such as "ja" from ja_jp
   * @return the hint, or null when the languages agree or the client's is not offered
   */
  static String languageHint(String account, String client) {
    if (client == null || client.equals(account)) return null;
    for (JsonElement item : Messages.languages())
      if (item.getAsJsonObject().get("code").getAsString().equals(client))
        return Messages.text(client, "game.language.hint");
    return null;
  }

  /** One row of /lkjmc help: what to type and the ID of its explanation. */
  record Help(String command, String id) {}

  /** Only what works where the player stands: the lobby has no homes, land or expeditions. */
  static List<Help> help(boolean official) {
    List<Help> rows = new ArrayList<>();
    rows.add(new Help("/guide", "game.help.guide"));
    rows.add(new Help("/menu", "game.help.menu"));
    rows.add(new Help("/worlds", "game.help.worlds"));
    rows.add(new Help("/go", "game.help.go"));
    rows.add(new Help("/go cancel", "game.help.cancel"));
    if (official) {
      rows.add(new Help("/hub", "game.help.hub"));
      rows.add(new Help("/home", "game.help.home"));
      rows.add(new Help("/claim", "game.help.claim"));
      rows.add(new Help("/tpa", "game.help.tpa"));
      rows.add(new Help("/expedition", "game.help.expedition"));
    }
    rows.add(new Help("/lkjmc people", "game.help.people"));
    rows.add(new Help("/lkjmc language", "game.help.language"));
    return rows;
  }

  /** The help as a player reads it, one string per chat line. */
  static List<String> helpText(String language, boolean official) {
    List<String> out = new ArrayList<>();
    out.add(Messages.text(language, "game.help.header"));
    for (Help row : help(official))
      out.add("  " + row.command() + " - " + Messages.text(language, row.id()));
    out.add("  " + Messages.text(language, "game.help.footer"));
    return out;
  }
}
