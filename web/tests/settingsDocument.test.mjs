import { test } from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { readFile } from "node:fs/promises";
import ts from "../node_modules/typescript/lib/typescript.js";

const source = await readFile(
  new URL("../src/settingsDocument.ts", import.meta.url),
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
const {
  snapshot,
  rebase,
  takeTheirs,
  changeCounts,
  validate,
  heapLimit,
  heapArgument,
  withHeap,
  propertyKind,
  propertyNameError,
} = module.namespace;
const plain = (value) => JSON.parse(JSON.stringify(value));
const doc = (properties, jvm = ["-Xms1G", "-Xmx2G"], configs = {}) => ({
  properties,
  configs,
  jvm_args: jvm,
});

test("a server Core holds no document for is unknown, never an empty editor", () => {
  assert.equal(snapshot({ settings: {}, revision: 0 }).doc, null);
  const read = snapshot({
    settings: { properties: { pvp: "true" }, configs: {}, jvm_args: null },
    revision: 3,
    applied_revision: 2,
  });
  assert.deepEqual(plain(read), {
    doc: { properties: { pvp: "true" }, configs: {}, jvm_args: null },
    revision: 3,
    applied: 2,
  });
});

test("edits elsewhere merge with mine; only the same setting needs a decision", () => {
  const base = doc({ difficulty: "normal", "max-players": "20", motd: "a" });
  const mine = doc({ difficulty: "peaceful", "max-players": "40", motd: "a" });
  const theirs = doc(
    { difficulty: "hard", "max-players": "20", motd: "b", extra: "kept" },
    ["-Xms1G", "-Xmx2G", "-XX:+UseG1GC"],
  );
  const merged = rebase(base, mine, theirs);
  assert.deepEqual(plain(merged.doc.properties), {
    difficulty: "peaceful",
    "max-players": "40",
    motd: "b",
    extra: "kept",
  });
  assert.deepEqual(plain(merged.doc.jvm_args), theirs.jvm_args);
  assert.deepEqual(
    merged.overlaps.map((o) => [o.label, o.theirs, o.mine]),
    [["difficulty", "hard", "peaceful"]],
  );
  const taken = takeTheirs(merged.doc, merged.overlaps[0]);
  assert.equal(taken.properties.difficulty, "hard");
  assert.equal(taken.properties["max-players"], "40");
});

test("a removed key and a changed config value survive a rebase", () => {
  const configs = { "spigot.yml": { a: { b: 1, c: true }, d: "x" } };
  const base = doc({ gone: "1", stay: "1" }, ["-Xms1G", "-Xmx1G"], configs);
  const mine = plain(base);
  delete mine.properties.gone;
  mine.configs["spigot.yml"].a.b = 5;
  const theirs = plain(base);
  theirs.configs["spigot.yml"].d = "y";
  theirs.configs["spigot.yml"].a.c = false;
  const merged = rebase(base, mine, theirs);
  assert.equal("gone" in merged.doc.properties, false);
  assert.deepEqual(plain(merged.doc.configs["spigot.yml"]), {
    a: { b: 5, c: false },
    d: "y",
  });
  assert.equal(merged.overlaps.length, 0);
  assert.deepEqual(plain(changeCounts(theirs, merged.doc)), {
    game: 1,
    startup: 0,
    files: 1,
  });
});

test("restoring a removed key is not an unsaved change", () => {
  const base = doc({ a: "1", b: "2" });
  const draft = doc({ b: "2", a: "1" });
  assert.deepEqual(plain(changeCounts(base, draft)), {
    game: 0,
    startup: 0,
    files: 0,
  });
});

test("validation states Core's bounds per field", () => {
  assert.equal(heapLimit(4096), 3072);
  assert.equal(heapLimit(8192), 6963);
  assert.equal(heapLimit(1024), 256);
  const ok = doc(
    { "view-distance": "10", difficulty: "hard", "level-name": "world" },
    ["-Xms1G", "-Xmx2G", "-XX:+UseG1GC"],
  );
  assert.deepEqual(plain(validate(ok, 4096)), {});
  const bad = doc(
    {
      "view-distance": "999",
      difficulty: "extreme",
      pvp: "yes",
      "level-name": "../world",
    },
    ["-Xms3G", "-Xmx2G", "-jar"],
  );
  assert.deepEqual(Object.keys(validate(bad, 4096)).sort(), [
    "jvm:flags",
    "jvm:xms",
    "p:difficulty",
    "p:level-name",
    "p:pvp",
    "p:view-distance",
  ]);
  assert.equal(
    validate(doc({}, ["-Xms1G", "-Xmx9G"]), 4096)["jvm:xmx"],
    "hosting.settings_heap_limit",
  );
  assert.equal(
    validate(doc({}, ["-Xms1G", "-Xmx2G", "-XX:MaxHeapSize=9G"]), 4096)[
      "jvm:flags"
    ],
    "hosting.settings_flag_managed",
  );
  assert.equal(
    validate(doc({}, ["-Xms1G", "-Xmx2G", "nogui"]), 4096)["jvm:flags"],
    "hosting.settings_flag_dash",
  );
});

test("memory keeps its unit and is written back as one argument", () => {
  const args = ["-XX:+UseG1GC", "-Xmx2G", "-Xms512M"];
  assert.deepEqual(plain(heapArgument(args, "-Xmx")), {
    index: 1,
    amount: "2",
    unit: "g",
  });
  assert.deepEqual(plain(withHeap(args, "-Xmx", "3", "g")), [
    "-XX:+UseG1GC",
    "-Xmx3G",
    "-Xms512M",
  ]);
  assert.deepEqual(plain(withHeap(["-XX:+UseG1GC"], "-Xms", "1", "g")), [
    "-Xms1G",
    "-XX:+UseG1GC",
  ]);
});

test("controls follow what a key holds; managed keys cannot be added", () => {
  assert.equal(propertyKind("max-players", "20").type, "number");
  assert.equal(propertyKind("custom-flag", "false").type, "flag");
  assert.equal(propertyKind("level-seed", "8675309").type, "text");
  assert.equal(propertyKind("max-tick-time", "60000").type, "number");
  const current = doc({ motd: "x" });
  assert.equal(
    propertyNameError(current, "server-port"),
    "hosting.settings_name_managed",
  );
  assert.equal(
    propertyNameError(current, "motd"),
    "hosting.settings_name_exists",
  );
  assert.equal(
    propertyNameError(current, "has space"),
    "hosting.settings_name_invalid",
  );
  assert.equal(propertyNameError(current, "allow-flight"), "");
});
