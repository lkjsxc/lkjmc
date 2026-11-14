package com.lkjsxc.lkjmc.common;

import java.util.*;

/** Resolves what a player typed (a name, a part of a name, or an ID) to one destination. */
public final class Choices {
  public record Choice(String id, String name) {}

  public record Match(Kind kind, List<Choice> choices) {
    public enum Kind {
      FOUND,
      AMBIGUOUS,
      NONE
    }

    public Choice found() {
      return choices.get(0);
    }
  }

  private Choices() {}

  /** Exact id, exact name, unique name prefix, then unique name fragment; case and width insensitive. */
  public static Match resolve(String query, Collection<Choice> all) {
    String needle = fold(query);
    if (needle.isEmpty()) return new Match(Match.Kind.NONE, List.of());
    for (Choice c : all)
      if (c.id().equalsIgnoreCase(query.trim())) return new Match(Match.Kind.FOUND, List.of(c));
    for (List<Choice> level :
        List.of(
            filter(all, n -> n.equals(needle)),
            filter(all, n -> n.startsWith(needle)),
            filter(all, n -> n.contains(needle)))) {
      if (level.size() == 1) return new Match(Match.Kind.FOUND, level);
      if (level.size() > 1) return new Match(Match.Kind.AMBIGUOUS, level);
    }
    return new Match(Match.Kind.NONE, List.of());
  }

  /**
   * Tab completion for a command whose argument is a world name. Velocity replaces only the last
   * typed word, so the first word is completed with spaces written as "_" and later words one at a
   * time.
   */
  public static List<String> complete(String[] args, Collection<Choice> all, int limit) {
    String needle = fold(String.join(" ", args));
    Set<String> out = new TreeSet<>(String.CASE_INSENSITIVE_ORDER);
    for (Choice c : all) {
      String name = fold(c.name());
      if (args.length <= 1) {
        if (name.startsWith(needle) || needle.length() > 1 && name.contains(needle))
          out.add(c.name().strip().replaceAll("\\s+", "_"));
      } else if (name.startsWith(needle)) {
        String[] words = c.name().strip().split("\\s+");
        if (args.length - 1 < words.length) out.add(words[args.length - 1]);
      }
    }
    List<String> list = new ArrayList<>(out);
    return list.size() > limit ? list.subList(0, limit) : list;
  }

  private static List<Choice> filter(Collection<Choice> all, java.util.function.Predicate<String> p) {
    List<Choice> out = new ArrayList<>();
    for (Choice c : all) if (p.test(fold(c.name()))) out.add(c);
    return out;
  }

  static String fold(String text) {
    return java.text.Normalizer.normalize(text == null ? "" : text, java.text.Normalizer.Form.NFKC)
        .replace('_', ' ')
        .strip()
        .replaceAll("\\s+", " ")
        .toLowerCase(Locale.ROOT);
  }

  /** "0:07", "1:25": waiting time shown next to a progress message. */
  public static String clock(long seconds) {
    long s = Math.max(0, seconds);
    return (s / 60) + ":" + String.format("%02d", s % 60);
  }
}
