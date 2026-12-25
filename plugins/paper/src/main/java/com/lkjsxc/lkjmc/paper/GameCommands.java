package com.lkjsxc.lkjmc.paper;

import com.lkjsxc.lkjmc.common.*;
import java.util.*;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.command.*;
import org.bukkit.entity.Player;

/** Slash commands: one place for names, help and tab completion. */
final class GameCommands implements CommandExecutor, TabCompleter {
  private final GameMenus m;
  private final PaperContext ctx;

  GameCommands(GameMenus menus, PaperContext ctx) {
    this.m = menus;
    this.ctx = ctx;
  }

  @Override
  public boolean onCommand(CommandSender sender, Command command, String label, String[] args) {
    if (!(sender instanceof Player p)) {
      sender.sendMessage(Messages.text("en", "game.player_only"));
      return true;
    }
    if (args.length > 0 && args[0].equalsIgnoreCase("cancel")) {
      m.inputs.remove(p.getUniqueId());
      m.requests.merge(p.getUniqueId(), 1L, Long::sum);
      m.inform(p, m.tr(p, "text.input_cancelled"));
      return true;
    }
    if (args.length > 0 && Set.of("pos1", "pos2").contains(args[0])) {
      try {
        m.selectPoint(p, args[0].equals("pos2"));
      } catch (Exception e) {
        m.warn(p, Messages.error(m.effectiveLanguage(p), e));
      }
      return true;
    }
    if (command.getName().equals("lkjmc") && args.length > 0) {
      switch (args[0].toLowerCase(Locale.ROOT)) {
        case "language" -> m.languages(p);
        case "people" -> m.people(p);
        case "worlds", "play" -> m.servers(p);
        case "timeline" -> m.timeline(p);
        case "tp-request" -> {
          if (args.length == 2) {
            try {
              m.teleportRequests(p, UUID.fromString(args[1]).toString(), "review");
            } catch (IllegalArgumentException e) {
              m.inform(p, m.tr(p, "teleport.none"));
            }
          } else m.teleportRequests(p, null, "review");
        }
        case "guide" -> m.guide(p);
        case "discord" -> {
          if (args.length != 2) m.inform(p, m.tr(p, "game.discord.usage"));
          else if (args[1].equalsIgnoreCase("unlink")) m.discordUnlink(p);
          else m.discordLink(p, args[1]);
        }
        case "menu" -> m.root(p);
        case "help", "?" -> help(p);
        default -> {
          m.warn(p, m.tr(p, "game.unknown_subcommand", args[0]));
          help(p);
        }
      }
      return true;
    }
    switch (command.getName()) {
      case "worlds" -> m.servers(p);
      case "guide" -> m.guide(p);
      case "home", "claim" -> {
        if (ctx.official()) m.life(p, command.getName().equals("home") ? "homes" : "land");
        else {
          m.inform(p, m.tr(p, "text.join_smp_to_use_homes_or_land"));
          m.servers(p);
        }
      }
      case "expedition" -> {
        if (!ctx.official()) {
          m.inform(p, m.tr(p, "text.join_smp_to_begin_or_return_from_an_expedition"));
          m.servers(p);
        } else if (args.length > 0 && args[0].equalsIgnoreCase("return")) m.returns(p);
        else m.expeditions(p);
      }
      case "tpa", "tpahere" ->
          m.requestTeleport(p, command.getName().equals("tpahere"), String.join(" ", args));
      case "tpaccept" -> m.teleportRequests(p, null, "accept");
      case "tpdeny" -> m.teleportRequests(p, null, "decline");
      default -> m.root(p);
    }
    return true;
  }

  private static final List<String> SUBCOMMANDS =
      List.of("help", "guide", "menu", "worlds", "people", "timeline", "language", "discord");

  /** One short list of what players can type here, with the same wording everywhere. */
  private void help(Player p) {
    p.sendMessage(Chat.line(Tone.INFO, m.tr(p, "game.help.header")));
    for (GameText.Help row : GameText.help(ctx.official()))
      p.sendMessage(
          Component.text("  ")
              .append(
                  Chat.action(row.command())
                      .clickEvent(
                          net.kyori.adventure.text.event.ClickEvent.suggestCommand(
                              row.command() + " ")))
              .append(Chat.muted(" - " + m.tr(p, row.id()))));
    p.sendMessage(Chat.muted("  " + m.tr(p, "game.help.footer")));
  }

  @Override
  public List<String> onTabComplete(
      CommandSender sender, Command command, String label, String[] args) {
    String typed = args.length == 0 ? "" : args[args.length - 1].toLowerCase(Locale.ROOT);
    List<String> out = new ArrayList<>();
    switch (command.getName()) {
      case "lkjmc" -> {
        if (args.length == 1) out.addAll(SUBCOMMANDS);
      }
      case "tpa", "tpahere" -> {
        if (args.length == 1)
          for (Player other : Bukkit.getOnlinePlayers())
            if (!(sender instanceof Player self) || !other.equals(self)) out.add(other.getName());
      }
      case "expedition" -> {
        if (args.length == 1) out.add("return");
      }
      default -> {}
    }
    out.removeIf(option -> !option.toLowerCase(Locale.ROOT).startsWith(typed));
    Collections.sort(out, String.CASE_INSENSITIVE_ORDER);
    return out;
  }
}
