package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonObject;
import com.lkjsxc.lkjmc.common.Choices;
import com.lkjsxc.lkjmc.common.Directory;
import java.util.*;

/** Backend UI and handoff policy, independent of Velocity protocol representations. */
final class JoinPolicy {
  private JoinPolicy() {}

  static Optional<Directory.Entry> moddedInitialTarget(String query, List<Directory.Entry> worlds) {
    var match =
        Choices.resolve(
            query, worlds.stream().map(w -> new Choices.Choice(w.id(), w.name())).toList());
    if (match.kind() != Choices.Match.Kind.FOUND) return Optional.empty();
    return worlds.stream()
        .filter(
            w ->
                w.id().equals(match.found().id())
                    && w.modded()
                    && "proxy".equals(w.connectionMode()))
        .findFirst();
  }

  static boolean adapterEnabled(JsonObject server) {
    if (server == null || !server.has("capabilities") || !server.get("capabilities").isJsonObject())
      return false;
    var ready = server.getAsJsonObject("capabilities").get("adapter_ready");
    return ready != null
        && ready.isJsonPrimitive()
        && ready.getAsJsonPrimitive().isBoolean()
        && ready.getAsBoolean();
  }

  static boolean directTransfer(String client, Directory.Entry world) {
    return !"bedrock".equals(client)
        && world.modded()
        && "direct".equals(world.connectionMode())
        && world.directAddress() != null;
  }
}
