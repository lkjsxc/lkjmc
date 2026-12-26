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

  /** "lkjsxc.com » text", or "lkjsxc.com » ! text" for tones that carry a symbol: one chat line. */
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

  /** The guide as chat lines: a heading and its sentences per page; commands can be clicked. */
  public static java.util.List<Component> guide(java.util.List<com.lkjsxc.lkjmc.common.Guide.Page> pages) {
    java.util.List<Component> out = new java.util.ArrayList<>();
    for (var page : pages) {
      out.add(heading(page.title()));
      for (String line : page.lines()) out.add(Component.text("  " + line, BODY));
      if (!page.commands().isEmpty()) out.add(Component.text("  ").append(commands(page.commands(), ACCENT)));
    }
    return out;
  }

  private static Component commands(java.util.List<String> commands, TextColor color) {
    Component line = Component.empty();
    for (String command : commands) {
      if (!line.equals(Component.empty())) line = line.append(Component.text("  "));
      line =
          line.append(
              Component.text(command, color, TextDecoration.UNDERLINED)
                  .clickEvent(ClickEvent.runCommand(command)));
    }
    return line;
  }

  /** The guide as a written book. Dark text, because a page is light, unlike the chat. */
  public static net.kyori.adventure.inventory.Book book(
      String title, java.util.List<com.lkjsxc.lkjmc.common.Guide.Page> pages) {
    java.util.List<Component> out = new java.util.ArrayList<>();
    TextColor ink = net.kyori.adventure.text.format.NamedTextColor.BLACK;
    TextColor link = net.kyori.adventure.text.format.NamedTextColor.DARK_BLUE;
    for (var page : pages) {
      Component body = Component.text(page.title(), ink, TextDecoration.BOLD);
      for (String line : page.lines())
        body =
            body.append(
                Component.text("\n\n" + line, ink).decoration(TextDecoration.BOLD, false));
      for (String command : page.commands())
        body =
            body.append(Component.text("\n").decoration(TextDecoration.BOLD, false))
                .append(
                    commands(java.util.List.of(command), link)
                        .decoration(TextDecoration.BOLD, false));
      out.add(body);
    }
    return net.kyori.adventure.inventory.Book.book(
        Component.text(title), Component.text(Tone.BRAND), out);
  }
}
