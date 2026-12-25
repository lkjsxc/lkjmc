package com.lkjsxc.lkjmc.common;

import java.util.*;

/**
 * The words for one world, shared by every surface that lists worlds: the chest menu, the chat
 * list and the Bedrock form. A world therefore reads the same wherever a player meets it.
 */
public final class DirectoryText {
  private DirectoryText() {}

  /**
   * The name a player reads: "lkjmcsmp（旧）" for the old server that shares its stored name with
   * the official one, else the stored name. Commands still match the stored name.
   */
  public static String name(String language, Directory.Entry e) {
    return e.superseded() ? Messages.text(language, "game.dir.superseded_name", e.name()) : e.name();
  }

  /** Why the old server is listed beside the official one of the same name; null otherwise. */
  public static String supersededNote(String language, Directory.Entry e) {
    return e.superseded() ? Messages.text(language, "game.dir.superseded_note", e.name()) : null;
  }

  /**
   * What this world is, in one line: its own description, else for the official world the built-in
   * one, since "lkjmcsmp" alone does not say it is survival. Null when nobody has described it.
   */
  public static String description(String language, Directory.Entry e) {
    if (e.description() != null && !e.description().isBlank()) return e.description().strip();
    return e.official() ? Messages.text(language, "game.dir.official_description") : null;
  }

  /** Muted lines under a list saying what it leaves out and where to find it; often empty. */
  public static List<String> hidden(String language, Directory.Shown shown, boolean bedrock) {
    List<String> lines = new ArrayList<>();
    if (shown.official() != null)
      lines.add(
          Messages.text(
              language,
              "game.dir.hidden_official",
              name(language, shown.official()),
              state(language, shown.official())));
    if (shown.closed() > 0)
      lines.add(Messages.text(language, "game.dir.hidden_closed", shown.closed()));
    // Bedrock can never enter these, so pointing at them would only disappoint.
    if (shown.modded() > 0 && !bedrock)
      lines.add(Messages.text(language, "game.dir.hidden_modded", shown.modded()));
    return lines;
  }

  /** What an empty list says; worlds that are only closed are not the same as no worlds. */
  public static String empty(
      String language, String district, Directory.Shown shown, boolean bedrock) {
    return Messages.text(
        language,
        bedrock && "modded".equals(district)
            ? "game.worlds.empty_modded_bedrock"
            : shown.official() != null || shown.closed() > 0
                ? "game.worlds.empty_closed"
                : district == null ? "game.worlds.empty" : "game.worlds.empty_district");
  }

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
    if (e.modded() && bedrock)
      return Messages.text(language, "game.modded.bedrock", name(language, e));
    if (e.state().equals("modded")) return null;
    return switch (e.state()) {
      case "here" -> Messages.text(language, "game.go.already_here", name(language, e));
      case "too_old" ->
          e.minVersion() != null && have != null
              ? Messages.text(language, "game.version.too_old", e.minVersion(), have)
              : Messages.text(language, "game.blocked.too_old", name(language, e));
      case "unsupported" ->
          e.directAddress() != null
              ? Messages.text(
                  language, "game.blocked.unsupported_address", name(language, e), e.directAddress())
              : Messages.text(language, "game.blocked.unsupported", name(language, e));
      case "maintenance", "provisioning", "no_bedrock", "starting", "society" ->
          Messages.text(language, "game.blocked." + e.state(), name(language, e));
      default -> Messages.text(language, "game.blocked.unavailable", name(language, e));
    };
  }
}
