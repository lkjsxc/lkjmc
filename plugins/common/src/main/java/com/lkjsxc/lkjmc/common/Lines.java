package com.lkjsxc.lkjmc.common;

import java.util.*;

/** Text layout shared by menus and chat. */
public final class Lines {
  private static final int WIDTH = 38;

  private Lines() {}

  /** Greedy word wrap on code points, keeping explicit line breaks. */
  public static List<String> wrap(String text) {
    List<String> result = new ArrayList<>();
    if (text == null) return result;
    for (String line : text.split("\n")) {
      String remaining = line;
      while (remaining.codePointCount(0, remaining.length()) > WIDTH) {
        int end = remaining.offsetByCodePoints(0, WIDTH);
        int space = remaining.lastIndexOf(' ', end);
        if (space > end / 2) end = space;
        result.add(remaining.substring(0, end));
        remaining = remaining.substring(end).stripLeading();
      }
      if (!remaining.isBlank()) result.add(remaining);
    }
    return result;
  }
}
