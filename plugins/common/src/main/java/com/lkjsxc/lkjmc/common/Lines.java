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
    return fit(text, WIDTH);
  }

  private static int fit(String text, int width) {
    int used = 0, index = 0;
    while (index < text.length()) {
      int codePoint = text.codePointAt(index);
      used += cells(codePoint);
      if (used > width) return index;
      index += Character.charCount(codePoint);
    }
    return index;
  }

  /** Width for a world's name where it stands alone: a menu item, a form title, the tab list. */
  public static final int NAME = 40;
  /** Width for a world's name inside a line that has more to say: a form button, the waiting line. */
  public static final int SHORT_NAME = 26;
  /** Width for a world's description as one chat line. */
  public static final int DESCRIPTION = 72;

  /**
   * A name or description written by someone else, safe to put on one line: line breaks and
   * control characters become spaces, and text wider than {@code width} half-width cells ends in
   * "…". Owners may name a world anything; a form button or the line above the hotbar may not grow.
   */
  public static String clip(String text, int width) {
    if (text == null) return "";
    String line = text.replaceAll("[\\s\\p{Cntrl}]+", " ").strip();
    int end = fit(line, width);
    if (end >= line.length()) return line;
    return line.substring(0, fit(line, width - 1)).stripTrailing() + "…";
  }
}
