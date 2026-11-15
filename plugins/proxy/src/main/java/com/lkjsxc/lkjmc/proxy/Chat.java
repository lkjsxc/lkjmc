package com.lkjsxc.lkjmc.proxy;

import com.lkjsxc.lkjmc.common.Tone;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.format.TextDecoration;

/** Every player-visible proxy line is built here so colour, symbols and layout stay consistent. */
final class Chat {
  private static final TextColor BODY = TextColor.color(0xF2F2F5);

  private Chat() {}

  static TextColor color(Tone tone) {
    return TextColor.color(tone.rgb());
  }

  /** "lkjmc » ✔ text": one chat line. */
  static Component line(Tone tone, String text) {
    return Component.text()
        .append(Component.text(Tone.BRAND, TextColor.color(Tone.BRAND_RGB), TextDecoration.BOLD))
        .append(Component.text(" » ", TextColor.color(Tone.MUTED_RGB)))
        .append(Component.text(tone.symbol() + " ", color(tone), TextDecoration.BOLD))
        .append(Component.text(text, tone == Tone.INFO ? BODY : color(tone)))
        .build();
  }

  /** Text without the brand tag, for list rows and help. */
  static Component muted(String text) {
    return Component.text(text, TextColor.color(Tone.MUTED_RGB));
  }

  static Component bar(Tone tone, String text) {
    return Component.text(tone.symbol() + " " + text, color(tone));
  }

  /** Full-screen text for a disconnect or a refused login: title, blank line, what happened. */
  static Component screen(String title, String body) {
    return Component.text()
        .append(Component.text(title, color(Tone.ERROR), TextDecoration.BOLD))
        .append(Component.newline())
        .append(Component.newline())
        .append(Component.text(body, NamedTextColor.WHITE))
        .build();
  }
}
