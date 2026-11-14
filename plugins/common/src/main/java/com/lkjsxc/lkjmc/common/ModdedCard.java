package com.lkjsxc.lkjmc.common;

import java.util.*;

/** Loader instructions for either a forced proxy host or a direct server address. */
public final class ModdedCard {
  /** One line of the card. At most one of copy/url/command is set. */
  public record Line(Tone tone, String text, String hover, String copy, String url, String command) {
    static Line plain(Tone tone, String text) {
      return new Line(tone, text, null, null, null, null);
    }
  }

  private ModdedCard() {}

  public static List<Line> lines(String language, Directory.Entry e) {
    return lines(language, e, true);
  }

  public static List<Line> lines(String language, Directory.Entry e, boolean canTransfer) {
    List<Line> out = new ArrayList<>();
    out.add(Line.plain(Tone.WARN, Messages.text(language, "game.modded.title", e.name())));
    out.add(Line.plain(Tone.INFO, Messages.text(language, "game.modded.vanilla")));
    if (e.loader() != null)
      out.add(
          Line.plain(Tone.INFO, Messages.text(language, "game.modded.loader", e.loaderLabel())));
    if (!e.version().isBlank())
      out.add(Line.plain(Tone.INFO, Messages.text(language, "game.modded.version", e.version())));
    if (e.modpackName() != null)
      out.add(Line.plain(Tone.INFO, Messages.text(language, "game.modded.pack", e.modpackName())));
    if (e.modpackLink() != null)
      out.add(
          new Line(
              Tone.SUCCESS,
              Messages.text(language, "game.modded.pack_link"),
              e.modpackLink(),
              null,
              e.modpackLink(),
              null));
    if (e.joinAddress() != null) {
      out.add(
          new Line(
              Tone.SUCCESS,
              Messages.text(language, "game.modded.address", e.joinAddress()),
              Messages.text(language, "game.modded.copy"),
              e.joinAddress(),
              null,
              null));
      if (canTransfer && "direct".equals(e.connectionMode()))
        out.add(
            new Line(
                Tone.SUCCESS,
                Messages.text(language, "game.modded.connect"),
                Messages.text(language, "game.modded.connect_hover"),
                null,
                null,
                "/connect " + e.id()));
    } else out.add(Line.plain(Tone.WARN, Messages.text(language, "game.modded.no_address")));
    String steps =
        "proxy".equals(e.connectionMode()) ? "game.modded.proxy_steps" : "game.modded.steps";
    out.add(Line.plain(Tone.INFO, Messages.text(language, steps)));
    return out;
  }
}
