import { test } from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { readFile } from "node:fs/promises";
import ts from "../node_modules/typescript/lib/typescript.js";

const source = await readFile(
  new URL("../src/runtimePicker.ts", import.meta.url),
  "utf8",
);
const module = new vm.SourceTextModule(
  ts.transpile(source, { module: ts.ModuleKind.ESNext }),
);
await module.link(() => {
  throw new Error("runtimePicker must stay dependency-free");
});
await module.evaluate();
const {
  newerFirst,
  versions,
  builds,
  choose,
  initial,
  newestFor,
  channel,
  filterVersions,
  softwareFamilies,
  presetKey,
  startingDefaults,
  startingDocument,
} = module.namespace;
const catalog = JSON.parse(
  await readFile(
    new URL("../../ops/server-runtimes.lock.json", import.meta.url),
    "utf8",
  ),
);

test("versions are listed once, newest first, with their software", () => {
  const listed = versions(catalog);
  assert.deepEqual(
    listed.map((v) => v.version),
    [
      "26.3",
      "26.2",
      "26.1.2",
      "1.21.11",
      "1.21.8",
      "1.21.4",
      "1.21.1",
      "1.20.1",
      "1.19.4",
    ],
  );
  assert.deepEqual(listed.find((v) => v.version === "26.2").software, [
    "paper",
    "purpur",
  ]);
  assert.deepEqual(listed.find((v) => v.version === "1.21.11").software, [
    "paper",
    "folia",
  ]);
  assert.deepEqual(listed.find((v) => v.version === "1.21.1").software, [
    "neoforge",
  ]);
  // Every configured row is reachable through version → software → build.
  const reachable = listed.flatMap((v) =>
    v.software.flatMap((s) => builds(catalog, v.version, s).map(presetKey)),
  );
  assert.deepEqual(reachable.sort(), catalog.map(presetKey).sort());
});

test("builds sort numerically and the newest is chosen by default", () => {
  assert.deepEqual(
    builds(catalog, "1.21.11", "paper").map((p) => p.loader_version),
    ["132", "130", "116"],
  );
  assert.ok(newerFirst("1.21.11", "1.21.8") < 0);
  assert.ok(newerFirst("26.1.2", "26.1") < 0);
  assert.ok(newerFirst("0.19.3", "0.20.1") > 0);
  assert.equal(newerFirst("47.4.10", "47.4.10"), 0);
});

test("changing version keeps the software when offered, else the first", () => {
  assert.equal(presetKey(choose(catalog, "1.21.8", "folia")), "folia/1.21.8/6");
  assert.equal(presetKey(choose(catalog, "26.2", "folia")), "paper/26.2/129");
  assert.equal(
    presetKey(choose(catalog, "1.20.1", "paper")),
    "forge/1.20.1/47.4.10",
  );
  assert.equal(choose(catalog, "9.9"), undefined);
  // The usual software on its newest version, not an experimental newest row.
  assert.equal(presetKey(initial(catalog)), "paper/26.2/129");
  assert.equal(initial([]), undefined);
  assert.equal(
    presetKey(initial(catalog.filter((p) => p.software === "fabric"))),
    "fabric/26.1.2/0.20.1",
  );
});

test("starting settings submit every shown value as Core property strings", () => {
  assert.deepEqual(startingDocument(startingDefaults), {
    properties: {
      "level-seed": "",
      "level-type": "minecraft:normal",
      gamemode: "survival",
      difficulty: "easy",
      hardcore: "false",
      pvp: "true",
      "max-players": "40",
      "view-distance": "8",
      "simulation-distance": "6",
    },
    configs: {},
    jvm_args: null,
  });
  const doc = startingDocument({
    ...startingDefaults,
    seed: "  lkjmc  ",
    hardcore: true,
    worldType: "minecraft:flat",
  });
  assert.equal(doc.properties["level-seed"], "lkjmc");
  assert.equal(doc.properties.hardcore, "true");
  assert.equal(doc.properties["level-type"], "minecraft:flat");
});

test("release channels come from Mojang's version ids", () => {
  for (const id of ["1.21.11", "26.2", "26.1.2", "1.19.4"])
    assert.equal(channel(id), "release", id);
  for (const id of ["25w45a", "26.1-snapshot-1", "26.1-snapshot1"])
    assert.equal(channel(id), "snapshot", id);
  for (const id of ["1.21.11-pre1", "1.21.11-rc1", "26.1-pre-1", "26.1-rc-2"])
    assert.equal(channel(id), "pre_release", id);
});

test("search and software filters keep catalogue order and hide previews", () => {
  const wide = [
    ...catalog,
    { software: "paper", version: "26.3-snapshot-2", loader_version: "1" },
    { software: "fabric", version: "25w45a", loader_version: "0.20.1" },
  ];
  const listed = versions(wide);
  const pick = (filter) =>
    filterVersions(listed, {
      query: "",
      software: "",
      previews: false,
      ...filter,
    }).map((v) => v.version);
  assert.deepEqual(
    pick({}),
    versions(catalog).map((v) => v.version),
  );
  assert.ok(pick({ previews: true }).includes("26.3-snapshot-2"));
  assert.deepEqual(pick({ query: "1.21" }), [
    "1.21.11",
    "1.21.8",
    "1.21.4",
    "1.21.1",
  ]);
  assert.deepEqual(pick({ software: "fabric" }), ["26.1.2", "1.19.4"]);
  assert.deepEqual(pick({ software: "fabric", previews: true }), [
    "26.1.2",
    "25w45a",
    "1.19.4",
  ]);
  // A query also matches the software names offered for a version.
  assert.deepEqual(
    filterVersions(
      listed,
      { query: "neo", software: "", previews: false },
      (s) => (s === "neoforge" ? "NeoForge" : s),
    ).map((v) => v.version),
    ["1.21.1"],
  );
  assert.deepEqual(pick({ query: "nothing" }), []);
  assert.deepEqual(softwareFamilies(catalog), [
    "paper",
    "purpur",
    "folia",
    "fabric",
    "forge",
    "neoforge",
  ]);
});

test("the first choice and a software filter prefer the newest release", () => {
  const previewFirst = [
    { software: "paper", version: "26.3-snapshot-2", loader_version: "1" },
    ...catalog,
  ];
  assert.equal(presetKey(initial(previewFirst)), "paper/26.2/129");
  assert.equal(presetKey(newestFor(catalog, "fabric")), "fabric/26.1.2/0.20.1");
  const onlyPreview = [
    { software: "paper", version: "25w45a", loader_version: "3" },
  ];
  assert.equal(presetKey(initial(onlyPreview)), "paper/25w45a/3");
  assert.equal(newestFor(catalog, "quilt"), undefined);
});

test("a release sorts above its own previews", () => {
  const ids = [
    "1.21.11-rc1",
    "1.21.11",
    "26.1-snapshot-1",
    "26.1",
    "1.21.11-pre1",
    "26.1.1",
  ];
  assert.deepEqual([...ids].sort(newerFirst), [
    "26.1.1",
    "26.1",
    "26.1-snapshot-1",
    "1.21.11",
    "1.21.11-rc1",
    "1.21.11-pre1",
  ]);
});
