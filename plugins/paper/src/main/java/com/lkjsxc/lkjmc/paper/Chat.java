package com.lkjsxc.lkjmc.paper;

import com.lkjsxc.lkjmc.common.ModdedCard;
import com.lkjsxc.lkjmc.common.Tone;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.event.HoverEvent;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.format.TextDecoration;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;

/**
 * Every player-visible chat line of the Paper adapter is built here so colour, symbols and layout
 * stay consistent. Mirrors the proxy's {@code Chat}: both follow {@link Tone}.
 */
public final class Chat {
  public static final TextColor BODY = TextColor.color(Tone.BODY_RGB);
  public static final TextColor MUTED = TextColor.color(Tone.MUTED_RGB);
  public static final TextColor ACCENT = TextColor.color(Tone.ACCENT_RGB);

  private Chat() {}

  public static TextColor color(Tone tone) {
    return TextColor.color(tone.rgb());
  }

  /** "lkjmc » text", or "lkjmc » ! text" for tones that carry a symbol: one chat line. */
  public static Component line(Tone tone, String text) {
    return Component.text()
        .append(Component.text(Tone.BRAND, ACCENT))
        .append(Component.text(Tone.SEPARATOR, MUTED))
        .append(Component.text(tone.prefix() + text, color(tone)))
        .build();
  }

  /** Text without the brand tag, for list rows and second lines. */
  public static Component muted(String text) {
    return Component.text(text, MUTED);
  }

  /** A heading inside a list: plain white, bold, no colour of its own. */
  public static Component heading(String text) {
    return Component.text(text, BODY, TextDecoration.BOLD);
  }

  /** Text a player can click; the underline says so without relying on colour. */
  public static Component action(String text) {
    return Component.text(text, ACCENT, TextDecoration.UNDERLINED);
  }

  /** The line above the hotbar: no brand tag, because it is always ours while it shows. */
  public static Component bar(Tone tone, String text) {
    return Component.text(tone.prefix() + text, color(tone));
  }

  /** Full-screen text for a disconnect or a refused login: title, blank line, what to do. */
  public static Component screen(String title, String body) {
    return Component.text()
        .append(Component.text(title, color(Tone.ERROR), TextDecoration.BOLD))
        .append(Component.newline())
        .append(Component.newline())
        .append(Component.text(body, BODY))
        .build();
  }

  /** A {@link ModdedCard} as chat lines: one branded headline, then indented steps. */
  public static List<Component> card(List<ModdedCard.Line> lines) {
    return lines.stream().map(Chat::cardLine).toList();
  }

  private static Component cardLine(ModdedCard.Line line) {
    if (line.head()) return line(line.tone(), line.text());
    Component text = Component.text("  " + line.text(), BODY);
    if (line.action() == null) return text;
    Component action = action(line.action());
    if (line.hover() != null) action = action.hoverEvent(HoverEvent.showText(muted(line.hover())));
    if (line.copy() != null) action = action.clickEvent(ClickEvent.copyToClipboard(line.copy()));
    if (line.url() != null) action = action.clickEvent(ClickEvent.openUrl(line.url()));
    if (line.command() != null) action = action.clickEvent(ClickEvent.runCommand(line.command()));
    return text.append(Component.text(" ")).append(action);
  }

  /** What a player reads, without colour or click actions; one string per line. */
  public static String plain(Component component) {
    return PlainTextComponentSerializer.plainText().serialize(component);
  }
}
