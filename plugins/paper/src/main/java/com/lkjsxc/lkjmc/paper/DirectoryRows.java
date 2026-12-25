package com.lkjsxc.lkjmc.paper;

import com.lkjsxc.lkjmc.common.Directory;
import com.lkjsxc.lkjmc.common.DirectoryText;
import com.lkjsxc.lkjmc.common.Messages;
import java.util.*;

/**
 * The server directory as plain rows (no Bukkit types), so the wording, badges and ordering can be
 * tested without a server. {@link GameMenus} turns each row into one menu item.
 *
 * <p>A row reads top to bottom as a player's questions: can I get in (state), what is it
 * (description), who is there and which version, which edition, and last what a click does. A row
 * that cannot be entered ends with the reason and the next step instead.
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
    if (!e.joinable() && !Set.of("modded", "here").contains(e.state())) return "GRAY_DYE";
    return switch (e.category()) {
      case "survival" -> "GRASS_BLOCK";
      case "creative" -> "DIAMOND_BLOCK";
      case "minigames" -> "FIREWORK_ROCKET";
      case "community" -> "CAMPFIRE";
      case "modded" -> "BREWING_STAND";
      default -> "COMPASS";
    };
  }

  /**
   * @param showCategory true in the full list, where rows of several categories share one menu;
   *     false at a lectern, whose title already names the district
   */
  static List<Row> rows(String language, Collection<Directory.Entry> entries, boolean showCategory) {
    List<Row> rows = new ArrayList<>();
    for (var group : Directory.group(entries).entrySet())
      for (Directory.Entry e : group.getValue())
        rows.add(row(language, showCategory ? group.getKey() : null, e));
    return rows;
  }

  static Row row(String language, String category, Directory.Entry e) {
    List<String> lines = new ArrayList<>();
    lines.add(DirectoryText.state(language, e));
    String note = DirectoryText.supersededNote(language, e);
    if (note != null) lines.add(note);
    String description = DirectoryText.description(language, e);
    if (description != null) lines.add(description);
    String facts = DirectoryText.facts(language, e);
    if (!facts.isEmpty()) lines.add(facts);
    String editions = DirectoryText.editions(language, e);
    lines.add(
        category == null
            ? editions
            : Messages.text(language, "game.dir.category." + category)
                + com.lkjsxc.lkjmc.common.Tone.DOT
                + editions);
    Action action = e.state().equals("modded") ? Action.INFO : e.joinable() ? Action.JOIN : Action.NONE;
    String hint =
        switch (action) {
          case JOIN -> DirectoryText.joinHint(language, e);
          case INFO -> Messages.text(language, "game.dir.click_info");
          // The Paper menu is only shown to Java players; Bedrock gets the proxy's form.
          case NONE -> DirectoryText.blocked(language, e, false, null);
        };
    return new Row(
        icon(e),
        com.lkjsxc.lkjmc.common.Lines.clip(
            DirectoryText.name(language, e), com.lkjsxc.lkjmc.common.Lines.NAME),
        String.join("\n", lines),
        action,
        e.id(),
        hint);
  }
}
