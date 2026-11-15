package com.lkjsxc.lkjmc.common;

import java.util.*;

/** Text layout shared by menus and chat. */
public final class Lines {
  /** Line width in half-width cells; a kana or kanji takes two. */
  private static final int WIDTH = 38;
  /** Characters that must not start a line in Japanese text. */
  private static final String NO_LINE_START = "。、」）！？…・";

  private Lines() {}

  /** Two for full-width characters (kana, kanji, full-width forms), one for everything else. */
  static int cells(int codePoint) {
    return codePoint >= 0x1100
            && (codePoint <= 0x115F
                || codePoint >= 0x2E80 && codePoint <= 0xA4CF
                || codePoint >= 0xAC00 && codePoint <= 0xD7A3
                || codePoint >= 0xF900 && codePoint <= 0xFAFF
                || codePoint >= 0xFE30 && codePoint <= 0xFE4F
                || codePoint >= 0xFF00 && codePoint <= 0xFF60
                || codePoint >= 0xFFE0 && codePoint <= 0xFFE6
                || codePoint >= 0x20000 && codePoint <= 0x3FFFD)
        ? 2
        : 1;
  }

  /**
   * Greedy wrap that keeps explicit line breaks. Latin text breaks at spaces; Japanese text, which
   * has none, breaks between characters but never leaves closing punctuation at a line start.
   */
  public static List<String> wrap(String text) {
    List<String> result = new ArrayList<>();
    if (text == null) return result;
    for (String line : text.split("\n")) {
      String remaining = line;
      while (true) {
        int end = fit(remaining);
        if (end >= remaining.length()) break;
        int space = remaining.lastIndexOf(' ', end);
        if (space > end / 2) end = space;
        else
          while (end < remaining.length()
              && NO_LINE_START.indexOf(remaining.codePointAt(end)) >= 0)
            end += Character.charCount(remaining.codePointAt(end));
        result.add(remaining.substring(0, end).stripTrailing());
        remaining = remaining.substring(end).stripLeading();
      }
      if (!remaining.isBlank()) result.add(remaining);
    }
    return result;
  }

  /** Index just past the last character that still fits on one line. */
  private static int fit(String text) {
    int used = 0, index = 0;
    while (index < text.length()) {
      int codePoint = text.codePointAt(index);
      used += cells(codePoint);
      if (used > WIDTH) return index;
      index += Character.charCount(codePoint);
    }
    return index;
  }
}
