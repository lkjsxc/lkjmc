package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonParser;
import com.lkjsxc.lkjmc.common.*;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import net.kyori.adventure.text.Component;

/**
 * Reads what the proxy shows the way a player reads it: plain lines, in both languages, for Java
 * and Bedrock. Run with {@code -Psurfaces=<file>} to write those lines out for review.
 */
public final class NoticesTest {
  private static final StringBuilder shown = new StringBuilder();
  /** Words that belong to the machinery, not to a player. */
  private static final List<String> TECHNICAL =
      List.of("session", "lease", "proxy", "backend", "null", "exception", "uuid", "セッション",
          "プロキシ", "game.", "text.");

  private static void check(boolean ok, String message) {
    if (!ok) throw new AssertionError(message);
  }

  private static List<Directory.Entry> worlds(String client) {
    String proxy = "\"connection_mode\":\"proxy\",\"bedrock\":true,\"category\":";
    List<Directory.Entry> out = new ArrayList<>();
    for (String[] w :
        new String[][] {
          {"a", "Survival", "running", "3", proxy + "\"survival\",\"description\":\"みんなの街\""},
          {"b", "Skyblock", "stopped", "0", proxy + "\"survival\""},
          {"c", "Build Battle", "starting", "0", proxy + "\"minigames\""},
          {"here", "Creative", "running", "1", proxy + "\"creative\""},
          {
            "d",
            "とてもとても長い名前のワールド The Longest World Name Anyone Ever Typed",
            "running",
            "0",
            "\"connection_mode\":\"proxy\",\"bedrock\":false,\"category\":\"community\""
          },
          {
            "e",
            "Sky Factory",
            "running",
            "2",
            "\"connection_mode\":\"direct\",\"direct_address\":\"sky.example.com\","
                + "\"category\":\"modded\",\"requires_client_mods\":true,\"loader\":\"neoforge\","
                + "\"loader_version\":\"21.1.77\",\"modpack\":{\"name\":\"Sky\",\"link\":\"https://example.com/sky\"}"
          }
        }) {
      var parsed =
          JsonParser.parseString(
                  "{\"id\":\""
                      + w[0]
                      + "\",\"version\":\"1.21.4\",\"observed\":\""
                      + w[2]
                      + "\",\"players\":"
                      + w[3]
                      + ",\"status\":{\"actions\":{\"join\":{\"allowed\":true}}},\"listing\":{"
                      + w[4]
                      + "}}")
              .getAsJsonObject();
      parsed.addProperty("name", w[1]);
      out.add(Directory.parse(parsed, client, "1.21.4", "here"));
    }
    return out;
  }

  private static int cells(String text) {
    return text.codePoints().map(c -> Lines.clip(new String(Character.toChars(c)), 1).isEmpty() ? 2 : 1).sum();
  }

  private static void show(String title, List<String> lines) {
    shown.append("## ").append(title).append('\n');
    for (String line : lines) {
      check(!line.isBlank() || lines.size() > 1, title + ": empty line");
      String lower = line.toLowerCase(Locale.ROOT);
      for (String word : TECHNICAL)
        check(
            !(word.matches("[a-z]+")
                ? lower.matches("(?s).*\\b" + word + "\\b.*")
                : lower.contains(word)),
            title + ": technical word \"" + word + "\" in: " + line);
      shown.append(line).append('\n');
    }
    shown.append('\n');
  }

  private static List<String> plain(List<Component> lines) {
    return lines.stream().map(Chat::plain).toList();
  }

