package com.lkjsxc.lkjmc.proxy;

import com.google.gson.JsonParser;
import com.lkjsxc.lkjmc.common.Directory;
import java.nio.file.*;

public final class JoinPolicyTest {
  public static void main(String[] args) throws Exception {
    for (String capabilities :
        new String[] {
          "{}", "{\"proxy_join\":true}", "{\"adapter_ready\":false}", "{\"adapter_ready\":\"true\"}"
        }) {
      var backend =
          JsonParser.parseString("{\"kind\":\"custom\",\"capabilities\":" + capabilities + "}")
              .getAsJsonObject();
      if (JoinPolicy.adapterEnabled(backend))
        throw new AssertionError("Forwarded directory to a backend without adapter");
    }
    if (JoinPolicy.adapterEnabled(null)) throw new AssertionError("Unknown backend");
    if (!JoinPolicy.adapterEnabled(
        JsonParser.parseString("{\"capabilities\":{\"adapter_ready\":true}}").getAsJsonObject()))
      throw new AssertionError("Adapter directory unavailable");
    var cases =
        JsonParser.parseString(Files.readString(Path.of(System.getProperty("listingContract"))))
            .getAsJsonArray();
    var worlds = new java.util.ArrayList<Directory.Entry>();
    for (var c : cases) {
      var row = c.getAsJsonObject();
      var server = row.getAsJsonObject("server").deepCopy();
      server.add("listing", row.get("listing"));
      Directory.Entry world = Directory.parse(server, "java", "1.21.1", null);
      worlds.add(world);
      if (JoinPolicy.directTransfer("bedrock", world))
        throw new AssertionError("Bedrock transfer allowed");
      boolean expected =
          world.modded()
              && "direct".equals(world.connectionMode())
              && world.directAddress() != null;
      if (JoinPolicy.directTransfer("java", world) != expected)
        throw new AssertionError("Wrong transfer mode");
      if (!world.directoryCommand().equals("/go " + world.id()))
        throw new AssertionError("Directory click bypasses instructions or uses duplicate name");
    }
    if (!JoinPolicy.moddedInitialTarget("proxy", worlds).orElseThrow().id().equals("proxy"))
      throw new AssertionError("Forced host did not bypass lobby");
    for (String target :
        new String[] {"direct", "override", "paper", "missing", "Same name", "invisible"}) {
      if (JoinPolicy.moddedInitialTarget(target, worlds).isPresent())
        throw new AssertionError("Unsafe initial route: " + target);
    }
    System.out.println("Proxy join policies passed");
  }
}
