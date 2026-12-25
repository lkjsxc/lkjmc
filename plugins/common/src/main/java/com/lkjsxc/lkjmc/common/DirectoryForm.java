package com.lkjsxc.lkjmc.common;

import java.util.*;

/**
 * The server directory for Bedrock players, as a plain button form.
 *
 * <p>A chest menu keeps its details in item tooltips, which a touch screen shows poorly, and chat
 * click actions do not exist on Bedrock. A form puts the state on the button itself, and choosing
 * a world that cannot be entered opens a second form that says why and offers the way back.
 *
 * <p>This class only decides the words and the buttons; the proxy sends it through Floodgate.
 */
public final class DirectoryForm {
  public enum Kind {
    /** Start moving to the world. */
    JOIN,
    /** Explain why the world cannot be entered. */
    DETAIL,
    /** Return to the list. */
    BACK,
    CLOSE
  }

  /** One button; {@code id} is the world for JOIN and DETAIL, else null. */
  public record Button(String label, Kind kind, String id) {}

  public record Form(String title, String content, List<Button> buttons) {
    /** The form as a player reads it top to bottom, for tests and logs. */
    public String plain() {
      StringBuilder out = new StringBuilder("# ").append(title).append('\n');
      if (!content.isEmpty()) out.append(content).append('\n');
      for (Button b : buttons) out.append("[").append(b.label().replace("\n", " / ")).append("]\n");
      return out.toString();
    }
  }

  private DirectoryForm() {}

  public static String title(String language, String district) {
    return Messages.text(
        language, district == null ? "game.dir.title" : "game.dir.category." + district);
  }

  /** The list: one button per world with its state on the second line, then Close. */
  public static Form list(String language, String district, Directory.Shown shown) {
    List<Button> buttons = new ArrayList<>();
    boolean asleep = false;
    for (var group : Directory.group(shown.entries()).entrySet())
      for (Directory.Entry e : group.getValue()) {
        asleep |= e.joinable() && e.state().equals("asleep");
        // Two short lines: a Bedrock button does not grow with its text.
        buttons.add(
            new Button(
                Lines.clip(DirectoryText.name(language, e), Lines.SHORT_NAME) + "\n" + DirectoryText.summary(language, e),
                e.joinable() ? Kind.JOIN : Kind.DETAIL,
                e.id()));
      }
    String content;
    if (buttons.isEmpty())
      content = DirectoryText.empty(language, district, shown, true);
    else
      content =
          Messages.text(language, "game.form.pick")
              + (asleep ? "\n" + Messages.text(language, "game.form.pick_asleep") : "");
    for (String line : DirectoryText.hidden(language, shown, true)) content += "\n" + line;
    buttons.add(new Button(Messages.text(language, "game.form.close"), Kind.CLOSE, null));
    return new Form(title(language, district), content, List.copyOf(buttons));
  }

  /** Why one world cannot be entered from Bedrock right now, with the way back to the list. */
  public static Form detail(String language, Directory.Entry e, String have) {
    List<String> lines = new ArrayList<>();
    String blocked = DirectoryText.blocked(language, e, true, have);
    lines.add(blocked == null ? DirectoryText.state(language, e) : blocked);
    String note = DirectoryText.supersededNote(language, e);
    if (note != null) lines.add(note);
    String description = DirectoryText.description(language, e);
    if (description != null) lines.add(description);
    String facts = DirectoryText.facts(language, e);
    if (!facts.isEmpty()) lines.add(facts);
    return new Form(
        Lines.clip(DirectoryText.name(language, e), Lines.NAME),
        String.join("\n\n", lines),
        List.of(
            new Button(Messages.text(language, "game.form.back"), Kind.BACK, null),
            new Button(Messages.text(language, "game.form.close"), Kind.CLOSE, null)));
  }
}
