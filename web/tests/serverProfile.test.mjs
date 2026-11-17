import { test } from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { readFile } from "node:fs/promises";
import ts from "../node_modules/typescript/lib/typescript.js";
const source = await readFile(
  new URL("../src/serverProfile.ts", import.meta.url),
  "utf8",
);
const module = new vm.SourceTextModule(
  ts.transpile(source, { module: ts.ModuleKind.ESNext }),
);
await module.link(
  () =>
    new vm.SyntheticModule(["t"], function () {
      this.setExport("t", (key) => key);
    }),
);
await module.evaluate();
const { joinProfile, bedrockEndpoint } = module.namespace;
const cases = JSON.parse(
  await readFile(
    new URL("../../tests/contracts/server-listing.json", import.meta.url),
  ),
);
for (const c of cases)
  test(`Core listing: ${c.name}`, () => {
    // Poison similarly named capabilities: the UI must consume only the sanitized listing.
    const profile = joinProfile(
      {
        ...c.server,
        capabilities: {
          client_mods: true,
          direct_address: "wrong.test",
          bedrock: !c.listing.bedrock,
          loader: "wrong-loader",
        },
        listing: c.listing,
      },
      "lobby.example.test",
    );
    const l = c.listing;
    assert.equal(profile.needsMods, l.requires_client_mods);
    assert.equal(profile.description, l.description);
    assert.equal(profile.category, l.category);
    assert.equal(profile.minVersion, l.min_version);
    assert.equal(profile.loaderVersion, l.loader_version);
    assert.deepEqual(JSON.parse(JSON.stringify(profile.modpack)), l.modpack);
    assert.equal(profile.bedrock, l.bedrock);
    assert.equal(profile.editions, l.bedrock ? "Java · Bedrock" : "Java");
    assert.equal(profile.connectionMode, l.connection_mode);
    assert.equal(
      profile.address,
      l.connection_mode === "direct"
        ? l.direct_address
        : (l.proxy_address ??
            (l.requires_client_mods ? null : "lobby.example.test")),
    );
  });
test("no listing never advertises the lobby", () =>
  assert.equal(
    joinProfile({ capabilities: { proxy_join: true } }, "lobby.example.test")
      .address,
    null,
  ));
test("a modded proxy without a forced host never sends a modded client through the lobby", () => {
  assert.equal(
    joinProfile(
      { listing: { ...cases[2].listing, proxy_address: null } },
      "lobby.example.test",
    ).address,
    null,
  );
});
test("Bedrock uses 19132 at the default entrance and shares a custom port", () => {
  assert.deepEqual(
    { ...bedrockEndpoint("play.example.test") },
    { host: "play.example.test", port: "19132" },
  );
  assert.deepEqual(
    { ...bedrockEndpoint("play.example.test:25591") },
    { host: "play.example.test", port: "25591" },
  );
});
