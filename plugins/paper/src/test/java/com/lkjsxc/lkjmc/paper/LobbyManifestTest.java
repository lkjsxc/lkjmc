package com.lkjsxc.lkjmc.paper;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;

public final class LobbyManifestTest {
  private static void check(boolean condition) { if (!condition) throw new AssertionError(); }
  public static void main(String[] args) throws Exception {
    LobbyManifest fixture;
    try (Reader reader = new InputStreamReader(LobbyManifestTest.class.getResourceAsStream("/lobby-manifest.json"), StandardCharsets.UTF_8)) {
      fixture = LobbyManifest.read(reader);
    }
    check(fixture.spawn.equals(new LobbyManifest.Point(100.5,81,200.5)));
    check(fixture.yaw == 90 && fixture.pitch == 12);
    check(fixture.district(95,80,195).equals("survival"));
    check(fixture.district(105,80,195).equals("modded"));
    check(fixture.district(95,80,205).equals("creative"));
    check(fixture.district(-3,70,-29) == null);
    check(!fixture.rescue(100,60,200));
    check(fixture.rescue(100,59.99,200));
    check(fixture.rescue(79.99,81,200));
    check(fixture.rescue(121,81,200));
    check(fixture.rescue(100,101,200));
    check(fixture.rescue(100,81,179));
    check(fixture.rescue(100,81,221));
    check(fixture.rescue(Double.NaN,81,200));
    check(LobbyManifest.includes("creative","minigames",false));
    check(!LobbyManifest.includes("survival","survival",true));
    check(LobbyManifest.includes("modded","other",true));
    check(!LobbyManifest.includes("modded","survival",false));
    check(LobbyManifest.includes("survival","other",false));
    try (Reader reader = Files.newBufferedReader(Path.of("worlds/lobby/manifest.json"))) {
      LobbyManifest current = LobbyManifest.read(reader);
      check(!current.rescue(current.spawn.x(), current.spawn.y(), current.spawn.z()));
      check(current.hooks.size() == 3);
    }
    String invalid = Files.readString(Path.of("plugins/paper/src/test/resources/lobby-manifest.json")).replace("\"schema\": 1", "\"schema\": 2");
    try { LobbyManifest.read(new StringReader(invalid)); throw new AssertionError(); }
    catch (IllegalArgumentException expected) {}
  }
}