  public static void main(String[] args) throws Exception {
    check(Lines.clip("Survival", 26).equals("Survival"), "short names are kept");
    check(Lines.clip("a\nb\tc", 26).equals("a b c"), "one line");
    String clipped = Lines.clip("とてもとても長い名前のワールド The Longest World", 26);
    check(clipped.endsWith("…") && cells(clipped) <= 26, "long names are cut: " + clipped);

    // One waiting line per move; the steps between stay on the line above the hotbar.
    check(Notices.inChat("waking", false) && !Notices.inChat("preparing", true), "one wait line");
    check(Notices.inChat("preparing", false), "a starting world says so");
    for (String quiet : List.of("registering", "connecting", "confirming"))
      check(!Notices.inChat(quiet, false), quiet + " is not a chat line");
    for (String told : List.of("succeeded", "failed", "cancelled", "replaced"))
      check(Notices.inChat(told, true), told + " is always said");
    check(Notices.barId("game.bar.waking", 149).equals("game.bar.waking"), "usual wait");
    check(Notices.barId("game.bar.waking", 150).equals("game.bar.slow"), "slow wait");
    check(Notices.barId("game.bar.moving", 999).equals("game.bar.moving"), "moving is never slow");

    for (String language : List.of("ja", "en")) {
      List<Directory.Entry> java = worlds("java"), bedrock = worlds("bedrock");
      String longName = java.get(4).name();
      List<String> list = plain(Notices.worldList(language, null, Directory.shown(java, null, false), true));
      show(language + " /worlds chat list (Java, no adapter)", list);
      check(list.stream().filter(l -> l.contains("/go")).count() == 1, "one footer");
      show(
          language + " /worlds chat list (Bedrock, form unavailable)",
          plain(Notices.worldList(language, null, Directory.shown(bedrock, null, true), false)));
      show(
          language + " empty district",
          plain(Notices.worldList(language, "creative", Directory.shown(List.of(), "creative", false), true)));

      DirectoryForm.Form form = DirectoryForm.list(language, null, Directory.shown(bedrock, null, true));
      show(language + " Bedrock form: list", List.of(form.plain().split("\n")));
      check(form.buttons().size() == 5, "here and three open worlds, then Close");
      for (DirectoryForm.Button b : form.buttons()) {
        String[] label = b.label().split("\n");
        check(label.length <= 2, "a button has two lines at most");
        for (String line : label) check(cells(line) <= 40, "button line too wide: " + line);
      }
      Map<String, DirectoryForm.Kind> kinds = new HashMap<>();
      for (DirectoryForm.Button b : form.buttons()) if (b.id() != null) kinds.put(b.id(), b.kind());
      check(kinds.get("b") == DirectoryForm.Kind.JOIN, "an asleep world can be picked");
      check(kinds.get("c") == DirectoryForm.Kind.JOIN, "a starting world can be picked");
      for (String id : List.of("here", "d", "e")) {
        check(
            kinds.get(id) == (id.equals("here") ? DirectoryForm.Kind.DETAIL : null),
            "a world Bedrock cannot enter is not offered");
        Directory.Entry world = bedrock.stream().filter(w -> w.id().equals(id)).findFirst().get();
        DirectoryForm.Form detail = DirectoryForm.detail(language, world, null);
        show(
            language + " Bedrock form: why not (" + world.state() + ")",
            List.of(detail.plain().split("\n")));
        check(detail.buttons().get(0).kind() == DirectoryForm.Kind.BACK, "the way back");
      }
      show(language + " Bedrock form: empty", List.of(
          DirectoryForm.list(language, "modded", Directory.shown(bedrock, "modded", true)).plain().split("\n")));

      show(language + " /guide in chat",
          Chat.guide(Guide.pages(language, true)).stream().map(Chat::plain).toList());
      List<String> away =
          Chat.guide(Guide.pages(language, false)).stream().map(Chat::plain).toList();
      show(language + " /guide in a world without the adapter", away);
      check(
          away.stream().noneMatch(l -> l.contains("/lkjmc") || l.contains("/tpa")),
          "only commands that work there");
      show(language + " everything closed",
          plain(Notices.worldList(language, null,
              new Directory.Shown(List.of(), 1, 0, java.get(0)), true)));

      List<String> bars = new ArrayList<>();
      for (String id : List.of("game.bar.waking", "game.bar.preparing", "game.bar.moving"))
        bars.add(Chat.plain(Notices.bar(language, id, "Skyblock", 42)));
      bars.add(Chat.plain(Notices.bar(language, "game.bar.waking", "Skyblock", 200)));
      String wide = Chat.plain(Notices.bar(language, "game.bar.waking", longName, 42));
      bars.add(wide);
      check(cells(wide) <= 84, "the waiting line stays one line: " + cells(wide));
      show(language + " line above the hotbar", bars);

      var title = Notices.arrived(language, longName);
      show(language + " arrival title", List.of(Chat.plain(title.title()), Chat.plain(title.subtitle())));
      check(cells(Chat.plain(title.title())) <= 12, "the big title is short");

      show(language + " modded card (Java)",
          Chat.card(ModdedCard.lines(language, java.get(5), true)).stream().map(Chat::plain).toList());
      show(
          language + " after a lost world",
          List.of(
              Chat.plain(Notices.fallback(language, "Skyblock", null)),
              Chat.plain(Notices.fallback(language, "Skyblock", Component.text("Server closed"))),
              Chat.plain(Notices.fallback(language, "", null))));
      show(
          language + " world said no",
          List.of(
              Chat.plain(Notices.refused(language, "Skyblock", Component.text("The server is full!"))),
              Messages.text(language, "text.travel_to_0_failed_1", "Skyblock",
                  Messages.text(language, "game.join.refused_next"))));
      show(
          language + " screens",
          List.of(
              Chat.plain(Notices.screen(language, "game.screen.title",
                  SystemMessage.of("text.your_game_session_has_expired_reconnect_to_the_lobby"))),
              Chat.plain(Notices.screen(language, "game.screen.refused",
                  SystemMessage.of("text.the_connection_service_is_starting_wait_a_moment_and_reconnect"))),
              Chat.plain(Notices.kicked(language, "spam")),
              Chat.plain(Notices.kicked(language, null))));
      show(language + " tab list", List.of(
          Chat.plain(Notices.tabHeader()), Chat.plain(Notices.tabFooter(language, "Skyblock"))));
    }
    String unknown =
        Chat.plain(Notices.screen(null, "game.screen.refused",
            SystemMessage.of("text.the_lobby_is_unavailable_please_reconnect")));
    show("language not known yet", List.of(unknown));
    check(unknown.contains("ロビー") && unknown.contains("lobby"), "both languages before login");
    check(Chat.quoted(Component.text("x".repeat(300))).toString().contains("…"), "long reasons are cut");
    check(Chat.quoted(Component.text(" ")) == null, "blank reasons are dropped");

    String out = System.getProperty("surfaces");
    if (out != null) Files.writeString(Path.of(out), shown);
    System.out.println("Proxy notices, forms and lists passed in Japanese and English");
  }
}
