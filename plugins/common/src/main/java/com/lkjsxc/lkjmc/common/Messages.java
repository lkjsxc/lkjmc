package com.lkjsxc.lkjmc.common;

import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.regex.*;

/** Complete ID catalogs shared by Paper, Velocity and the Web. */
public final class Messages {
  private static final JsonObject REGISTRY = read("languages.json");
  private static final Map<String, JsonObject> CATALOGS = new HashMap<>();
  /**
   * In-game wording. It overrides a shared ID for Minecraft players only and may add game-only IDs;
   * the Web keeps the shared catalog. An override must keep the shared parameter names.
   */
  private static final Map<String, JsonObject> GAME = new HashMap<>();
  private static final Pattern SLOT = Pattern.compile("\\{([A-Za-z_0-9]+)\\}");

  static {
    for (JsonElement item : REGISTRY.getAsJsonArray("languages")) {
      String code = item.getAsJsonObject().get("code").getAsString();
      CATALOGS.put(code, read(code + ".json"));
      GAME.put(code, readOptional("game." + code + ".json"));
    }
  }

  private Messages() {}

  private static JsonObject read(String file) {
    try (InputStream stream = Messages.class.getResourceAsStream("/locales/" + file)) {
      if (stream == null) throw new IllegalStateException("Missing language resource: " + file);
      return JsonParser.parseReader(new InputStreamReader(stream, StandardCharsets.UTF_8))
          .getAsJsonObject();
    } catch (IOException e) {
      throw new ExceptionInInitializerError(e);
    }
  }

  private static JsonObject readOptional(String file) {
    try (InputStream stream = Messages.class.getResourceAsStream("/locales/" + file)) {
      return stream == null
          ? new JsonObject()
          : JsonParser.parseReader(new InputStreamReader(stream, StandardCharsets.UTF_8))
              .getAsJsonObject();
    } catch (IOException e) {
      throw new ExceptionInInitializerError(e);
    }
  }

  /** Game overlay templates, for tests that check them against the shared contract. */
  public static JsonObject gameCatalog(String language) {
    return GAME.getOrDefault(language, new JsonObject()).deepCopy();
  }

  public static JsonObject sharedCatalog(String language) {
    return CATALOGS.get(language).deepCopy();
  }

  /** The language used when a player's own is unknown or unsupported. */
  public static String defaultLanguage() {
    return REGISTRY.get("default").getAsString();
  }

  public static JsonArray languages() {
    return REGISTRY.getAsJsonArray("languages").deepCopy();
  }

  public static String text(String language, String id, Object... values) {
    return render(language, SystemMessage.of(id, values));
  }

  public static String render(String language, JsonElement value) {
    return render(language, SystemMessage.parse(value));
  }

  public static String render(String language, SystemMessage message) {
    String code = CATALOGS.containsKey(language) ? language : REGISTRY.get("default").getAsString();
    JsonObject catalog = CATALOGS.get(code);
    JsonObject game = GAME.get(code);
    JsonObject source = game.has(message.id()) ? game : catalog;
    if (!source.has(message.id())) return unknown(catalog, message);
    String template = source.get(message.id()).getAsString();
    Matcher matcher = SLOT.matcher(template);
    Set<String> required = new HashSet<>();
    while (matcher.find()) required.add(matcher.group(1));
    if (!required.equals(message.params().keySet())) return unknown(catalog, message);
    matcher.reset();
    StringBuilder out = new StringBuilder();
    while (matcher.find()) {
      JsonElement parameter = message.params().get(matcher.group(1));
      matcher.appendReplacement(
          out,
          Matcher.quoteReplacement(
              parameter == null || parameter.isJsonNull() ? "null" : parameter.getAsString()));
    }
    // One pass preserves player text containing braces or dollar/backslash characters.
    return matcher.appendTail(out).toString();
  }

  private static String unknown(JsonObject catalog, SystemMessage message) {
    JsonElement reference = message.params().get("reference");
    String id =
        reference != null && reference.isJsonPrimitive()
            ? reference.getAsString()
            : SystemMessage.unknown(message).params().get("reference").getAsString();
    return catalog.get("system.unknown").getAsString().replace("{reference}", id);
  }

  /**
   * What to show a player for a failed request. Not reaching the service at all (a timeout, a
   * refused connection, a gateway error without a message) is said plainly with a next step; it is
   * not an "unverified action" with a reference number.
   */
  public static String error(String language, Exception exception) {
    if (exception instanceof CoreClient.CoreFailure failure)
      return failure.status >= 500 && failure.systemMessage.id().equals("system.unknown")
          ? text(language, "game.service.busy")
          : render(language, failure.systemMessage);
    if (exception instanceof IOException) return text(language, "game.service.busy");
    return render(language, SystemMessage.decode(exception.getMessage()));
  }

  public static String error(String language, String encoded) {
    return render(language, SystemMessage.decode(encoded));
  }
}
