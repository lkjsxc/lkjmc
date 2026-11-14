package com.lkjsxc.lkjmc.paper;

import com.lkjsxc.lkjmc.common.Tone;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.format.TextDecoration;

/** Every player-visible proxy line is built here so colour, symbols and layout stay consistent. */
public final class Chat {
  private static final TextColor BODY = TextColor.color(0xF2F2F5);

  private Chat() {}

  public static TextColor color(Tone tone) {
    return TextColor.color(tone.rgb());
  }

  /** "lkjmc » ✔ text": one chat line. */
  public static Component line(Tone tone, String text) {
    return Component.text()
        .append(Component.text(Tone.BRAND, TextColor.color(Tone.BRAND_RGB), TextDecoration.BOLD))
        .append(Component.text(" » ", TextColor.color(Tone.MUTED_RGB)))
        .append(Component.text(tone.symbol() + " ", color(tone), TextDecoration.BOLD))
        .append(Component.text(text, tone == Tone.INFO ? BODY : color(tone)))
        .build();
  }

  /** Text without the brand tag, for list rows and help. */
  public static Component muted(String text) {
    return Component.text(text, TextColor.color(Tone.MUTED_RGB));
  }

  public static Component bar(Tone tone, String text) {
    return Component.text(tone.symbol() + " " + text, color(tone));
  }

  /** Full-screen text for a disconnect or a refused login: title, blank line, what happened. */
  public static Component screen(String title, String body) {
    return Component.text()
        .append(Component.text(title, color(Tone.ERROR), TextDecoration.BOLD))
        .append(Component.newline())
        .append(Component.newline())
        .append(Component.text(body, NamedTextColor.WHITE))
        .build();
  }

  /** Sends a {@link com.lkjsxc.lkjmc.common.ModdedCard} with copy, link and command actions. */
  public static void card(org.bukkit.entity.Player player, java.util.List<com.lkjsxc.lkjmc.common.ModdedCard.Line> lines) {
    for (var line : lines) {
      Component text = line(line.tone(), line.text());
      if (line.hover() != null)
        text = text.hoverEvent(net.kyori.adventure.text.event.HoverEvent.showText(Component.text(line.hover())));
      if (line.copy() != null) text = text.clickEvent(net.kyori.adventure.text.event.ClickEvent.copyToClipboard(line.copy()));
      if (line.url() != null) text = text.clickEvent(net.kyori.adventure.text.event.ClickEvent.openUrl(line.url()));
      if (line.command() != null) text = text.clickEvent(net.kyori.adventure.text.event.ClickEvent.runCommand(line.command()));
      player.sendMessage(text);
    }
  }
}
