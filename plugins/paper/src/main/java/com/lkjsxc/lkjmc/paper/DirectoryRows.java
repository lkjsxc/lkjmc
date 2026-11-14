package com.lkjsxc.lkjmc.paper;

import com.lkjsxc.lkjmc.common.Directory;
import com.lkjsxc.lkjmc.common.Messages;
import java.util.*;

/**
 * The server directory as plain rows (no Bukkit types), so the wording, badges and ordering can be
 * tested without a server. {@link GameMenus} turns each row into one menu item.
 */
final class DirectoryRows {
  enum Action {
    JOIN,
    INFO,
    NONE
  }

  record Row(String icon, String title, String description, Action action, String id, String hint) {}

  private DirectoryRows() {}

  static String icon(Directory.Entry e) {
    return switch (e.state()) {
      case "unavailable", "unsupported", "no_bedrock", "too_old", "maintenance" -> "GRAY_DYE";
      default ->
          switch (e.category()) {
            case "survival" -> "GRASS_BLOCK";
            case "creative" -> "DIAMOND_BLOCK";
            case "minigames" -> "FIREWORK_ROCKET";
            case "community" -> "CAMPFIRE";
            case "modded" -> "BREWING_STAND";
            default -> "COMPASS";
          };
    };
  }

  static List<Row> rows(String language, Collection<Directory.Entry> entries) {
    List<Row> rows = new ArrayList<>();
    for (var group : Directory.group(entries).entrySet())
      for (Directory.Entry e : group.getValue()) rows.add(row(language, group.getKey(), e));
    return rows;
  }

  static Row row(String language, String category, Directory.Entry e) {
    List<String> lines = new ArrayList<>();
    lines.add(Messages.text(language, "game.dir.category." + category));
    if (e.description() != null) lines.add(e.description());
    lines.add(Messages.text(language, "game.dir.state." + e.state()));
    List<String> facts = new ArrayList<>();
    if (e.players() > 0) facts.add(Messages.text(language, "game.dir.players", e.players()));
    if (!e.version().isBlank() && !e.version().equals("test"))
      facts.add(Messages.text(language, "game.dir.version", e.version()));
    if (!facts.isEmpty()) lines.add(String.join("  ·  ", facts));
    List<String> badges = new ArrayList<>();
    if (e.modded())
      badges.add(Messages.text(language, "game.dir.badge.mods", e.loader() == null ? "?" : e.loaderLabel()));
    else {
      badges.add(Messages.text(language, "game.dir.badge.java"));
      if (e.bedrock()) badges.add(Messages.text(language, "game.dir.badge.bedrock"));
    }
    lines.add(String.join("  ·  ", badges));
    Action action = e.modded() ? Action.INFO : e.joinable() ? Action.JOIN : Action.NONE;
    String hint =
        switch (action) {
          case JOIN -> Messages.text(language, "game.dir.click_join");
          case INFO -> Messages.text(language, "game.dir.click_info");
          case NONE ->
              Messages.text(language, e.state().equals("here") ? "game.dir.here" : "game.dir.disabled");
        };
    return new Row(icon(e), e.name(), String.join("\n", lines), action, e.id(), hint);
  }
}
