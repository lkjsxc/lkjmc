package com.lkjsxc.lkjmc.paper;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.lkjsxc.lkjmc.common.CoreClient;
import java.lang.reflect.Proxy;
import java.util.UUID;
import org.bukkit.entity.Player;

/** The SMP menu must obey the same listing policy as the directory and web travel. */
public final class JoinAvailableTest {
  public static void main(String[] args) throws Exception {
    UUID playerId = UUID.randomUUID();
    Player player =
        (Player)
            Proxy.newProxyInstance(
                Player.class.getClassLoader(),
                new Class<?>[] {Player.class},
                (object, method, values) -> {
                  if (method.getName().equals("getUniqueId")) return playerId;
                  throw new AssertionError("Unexpected player call: " + method.getName());
                });
    JsonObject session = CoreClient.object("client", "java");
    PaperContext context =
        (PaperContext)
            Proxy.newProxyInstance(
                PaperContext.class.getClassLoader(),
                new Class<?>[] {PaperContext.class},
                (object, method, values) -> {
                  if (method.getName().equals("session")) return session;
                  throw new AssertionError("Unexpected context call: " + method.getName());
                });
    GameMenus menus = new GameMenus(context, null);
    var join = GameMenus.class.getDeclaredMethod("joinAvailable", Player.class, JsonObject.class);
    join.setAccessible(true);
    JsonObject world =
        JsonParser.parseString(
                """
                {"id":"world","observed":"running","capabilities":{"proxy_join":true,"bedrock":true},
                 "status":{"actions":{"join":{"allowed":true}}},
                 "listing":{"connection_mode":"direct","bedrock":true,"requires_client_mods":false}}
                """)
            .getAsJsonObject();
    for (String client : new String[] {"java", "bedrock"}) {
      session.addProperty("client", client);
      if ((boolean) join.invoke(menus, player, world))
        throw new AssertionError("Direct world offered travel");
      world.getAsJsonObject("listing").addProperty("connection_mode", "proxy");
      if (!(boolean) join.invoke(menus, player, world))
        throw new AssertionError("Proxy world denied travel");
      world.getAsJsonObject("listing").addProperty("connection_mode", "direct");
    }
    world.remove("listing");
    if ((boolean) join.invoke(menus, player, world))
      throw new AssertionError("Unlisted world offered travel");
    System.out.println("SMP menu travel follows the listing for Java and Bedrock");
  }
}
