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
 * One look for every menu. Item names are bright when they do something, plain when they only
 * inform, and dim when they are not available; a muted last line says what a click does. The same
 * tones and symbols are used in chat, so a player reads both the same way.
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
  public static final TextColor DIM = TextColor.color(0x6B6B76);
  private static final TextColor TEXT = TextColor.color(0xE6E6EB);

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

  /** The lore of an item: the description, then one muted line saying what happens on click. */
  public static List<Component> lore(String description, Kind kind, String hint) {
    List<Component> out = new ArrayList<>();
    for (String line : Lines.wrap(description))
      if (!line.isBlank()) out.add(plain(Component.text(line, kind == Kind.DISABLED ? DIM : MUTED)));
    if (hint != null && !hint.isBlank() && kind != Kind.INFO) {
      if (!out.isEmpty()) out.add(Component.empty());
      out.add(plain(Component.text((kind == Kind.ACTION ? "▸ " : "✖ ") + hint, kind == Kind.ACTION ? ACTION : DIM)));
    }
    return out;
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
