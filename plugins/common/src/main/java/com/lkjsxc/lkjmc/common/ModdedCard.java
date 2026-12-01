package com.lkjsxc.lkjmc.common;

import java.util.*;

/**
 * How to get into a world that needs client mods: what is needed, then three numbered steps.
 *
 * <p>The card is for Java players; Bedrock cannot join these worlds and is told so instead. Every
 * address and link is written out in the chat line itself, so nothing depends on hovering, and a
 * click only saves typing (open the page, copy the address, connect now).
 */
public final class ModdedCard {
  /**
   * One line of the card.
   *
   * @param head true for the first line, which carries the brand tag; the rest are indented
   * @param text the plain words
   * @param action the clickable words after the text, or null
   * @param hover what the click does, shown on hover as a bonus; never the only place it is said
   * @param copy text the click copies, or null
   * @param url page the click opens, or null
   * @param command command the click runs, or null
   */
  public record Line(
      boolean head,
      Tone tone,
      String text,
      String action,
      String hover,
      String copy,
      String url,
      String command) {
    static Line plain(String text) {
      return new Line(false, Tone.INFO, text, null, null, null, null, null);
    }

    /** The line as a player reads it, for tests. */
    public String plainText() {
      return (head ? "" : "  ") + text + (action == null ? "" : " " + action);
    }
  }

  private ModdedCard() {}

  public static List<Line> lines(String language, Directory.Entry e) {
    return lines(language, e, true);
  }

  /** "Minecraft 1.21.1 · NeoForge 21.1.77 · MODパック Sky Pack 1.2"; empty when nothing is known. */
  public static String needs(String language, Directory.Entry e) {
    List<String> needs = new ArrayList<>();
    if (!e.version().isBlank() && !e.version().equals("test")) needs.add("Minecraft " + e.version());
    if (e.loader() != null) needs.add(e.loaderLabel());
    if (e.modpackName() != null)
      needs.add(Messages.text(language, "game.modded.pack", e.modpackName()));
    return String.join(Tone.DOT, needs);
  }

  public static List<Line> lines(String language, Directory.Entry e, boolean canTransfer) {
    List<Line> out = new ArrayList<>();
    out.add(
        new Line(
            true,
            Tone.WARN,
            Messages.text(language, "game.modded.title", DirectoryText.name(language, e)),
            null,
            null,
            null,
            null,
            null));
    String needs = needs(language, e);
    if (!needs.isEmpty()) out.add(Line.plain(Messages.text(language, "game.modded.needs", needs)));
    if (e.modpackLink() != null)
      out.add(
          new Line(
              false,
              Tone.INFO,
              Messages.text(language, "game.modded.step.pack_link"),
              e.modpackLink(),
              Messages.text(language, "game.modded.open"),
              null,
              e.modpackLink(),
              null));
    else out.add(Line.plain(Messages.text(language, "game.modded.step.pack_ask")));
    out.add(Line.plain(Messages.text(language, "game.modded.step.launch")));
    if (e.joinAddress() != null) {
      out.add(
          new Line(
              false,
              Tone.INFO,
              Messages.text(language, "game.modded.step.address"),
              e.joinAddress(),
              Messages.text(language, "game.modded.copy"),
              e.joinAddress(),
              null,
              null));
      if (canTransfer && "direct".equals(e.connectionMode()))
        out.add(
            new Line(
                false,
                Tone.INFO,
                Messages.text(language, "game.modded.connect_lead"),
                Messages.text(language, "game.modded.connect"),
                Messages.text(language, "game.modded.connect_hover"),
                null,
                null,
                "/connect " + e.id()));
    } else out.add(Line.plain(Messages.text(language, "game.modded.step.no_address")));
    return out;
  }
}
