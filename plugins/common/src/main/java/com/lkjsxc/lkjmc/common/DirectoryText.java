package com.lkjsxc.lkjmc.common;

import java.util.*;

/**
 * The words for one world, shared by every surface that lists worlds: the chest menu, the chat
 * list and the Bedrock form. A world therefore reads the same wherever a player meets it.
 */
public final class DirectoryText {
  private DirectoryText() {}

  /** "眠っています": the short state. */
  public static String state(String language, Directory.Entry e) {
    return Messages.text(language, "game.dir.state." + e.state());
  }

  /** "3人 · Minecraft 1.21.4"; empty when there is nothing to say. */
  public static String facts(String language, Directory.Entry e) {
    List<String> facts = new ArrayList<>();
    if (e.players() > 0) facts.add(Messages.text(language, "game.dir.players", e.players()));
    if (!e.version().isBlank() && !e.version().equals("test"))
      facts.add(Messages.text(language, "game.dir.version", e.version()));
    return String.join(Tone.DOT, facts);
  }

  /** "眠っています · 3人": the state and who is playing, for one-line rows and form buttons. */
  public static String summary(String language, Directory.Entry e) {
    String state = state(language, e);
    return e.players() > 0
        ? state + Tone.DOT + Messages.text(language, "game.dir.players", e.players())
        : state;
  }

  /** "Java版 · 統合版", "Java版", or what a modded world needs; never empty. */
  public static String editions(String language, Directory.Entry e) {
    if (e.modded() && e.loader() != null)
      return Messages.text(language, "game.dir.badge.mods", e.loaderLabel());
    String java = Messages.text(language, "game.dir.badge.java");
    return e.bedrock() && !e.modded()
        ? java + Tone.DOT + Messages.text(language, "game.dir.badge.bedrock")
        : java;
  }

  /** What choosing a world that can be entered does: join, wake and join, or join once started. */
  public static String joinHint(String language, Directory.Entry e) {
    return Messages.text(
        language,
        switch (e.state()) {
          case "asleep" -> "game.dir.click_wake";
          case "starting" -> "game.dir.click_starting";
          default -> "game.dir.click_join";
        });
  }

  /**
   * One or two sentences saying why this world cannot be entered now and what to do instead; null
   * when it can be entered, or is modded and the player's edition can use the instructions.
   *
   * @param have the player's Minecraft version when known, else null
   */
  public static String blocked(String language, Directory.Entry e, boolean bedrock, String have) {
    if (e.joinable()) return null;
    if (e.modded())
      return bedrock ? Messages.text(language, "game.modded.bedrock", e.name()) : null;
    return switch (e.state()) {
      case "here" -> Messages.text(language, "game.go.already_here", e.name());
      case "too_old" ->
          e.minVersion() != null && have != null
              ? Messages.text(language, "game.version.too_old", e.minVersion(), have)
              : Messages.text(language, "game.blocked.too_old", e.name());
      case "unsupported" ->
          e.directAddress() != null
              ? Messages.text(
                  language, "game.blocked.unsupported_address", e.name(), e.directAddress())
              : Messages.text(language, "game.blocked.unsupported", e.name());
      case "maintenance", "provisioning", "no_bedrock", "starting" ->
          Messages.text(language, "game.blocked." + e.state(), e.name());
      default -> Messages.text(language, "game.blocked.unavailable", e.name());
    };
  }
}
