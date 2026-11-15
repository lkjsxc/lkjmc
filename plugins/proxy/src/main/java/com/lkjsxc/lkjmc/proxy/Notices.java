package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonElement;
import com.lkjsxc.lkjmc.common.*;
import java.util.*;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.event.HoverEvent;

/**
 * Everything the proxy shows that is more than one chat line: disconnect screens, the chat form of
 * the server directory, the fallback notice, the tab list. Kept free of proxy state so each can be
 * rendered to plain text in a test and read the way a player reads it.
 */
final class Notices {
  /** After this long a wake-up is slower than usual and the player is told so. */
  static final long SLOW_SECONDS = 150;

  private Notices() {}

  /**
   * A full-screen notice: title, blank line, what to do.
   *
   * @param language the player's language, or null when it is not known yet; then the notice is
   *     written in every language, the default one last and muted
   */
  static Component screen(String language, String titleId, SystemMessage message) {
    if (language != null)
      return Chat.screen(Messages.text(language, titleId), Messages.render(language, message));
    // Not known yet: every language, the default one last so the others are read first.
    List<String> codes = new ArrayList<>();
    for (JsonElement item : Messages.languages())
      codes.add(item.getAsJsonObject().get("code").getAsString());
    String fallback = Messages.defaultLanguage();
    if (codes.remove(fallback)) codes.add(fallback);
    Component out =
        Chat.screen(Messages.text(codes.get(0), titleId), Messages.render(codes.get(0), message));
    for (String code : codes.subList(1, codes.size()))
      out =
          out.append(Component.newline())
              .append(Component.newline())
              .append(
                  Chat.muted(
                      Messages.text(code, titleId) + ": " + Messages.render(code, message)));
    return out;
  }

  /** An admin removed the player: say so, give the reason as written, or where to ask. */
  static Component kicked(String language, String reason) {
    return Chat.screen(
        Messages.text(language, "game.screen.kicked"),
        reason == null || reason.isBlank()
            ? Messages.text(language, "game.screen.kicked_ask")
            : Messages.text(language, "game.screen.kicked_reason", reason.strip()));
  }

  /** "Survival からのメッセージ: ..." or, without one, "Survival に接続を断られました。" */
  static Component refused(String language, String world, Component reason) {
    if (reason == null)
      return Chat.line(Tone.WARN, Messages.text(language, "game.join.refused", world));
    return Chat.line(Tone.WARN, Messages.text(language, "game.join.message", world) + " ")
        .append(reason);
  }

  /** The player was put back in the lobby because their world went away. */
  static Component fallback(String language, String world, Component reason) {
    Component line =
        Chat.line(
            Tone.WARN,
            Messages.text(language, "text.your_server_connection_ended_returning_to_the_lobby"));
    if (reason == null || world.isEmpty()) return line;
    return line.append(Component.newline())
        .append(Chat.muted("  " + Messages.text(language, "game.join.message", world) + " "))
        .append(reason);
  }

  static Component tabHeader() {
    return Component.text(Tone.BRAND, Chat.ACCENT);
  }

  static Component tabFooter(String language, String place) {
    return Component.text()
        .append(Component.text(Messages.text(language, "game.tab.here", place), Chat.BODY))
        .append(Component.newline())
        .append(Chat.muted(Messages.text(language, "game.tab.commands")))
        .build();
  }

  /** Which wording the waiting line uses after this many seconds. */
  static String barId(String id, long seconds) {
    return seconds >= SLOW_SECONDS && !id.equals("game.bar.moving") ? "game.bar.slow" : id;
  }

  /**
   * The directory as chat lines.
   *
   * @param clickable false for Bedrock, which has no chat clicks or hover: names are then plain
   *     and the last line says what to type
   */
  static List<Component> worldList(
      String language, String district, Collection<Directory.Entry> entries, boolean clickable) {
    List<Component> out = new ArrayList<>();
    if (entries.isEmpty()) {
      out.add(
          Chat.line(
              Tone.INFO,
              district == null
                  ? Messages.text(language, "game.worlds.empty")
                  : Messages.text(language, "game.dir.empty")
                      + " "
                      + Messages.text(language, "game.dir.empty_hint")));
      return out;
    }
    out.add(
        Chat.line(
            Tone.INFO,
            district == null
                ? Messages.text(language, "game.worlds.header")
                : DirectoryForm.title(language, district)));
    var groups = Directory.group(entries);
    for (var group : groups.entrySet()) {
      if (groups.size() > 1)
        out.add(
            Chat.heading("  " + Messages.text(language, "game.dir.category." + group.getKey())));
      for (Directory.Entry w : group.getValue()) {
        boolean acts = clickable && (w.joinable() || w.modded());
        Component name =
            acts
                ? Chat.action(w.name())
                    .clickEvent(ClickEvent.runCommand(w.directoryCommand()))
                    .hoverEvent(
                        HoverEvent.showText(
                            Chat.muted(
                                w.modded()
                                    ? Messages.text(language, "game.dir.click_info")
                                    : Messages.text(language, "game.worlds.hover", w.name()))))
                : Component.text(w.name(), Chat.BODY);
        out.add(
            Component.text("    ")
                .append(name)
                .append(Chat.muted("  " + DirectoryText.summary(language, w))));
        if (w.description() != null && !w.description().isBlank())
          out.add(Chat.muted("      " + w.description()));
      }
    }
    out.add(
        Chat.muted(
            "  "
                + Messages.text(
                    language, clickable ? "game.worlds.footer_click" : "game.worlds.footer_type")));
    return out;
  }
}
