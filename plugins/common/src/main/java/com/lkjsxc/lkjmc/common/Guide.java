package com.lkjsxc.lkjmc.common;

import java.util.*;

/**
 * The player's guide: a few short pages that say whose server this is, what the worlds are and how
 * to get around. The Paper adapter opens it as a book; everywhere else it is chat lines, so the
 * words are decided once here.
 */
public final class Guide {
  /** One page: a heading, plain sentences, and the commands it mentions (each can be clicked). */
  public record Page(String title, List<String> lines, List<String> commands) {}

  private static final List<String> PAGES = List.of("about", "worlds", "smp", "friends", "help");
  private static final Map<String, List<String>> COMMANDS =
      Map.of(
          "about", List.of(),
          "worlds", List.of("/worlds", "/hub"),
          "smp", List.of(),
          "friends", List.of("/lkjmc people"),
          "help", List.of("/menu", "/lkjmc help", "/lkjmc language"));

  private Guide() {}

  public static List<Page> pages(String language) {
    List<Page> out = new ArrayList<>();
    for (String id : PAGES)
      out.add(
          new Page(
              Messages.text(language, "game.guide." + id + ".title"),
              List.of(Messages.text(language, "game.guide." + id + ".text").split("\n")),
              COMMANDS.get(id)));
    return List.copyOf(out);
  }
}
