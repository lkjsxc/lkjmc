package com.lkjsxc.lkjmc.proxy;

import com.velocitypowered.api.proxy.Player;
import com.velocitypowered.api.proxy.ProxyServer;
import com.velocitypowered.api.proxy.server.RegisteredServer;
import java.util.concurrent.TimeUnit;

/** Ask the installed translator about the actual client/backend protocol pair. */
final class ProtocolGate {
  private ProtocolGate() {}

  // Null means no translator is installed: retain the existing native-version gate.
  // Reflection keeps Via an optional provided plugin, with no bundled dependency.
  static Boolean translatedPath(ProxyServer proxy, Player player, RegisteredServer target)
      throws Exception {
    if (proxy.getPluginManager() == null) return null;
    var via = proxy.getPluginManager().getPlugin("viaversion");
    if (via.isEmpty() || via.get().getInstance().isEmpty()) return null;
    ClassLoader loader = via.get().getInstance().orElseThrow().getClass().getClassLoader();
    Class<?> viaApi = Class.forName("com.viaversion.viaversion.api.Via", true, loader);
    Object manager = viaApi.getMethod("getManager").invoke(null);
    Object protocols =
        Class.forName("com.viaversion.viaversion.api.ViaManager", true, loader)
            .getMethod("getProtocolManager")
            .invoke(manager);
    int client = player.getProtocolVersion().getProtocol();
    int backend = target.ping().get(5, TimeUnit.SECONDS).getVersion().getProtocol();
    // A freshly woken backend can be ready before Via's periodic detector sees it.
    // Give the connection the same measured protocol used for the path check.
    Object platform = viaApi.getMethod("proxyPlatform").invoke(null);
    Object detector =
        Class.forName("com.viaversion.viaversion.api.platform.ViaServerProxyPlatform", true, loader)
            .getMethod("protocolDetectorService")
            .invoke(platform);
    Class.forName("com.viaversion.viaversion.api.platform.ProtocolDetectorService", true, loader)
        .getMethod("setProtocolVersion", String.class, int.class)
        .invoke(detector, target.getServerInfo().getName(), backend);
    if (client == backend) return true;
    return Class.forName("com.viaversion.viaversion.api.protocol.ProtocolManager", true, loader)
            .getMethod("getProtocolPath", int.class, int.class)
            .invoke(protocols, client, backend)
        != null;
  }
}
