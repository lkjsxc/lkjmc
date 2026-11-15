package com.lkjsxc.lkjmc.paper;

import com.lkjsxc.lkjmc.common.Lines;
import com.lkjsxc.lkjmc.common.Tone;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.format.TextDecoration;
import org.bukkit.Material;
import org.bukkit.inventory.ItemStack;

/**
 * One look for every menu. An item's name is in the accent colour when clicking it does something,
 * white when it only informs, and grey when it is not available. Its last line, set off by a blank
 * line, always says what a click does ("→ ...") or why it does nothing ("× ..."), so neither the
 * colour nor the icon is the only signal. Chat uses the same tones.
 */
public final class MenuStyle {
  /** What a menu item does when clicked. */
  public enum Kind {
    ACTION,
    INFO,
    DISABLED
  }

  public static final TextColor ACTION = TextColor.color(Tone.ACTION_RGB);
  public static final TextColor MUTED = TextColor.color(Tone.MUTED_RGB);
  public static final TextColor DIM = TextColor.color(Tone.DIM_RGB);
  private static final TextColor TEXT = TextColor.color(Tone.BODY_RGB);

  private MenuStyle() {}

  public static Component title(String text) {
    return Component.text(text, ACTION, TextDecoration.BOLD);
  }

  /** Disabled items use the gray dye as their icon; that is the one convention for "not now". */
  public static Kind kind(Material icon, boolean hasAction) {
    return hasAction ? Kind.ACTION : icon == Material.GRAY_DYE ? Kind.DISABLED : Kind.INFO;
  }

  public static Component name(String text, Kind kind) {
    TextColor color =
        switch (kind) {
          case ACTION -> ACTION;
          case INFO -> TEXT;
          case DISABLED -> DIM;
        };
    return plain(Component.text(text, color));
  }

  /** The lore of an item: the description, then one line saying what a click does. */
  public static List<Component> lore(String description, Kind kind, String hint) {
    List<Component> out = new ArrayList<>();
    for (String line : Lines.wrap(description))
      if (!line.isBlank()) out.add(plain(Component.text(line, MUTED)));
    if (hint != null && !hint.isBlank() && kind != Kind.INFO) {
      if (!out.isEmpty()) out.add(Component.empty());
      for (String line : Lines.wrap(mark(kind) + hint))
        out.add(plain(Component.text(line, kind == Kind.ACTION ? ACTION : DIM)));
    }
    return out;
  }

  /** The same lore as plain lines, the way a player reads the tooltip. */
  public static List<String> loreText(String description, Kind kind, String hint) {
    return lore(description, kind, hint).stream().map(Chat::plain).toList();
  }

  private static String mark(Kind kind) {
    return kind == Kind.ACTION ? Tone.ACTION_MARK : Tone.BLOCKED_MARK;
  }

  public static ItemStack filler() {
    ItemStack stack = new ItemStack(Material.BLACK_STAINED_GLASS_PANE);
    stack.editMeta(meta -> meta.displayName(Component.text(" ")));
    return stack;
  }

  private static Component plain(Component component) {
    return component.decoration(TextDecoration.ITALIC, false);
  }
}
