package com.lkjsxc.lkjmc.common;

import java.util.*;

/**
 * The player's guide: a few short pages that say how to pick a world, what the worlds are, how to
 * get around and, last, whose server this is. The Paper adapter opens it as a book; everywhere else
 * it is chat lines, so the words are decided once here.
 */
public final class Guide {
  /** One page: a heading, plain sentences, and the commands it mentions (each can be clicked). */
  public record Page(String title, List<String> lines, List<String> commands) {}

  private static final List<String> PAGES = List.of("worlds", "smp", "friends", "help", "about");
  /** For a world without the lkjmc adapter, where the menu and the people commands do not exist. */
  private static final List<String> PLAIN_PAGES = List.of("worlds", "smp", "lobby", "about");
  private static final Map<String, List<String>> COMMANDS =
      Map.of(
          "about", List.of(),
          "worlds", List.of("/worlds", "/hub"),
          "smp", List.of(),
          "friends", List.of("/lkjmc people"),
          "help", List.of("/menu", "/lkjmc help", "/lkjmc language"),
          "lobby", List.of("/hub"));

  private Guide() {}

  /**
   * @param adapter whether the player's world has the lkjmc adapter, so that every command the
   *     guide offers works where they stand
   */
  public static List<Page> pages(String language, boolean adapter) {
    List<Page> out = new ArrayList<>();
    for (String id : adapter ? PAGES : PLAIN_PAGES)
      out.add(
          new Page(
              Messages.text(language, "game.guide." + id + ".title"),
              List.of(Messages.text(language, "game.guide." + id + ".text").split("\n")),
              COMMANDS.get(id)));
    return List.copyOf(out);
  }
}
