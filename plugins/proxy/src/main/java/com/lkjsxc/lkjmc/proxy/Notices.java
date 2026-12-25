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

  /**
   * "Survival からのメッセージ: ...": what a world said when it turned the player away, in its
   * own words. What to do next follows as the move's failure line.
   */
  static Component refused(String language, String world, Component reason) {
    return Chat.line(Tone.WARN, Messages.text(language, "game.join.message", world) + " ")
        .append(reason);
  }

  /**
   * The player was put back in the lobby because their world went away. Only what happened: the
   * lobby itself then says how to pick a world, so that is not said twice.
   */
  static Component fallback(String language, String world, Component reason) {
    Component line =
        Chat.line(
            Tone.WARN,
            world.isEmpty()
                ? Messages.text(
                    language, "text.your_server_connection_ended_returning_to_the_lobby")
                : Messages.text(language, "game.fallback.lost", world));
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
        .append(
            Component.text(
                Messages.text(language, "game.tab.here", Lines.clip(place, Lines.NAME)),
                Chat.BODY))
        .append(Component.newline())
        .append(Chat.muted(Messages.text(language, "game.tab.commands")))
        .build();
  }

  /** Which wording the waiting line uses after this many seconds. */
  static String barId(String id, long seconds) {
    return seconds >= SLOW_SECONDS && !id.equals("game.bar.moving") ? "game.bar.slow" : id;
  }

  /** The line above the hotbar while a move is in progress: one line, however long the name. */
  static Component bar(String language, String id, String world, long seconds) {
    return Chat.bar(
        Tone.WAIT,
        Messages.text(
            language,
            barId(id, seconds),
            Lines.clip(world, Lines.SHORT_NAME),
            Choices.clock(seconds)));
  }

  /**
   * Which chat line, if any, a step of a move gets. The line above the hotbar already shows every
   * step live, so chat keeps only what a player may want to read again: one line when the wait
   * will be long (the world is asleep or still starting), then the arrival or the failure.
   *
   * @param waited true when this move already has its waiting line
   */
  static boolean inChat(String phase, boolean waited) {
    return switch (phase) {
      case "waking", "preparing" -> !waited;
      case "registering", "connecting", "confirming" -> false;
      default -> true;
    };
  }

  /** Arrival: a short fixed title with the world's name under it, so a long name still fits. */
  static net.kyori.adventure.title.Title arrived(String language, String world) {
    return net.kyori.adventure.title.Title.title(
        Component.text(
            Messages.text(language, "game.title.arrived"),
            Chat.color(Tone.SUCCESS),
            net.kyori.adventure.text.format.TextDecoration.BOLD),
        Component.text(Lines.clip(world, Lines.NAME), Chat.BODY),
        net.kyori.adventure.title.Title.Times.times(
            java.time.Duration.ofMillis(300),
            java.time.Duration.ofSeconds(2),
            java.time.Duration.ofMillis(600)));
  }

  /**
   * The directory as chat lines.
   *
   * @param clickable false for Bedrock, which has no chat clicks or hover: names are then plain
   *     and the last line says what to type
   */
  static List<Component> worldList(
      String language, String district, Directory.Shown shown, boolean clickable) {
    List<Component> out = new ArrayList<>();
    List<Directory.Entry> entries = shown.entries();
    List<Component> hidden =
        DirectoryText.hidden(language, shown, !clickable).stream()
            .map(line -> (Component) Chat.muted("  " + line))
            .toList();
    if (entries.isEmpty()) {
      out.add(Chat.line(Tone.INFO, DirectoryText.empty(language, district, shown, !clickable)));
      out.addAll(hidden);
      return out;
    }
    out.add(Chat.line(Tone.INFO, DirectoryForm.title(language, district)));
    var groups = Directory.group(entries);
    for (var group : groups.entrySet()) {
      if (groups.size() > 1)
        out.add(
            Chat.heading("  " + Messages.text(language, "game.dir.category." + group.getKey())));
      for (Directory.Entry w : group.getValue()) {
        boolean acts = clickable && (w.joinable() || w.state().equals("modded"));
        Component name =
            acts
                ? Chat.action(DirectoryText.name(language, w))
                    .clickEvent(ClickEvent.runCommand(w.directoryCommand()))
                    .hoverEvent(
                        HoverEvent.showText(
                            Chat.muted(
                                w.modded()
                                    ? Messages.text(language, "game.dir.click_info")
                                    : DirectoryText.joinHint(language, w))))
                : Component.text(DirectoryText.name(language, w), Chat.BODY);
        out.add(
            Component.text("    ")
                .append(name)
                .append(Chat.muted("  " + DirectoryText.summary(language, w))));
        String note = DirectoryText.supersededNote(language, w);
        if (note != null) out.add(Chat.muted("      " + note));
        String description = DirectoryText.description(language, w);
        if (description != null)
          out.add(Chat.muted("      " + Lines.clip(description, Lines.DESCRIPTION)));
      }
    }
    out.addAll(hidden);
    out.add(
        Chat.muted(
            "  "
                + Messages.text(
                    language, clickable ? "game.worlds.footer_click" : "game.worlds.footer_type")));
    return out;
  }
}
