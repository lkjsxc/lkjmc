package com.lkjsxc.lkjmc.paper;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.StringReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import org.bukkit.Bukkit;
import org.bukkit.World;

/** Binds the running Paper world to the installer receipt before publishing Core readiness. */
final class NativeLobby {
  private final JsonObject receipt;
  final LobbyManifest manifest;

  private NativeLobby(JsonObject receipt, LobbyManifest manifest) {
    this.receipt = receipt;
    this.manifest = manifest;
  }

  static NativeLobby verify(LkjmcPaper plugin, World world) throws Exception {
    String receiptFile = plugin.getConfig().getString("lobby-native-install-file", "");
    if (receiptFile.isBlank()) return null;
    if (!plugin.getConfig().getString("lobby-installation-file", "").isBlank()
        || !plugin.getConfig().getString("lobby-template-file", "").isBlank())
      throw new IllegalStateException("Native lobby conflicts with structure placement settings");
    Path input = Path.of(receiptFile);
    Path manifestFile = Path.of(plugin.getConfig().getString("lobby-manifest-file", ""));
    if (!Files.isRegularFile(input, LinkOption.NOFOLLOW_LINKS)
        || !Files.isRegularFile(manifestFile, LinkOption.NOFOLLOW_LINKS)
        || Files.size(input) > 8192 || Files.size(manifestFile) > 65536)
      throw new IllegalStateException("Missing or invalid native lobby install files");
    JsonObject receipt = JsonParser.parseString(Files.readString(input)).getAsJsonObject();
    byte[] raw = Files.readAllBytes(manifestFile);
    LobbyManifest manifest =
        LobbyManifest.read(new StringReader(new String(raw, StandardCharsets.UTF_8)));
    Path level = Bukkit.getServer().getLevelDirectory().toRealPath();
    if (receipt.get("schema").getAsInt() != 1
        || !receipt.get("operation").getAsString().matches("[A-Za-z0-9-]{1,80}")
        || !receipt.get("archive_sha256").getAsString().matches("[a-f0-9]{64}")
        || !receipt.get("installed_sha256").getAsString().matches("[a-f0-9]{64}")
        || !receipt.get("manifest_sha256").getAsString().equals(LobbyInstallation.digest(raw))
        || !receipt.get("world_uuid").getAsString().equals(world.getUID().toString())
        || !Path.of(receipt.get("path").getAsString()).equals(level)
        || !world.getWorldPath().toRealPath().startsWith(level)
        || !world.getName().equals(manifest.world)
        || !manifest.naturalGateways)
      throw new IllegalStateException("Native lobby identity does not match its install receipt");
    return new NativeLobby(receipt, manifest);
  }

  void publish(Path pluginFolder) throws Exception {
    JsonObject ready = receipt.deepCopy();
    ready.addProperty("pid", ProcessHandle.current().pid());
    LobbyInstallation.write(pluginFolder.resolve("lobby-native-ready.json"), ready);
  }
}
