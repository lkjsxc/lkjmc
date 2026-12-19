import { test, expect, type Page } from "@playwright/test";
import { mountFixture, sid, rid } from "./fixture.mjs";

const url = (path: string) => "https://ux.fixture/#" + path;
const modded = {
  connection_mode: "proxy",
  proxy_address: "mods.example.test",
  direct_address: null,
  min_version: null,
  requires_client_mods: true,
  bedrock: false,
  vanilla_client: false,
  loader: "neoforge",
  loader_version: "21.1.77",
  modpack: {
    name: "Create: Above and Beyond",
    link: "https://example.test/pack",
  },
  description: "Long-running modded survival.",
  category: "modded",
};
async function stubClipboard(page: Page) {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async (value: string) => {
          (window as any).__copied = value;
        },
      },
    });
  });
}

test("category badges localize every Core category and follow live language changes", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  const categories = [
    ["survival", "Survival", "サバイバル"],
    ["creative", "Creative", "クリエイティブ"],
    ["minigames", "Minigames", "ミニゲーム"],
    ["modded", "Modded", "MOD入り"],
    ["community", "Community", "コミュニティ"],
    // "Other" says nothing about a world, so its card ends on the software.
    ["other", "Plugins", "プラグイン"],
  ];
  const description = "Player-authored survival / 日本語の紹介";
  state.worlds = categories.map(([category], index) => ({
    ...state.server,
    id: `category-world-${index}`,
    name: `Player's ${category}`,
    listing: { ...state.server.listing, category, description },
  }));
  const badges = page.locator(".world-card .world-tags .tag:last-child");
  await page.goto(url("/play"));
  await expect(badges).toHaveText(categories.map(([, en]) => en));
  await page.goto(url("/worlds"));
  await expect(badges).toHaveText(categories.map(([, en]) => en));

  const account = await context.newPage();
  await account.goto(url("/account"));
  await account
    .getByRole("combobox", { name: "Language", exact: true })
    .selectOption("ja");
  await expect(page.locator("html")).toHaveAttribute("lang", "ja");
  await expect(badges).toHaveText(categories.map(([, , ja]) => ja));
  await expect(page.locator(".world-card h2")).toHaveText(
    categories.map(([category]) => `Player's ${category}`),
  );
  await expect(page.locator(".world-card-description")).toHaveText(
    categories.map(() => description),
  );
  await page.goto(url("/play"));
  await expect(badges).toHaveText(categories.map(([, , ja]) => ja));
  await account
    .getByRole("combobox", { name: "言語", exact: true })
    .selectOption("en");
  await expect(badges).toHaveText(categories.map(([, en]) => en));
});

for (const scenario of [
  { name: "modded", listing: modded, capability: true, edition: "Java" },
  {
    name: "Bedrock compatible",
    listing: { ...modded, requires_client_mods: false, bedrock: true },
    capability: false,
    edition: "Java · Bedrock",
  },
  { name: "unlisted", listing: undefined, capability: true, edition: "Java" },
]) {
  test(`${scenario.name} edition badges follow the sanitized listing`, async ({
    context,
    page,
  }) => {
    const state = await mountFixture(context);
    state.server.listing = scenario.listing;
    state.server.capabilities.bedrock = scenario.capability;
    await page.goto(url("/play"));
    await expect(page.locator(".connect-panel .tag")).toHaveText(
      scenario.edition,
    );
    await expect(
      page.locator(".world-card .world-tags .tag:first-child"),
    ).toHaveText([scenario.edition, scenario.edition]);
    await page.goto(url(`/hosting/servers/${sid}`));
    await expect(
      page.locator(".hosting-identity-main > span").nth(1),
    ).toHaveText(scenario.edition);
    await page.goto(url(`/worlds/${sid}`));
    await expect(
      page
        .locator(".details-list > div")
        .filter({ has: page.locator("dt", { hasText: /^Edition$/ }) })
        .locator("dd"),
    ).toHaveText(scenario.edition === "Java" ? "Java" : "Java / Bedrock");
  });
}

test("hosting loader labels and startup hints follow the sanitized listing", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.capabilities.loader = "neoforge";
  // The authoritative listing describes an ordinary Paper server.
  state.server.status.game_state = "starting";
  await page.goto(url("/hosting/servers"));
  await expect(page.locator(".inventory-software").first()).toContainText(
    "Paper",
  );
  await page.goto(url(`/hosting/servers/${sid}`));
  await expect(
    page.locator(".hosting-identity-main > span").first(),
  ).toContainText("Paper");
  await expect(page.locator(".status-summary p")).toContainText(
    "Large worlds can take a few minutes to start.",
  );
  state.server.listing = modded;
  state.server.capabilities.loader = "paper";
  await page.reload();
  await expect(
    page.locator(".hosting-identity-main > span").first(),
  ).toContainText("NeoForge");
  await expect(page.locator(".status-summary p")).toContainText(
    "Modded worlds often take several minutes to start.",
  );
  await page.goto(url("/hosting/servers"));
  await expect(page.locator(".inventory-software").first()).toContainText(
    "NeoForge",
  );
});

test("modded worlds tell players exactly how to join", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.software = "neoforge";
  state.server.version = "1.21.1";
  state.server.listing = modded;
  await stubClipboard(page);
  await page.goto(url("/worlds"));
  const card = page.locator(`a.world-card[href="#/worlds/${sid}"]`);
  await expect(card.locator(".world-tags")).toContainText("NeoForge");
  await expect(card.locator(".world-tags")).toContainText("Needs mods");
  await expect(card).toContainText("Long-running modded survival.");
  await card.click();
  const join = page
    .locator("section.card")
    .filter({ has: page.getByRole("heading", { name: "How to join" }) });
  await expect(join.locator(".details-list")).toContainText("NeoForge 21.1.77");
  await expect(
    join.getByRole("link", { name: "Create: Above and Beyond" }),
  ).toHaveAttribute("href", "https://example.test/pack");
  await expect(join.locator(".join-steps li")).toHaveText([
    "Install NeoForge 21.1.77 for Minecraft 1.21.1.",
    "Install the modpack. Get the modpack",
    "Start Minecraft with that modpack, open Multiplayer, add this address and join.",
  ]);
  await expect(join).toContainText(
    "This world uses mods. The normal game cannot join it",
  );
  await expect(join).toContainText("Prism Launcher");
  // The address is the first thing in the card, with its copy button.
  await expect(join.locator(".join-address code")).toHaveText(
    "mods.example.test",
  );
  // "Needs mods" carries its meaning; "Modded" is not repeated beside it.
  await page.goto(url("/worlds"));
  await expect(card.locator(".tag.mods")).toHaveAttribute(
    "title",
    "Players install this world's mods before they can join.",
  );
  await expect(card.locator(".world-tags")).not.toContainText("Modded");
  await card.click();
  await join.getByRole("button", { name: "Copy Minecraft address" }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).__copied))
    .toBe("mods.example.test");
});

test("a direct address replaces the community address for that world only", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.listing = {
    ...state.server.listing,
    connection_mode: "direct",
    direct_address: "modded.example.test:25570",
  };
  await stubClipboard(page);
  await page.goto(url(`/worlds/${sid}`));
  const join = page
    .locator("section.card")
    .filter({ has: page.getByRole("heading", { name: "How to join" }) });
  await expect(join.locator("code")).toHaveText("modded.example.test:25570");
  await join.getByRole("button", { name: "Copy Minecraft address" }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).__copied))
    .toBe("modded.example.test:25570");
  await expect(page.locator(".topbar .connection")).toContainText(
    "example.test:25591",
  );
});

test("Play leads with the address and the next step", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.play = {
    preferred_server_id: sid,
    identity_ready: false,
    game_session: null,
  };
  await page.goto(url("/play"));
  const panel = page.locator(".connect-panel");
  await expect(panel.locator("code")).toHaveText("example.test:25591");
  // Steps for each edition that can join, with host and port apart for Bedrock.
  await expect(panel.locator(".join-editions h3")).toHaveText([
    "Java (computer)",
    "Bedrock (phone, tablet)",
  ]);
  await expect(panel.locator(".join-steps").first().locator("li")).toHaveText([
    "Open Minecraft: Java Edition.",
    "Choose Multiplayer, then Add Server.",
    "Paste the address into Server Address and join.",
  ]);
  await expect(panel.locator(".join-steps").nth(1)).toContainText(
    "Enter example.test as the server address and 25591 as the port.",
  );
  await expect(
    panel.getByRole("link", { name: "Link a game account" }),
  ).toHaveAttribute("href", "#/account/linking");
  state.play = {
    preferred_server_id: sid,
    identity_ready: true,
    game_session: { server_id: sid, client: "java" },
  };
  await page.reload();
  await expect(panel).toContainText(
    "You are in Minecraft now. Choose a world to travel there.",
  );
});

test("appearance follows the device and can be pinned on this device", async ({
  context,
  page,
}) => {
  await mountFixture(context);
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto(url("/account"));
  const html = page.locator("html");
  await expect(html).not.toHaveAttribute("data-theme", /.+/);
  const dark = await page.evaluate(
    () => getComputedStyle(document.body).backgroundColor,
  );
  await page.getByRole("radio", { name: "Light", exact: true }).click();
  await expect(html).toHaveAttribute("data-theme", "light");
  expect(
    await page.evaluate(() => getComputedStyle(document.body).backgroundColor),
  ).not.toBe(dark);
  await page.reload();
  await expect(html).toHaveAttribute("data-theme", "light");
  await expect(
    page.getByRole("radio", { name: "Light", exact: true }),
  ).toHaveAttribute("aria-checked", "true");
  await page.getByRole("radio", { name: "Match device", exact: true }).click();
  await expect(html).not.toHaveAttribute("data-theme", /.+/);
});

test("phones show one conversation at a time with a way back", async ({
  context,
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mountFixture(context);
  await page.goto(url("/timeline?room=" + rid));
  const list = page.getByRole("navigation", { name: "Conversations" });
  await expect(list).toBeHidden();
  await expect(page.getByLabel("Message", { exact: true })).toBeVisible();
  await page.getByRole("link", { name: "Back to conversations" }).click();
  await expect(page).toHaveURL(url("/timeline"));
  await expect(list).toBeVisible();
});

test("the composer sends on Enter but never while an IME is composing", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  await page.goto(url("/timeline?room=" + rid));
  const box = page.getByLabel("Message", { exact: true });
  await box.fill("こんにちは");
  await box.dispatchEvent("keydown", {
    key: "Enter",
    isComposing: true,
    keyCode: 229,
  });
  await page.waitForTimeout(200);
  expect(
    state.commands.filter((c: any) => c.type === "message_send"),
  ).toHaveLength(0);
  await box.press("Shift+Enter");
  await expect(box).toHaveValue("こんにちは\n");
  await box.press("Enter");
  await expect
    .poll(
      () => state.commands.filter((c: any) => c.type === "message_send").length,
    )
    .toBe(1);
});

for (const mode of ["proxy", "direct"] as const) {
  test(`${mode} modded entry without an address reports unavailable details`, async ({
    context,
    page,
  }) => {
    const state = await mountFixture(context);
    state.server.software = "neoforge";
    state.server.listing = {
      ...modded,
      connection_mode: mode,
      proxy_address: null,
      direct_address: null,
    };
    await page.goto(url(`/worlds/${sid}`));
    const join = page
      .locator("section.card")
      .filter({ has: page.getByRole("heading", { name: "How to join" }) });
    await expect(join).toContainText(
      "Connection details are not available yet.",
    );
    await expect(
      join.getByRole("button", { name: "Copy Minecraft address" }),
    ).toHaveCount(0);
    await expect(join).not.toContainText("example.test:25591");
  });
}

test("direct-only vanilla world without an address never advertises the lobby", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.capabilities.proxy_join = false;
  state.server.listing.connection_mode = "direct";
  await page.goto(url(`/worlds/${sid}`));
  const join = page
    .locator("section.card")
    .filter({ has: page.getByRole("heading", { name: "How to join" }) });
  await expect(join).toContainText("Connection details are not available yet.");
  await expect(
    join.getByRole("button", { name: "Copy Minecraft address" }),
  ).toHaveCount(0);
});

test("backup overview controls follow administration permission", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.can_manage = true;
  state.server.can_administer = false;
  await page.goto(url(`/hosting/servers/${sid}`));
  await expect(
    page.getByRole("link", { name: "Backups", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("heading", { name: "Backups", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Back up now", exact: true }),
  ).toHaveCount(0);
  state.server.can_administer = true;
  await page.reload();
  await expect(
    page.getByRole("heading", { name: "Backups", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Back up now", exact: true }),
  ).toBeEnabled();
});

test("selected tabs stay within a scroller offset by the sidebar and content", async ({
  context,
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mountFixture(context);
  await page.addInitScript(() => {
    const style = document.createElement("style");
    style.textContent =
      ".people-tabs { width:240px!important; margin-left:180px!important; } .people-tabs>a { flex:0 0 150px!important; }";
    document.addEventListener("DOMContentLoaded", () =>
      document.head.append(style),
    );
  });
  await page.goto(url("/people/teams"));
  const bar = page.locator(".people-tabs");
  await expect(bar.locator('[aria-current="page"]')).toBeVisible();
  const bounds = await bar.evaluate((element) => {
    const bar = element.getBoundingClientRect();
    const tab = element
      .querySelector('[aria-current="page"]')!
      .getBoundingClientRect();
    return {
      left: tab.left - bar.left,
      right: bar.right - tab.right,
      scroll: element.scrollLeft,
      overflow: element.scrollWidth > element.clientWidth,
    };
  });
  expect(bounds.overflow).toBe(true);
  expect(bounds.scroll).toBeGreaterThan(0);
  expect(bounds.left).toBeGreaterThanOrEqual(-1);
  expect(bounds.right).toBeGreaterThanOrEqual(-1);
});

test("creation offers every pinned runtime and carries its exact build into import setup", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  const fs = await import("node:fs/promises");
  const catalog = JSON.parse(
    await fs.readFile(
      new URL("../../ops/server-runtimes.lock.json", import.meta.url),
      "utf8",
    ),
  );
  const contracts = JSON.parse(
    await fs.readFile(
      new URL("../../tests/contracts/server-listing.json", import.meta.url),
      "utf8",
    ),
  );
  state.presets = catalog.map((runtime: any) => ({
    ...runtime,
    memory_mib: 12288,
    cpu_millis: 6000,
    listing: contracts.find(
      (c: any) =>
        c.name ===
        `pinned-${runtime.software}-${runtime.version}-${runtime.loader_version}`,
    ).listing,
  }));
  state.hosting.limits.memory_mib = 131072;
  state.hosting.limits.cpu_millis = 32000;
  await page.goto(url("/hosting/servers/new"));
  const form = page.locator(".hosting-create-form");
  const version = (value: string) =>
    form.locator(`input[name="minecraft-version"][value="${value}"]`);
  const software = (value: string) =>
    form.locator(`input[name="server-software"][value="${value}"]`);
  const summary = page.locator(".hosting-create-summary");
  // Every pinned row is reachable as version → software → build.
  for (const runtime of catalog) {
    await version(runtime.version).check();
    await software(runtime.software).check();
    const builds = catalog.filter(
      (r: any) =>
        r.software === runtime.software && r.version === runtime.version,
    );
    await expect(form.locator('input[name="build"]')).toHaveCount(
      builds.length,
    );
    await form
      .locator(
        `input[name="build"][value="${runtime.software}/${runtime.version}/${runtime.loader_version}"]`,
      )
      .check();
    await expect(summary).toContainText(
      `${runtime.version} · ${runtime.software === "forge" || runtime.software === "neoforge" || runtime.software === "fabric" ? "loader" : "build"} ${runtime.loader_version}`,
    );
  }
  const help = (value: string) =>
    form.locator(
      `.check-field:has(input[name="server-software"][value="${value}"])`,
    );
  await version("1.19.4").check();
  await expect(help("fabric")).toContainText(
    "These mods run on the server only. Friends join with the normal game.",
  );
  await version("1.20.1").check();
  await expect(help("forge")).toContainText(
    "For large modpacks. Everyone who joins installs the same modpack.",
  );
  await version("1.21.11").check();
  await expect(help("paper")).toContainText(
    "The usual choice. It supports plugins, and friends join with the normal game.",
  );
  await version("1.20.1").check();
  await page.getByLabel("Name", { exact: true }).fill("Rehearsal pack");
  await expect(form.locator(".starting-settings")).toBeVisible();
  await page.getByRole("radio", { name: /Import an existing world/ }).check();
  // An imported server keeps its own settings; none are offered or sent.
  await expect(form.locator(".starting-settings")).toHaveCount(0);
  // The 50 GiB question is answered where storage is chosen.
  await expect(page.locator(".import-storage-hint")).toContainText(
    "about one and a half times the size of the server you are importing",
  );
  await page
    .getByRole("button", { name: "Create server", exact: true })
    .click();
  await expect(page).toHaveURL(/\/import$/);
  const created = state.commands.find((c: any) => c.type === "server_create");
  expect(created).toMatchObject({
    software: "forge",
    version: "1.20.1",
    loader_version: "47.4.10",
  });
  expect(created).not.toHaveProperty("settings");
});

test("server owners see multi-gigabyte administrator import progress and no submit control", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.administrator = false;
  state.server.runtime_ref = "folia:1.21.11:14";
  state.importReport = {
    state: "pending",
    job_id: sid,
    identities: [],
    job: {
      id: sid,
      kind: "server.import",
      state: "leased",
      can_inspect: false,
      progress: {
        phase: "receiving",
        bytes_done: 8 * 1073741824,
        bytes_total: 55 * 1073741824,
      },
    },
  };
  await page.goto(url(`/hosting/servers/${sid}/import`));
  await expect(
    page.getByText("8.00 GiB of 55.00 GiB", { exact: false }),
  ).toBeVisible();
  await expect(page.getByRole("progressbar")).toHaveAttribute(
    "value",
    String(8 * 1073741824),
  );
  await expect(page.getByText("14% copied", { exact: true })).toBeVisible();
  await expect(page.locator(".import-stages [aria-current=step]")).toHaveText(
    "2Copy and verify",
  );
  await expect(
    page.getByText("You can close this page; the import keeps going.", {
      exact: false,
    }),
  ).toBeVisible();
  // While it runs there is nothing for the owner to hand over or submit.
  await expect(page.getByText("Server ID", { exact: true })).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Verify and import" }),
  ).toHaveCount(0);
  expect(
    state.requests.some((r: any) => String(r).includes(`/api/v1/jobs/${sid}`)),
  ).toBe(false);
});

test("server settings save the exact pack reference through the implemented metadata command", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  await page.goto(url(`/hosting/servers/${sid}/settings`));
  await page
    .getByLabel("World description", { exact: true })
    .fill("Machines and gardens");
  await page
    .getByRole("combobox", { name: "Directory category", exact: true })
    .selectOption("modded");
  await page
    .getByLabel("Modpack name", { exact: true })
    .fill("Community Create");
  await page
    .getByLabel("Exact modpack version", { exact: true })
    .fill("6.0.10");
  await page
    .getByLabel("Modpack link (HTTPS)", { exact: true })
    .fill("https://example.test/pack");
  await page
    .getByLabel("Sleep after inactivity (seconds)", { exact: true })
    .fill("1800");
  await page
    .getByRole("button", { name: "Save join details", exact: true })
    .click();
  await expect
    .poll(() =>
      state.commands.filter((c: any) => c.type === "server_runtime_metadata"),
    )
    .toEqual([
      {
        type: "server_runtime_metadata",
        id: sid,
        description: "Machines and gardens",
        category: "modded",
        idle_seconds: 1800,
        modpack: {
          name: "Community Create",
          version: "6.0.10",
          url: "https://example.test/pack",
        },
      },
    ]);
  await expect(
    page.getByRole("region", { name: "How players join", exact: true }),
  ).toContainText("Community Create 6.0.10");
});

test("creation searches and filters a wide version list and submits the chosen row", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.hosting.limits.memory_mib = 16384;
  state.hosting.limits.cpu_millis = 8000;
  const row = (software: string, version: string, loader_version: string) => ({
    software,
    version,
    loader_version,
    java: 21,
    memory_mib: 4096,
    cpu_millis: 2000,
  });
  state.presets = [
    row("paper", "26.3-snapshot-2", "1"),
    row("paper", "26.2", "129"),
    row("purpur", "26.2", "2633"),
    row("paper", "1.21.11", "132"),
    row("paper", "1.21.11", "130"),
    row("paper", "1.21.11-rc1", "4"),
    row("fabric", "1.21.11", "0.19.3"),
    row("fabric", "1.20.1", "0.18.0"),
    ...Array.from({ length: 20 }, (_, i) =>
      row("paper", `1.${19 - Math.floor(i / 5)}.${i % 5}`, "1"),
    ),
  ];
  await page.goto(url("/hosting/servers/new"));
  const form = page.locator(".hosting-create-form");
  const rows = form.locator(".version-scroll .version-row");
  const count = form.locator(".version-count");
  const summary = page.locator(".hosting-create-summary");
  // The newest release is the default; previews stay hidden until asked for.
  await expect(form.getByRole("radio", { name: /^26\.2/ })).toBeChecked();
  await expect(summary).toContainText("Paper 26.2 · build 129");
  await expect(count).toHaveText("23 of 25 versions");
  // A long catalogue scrolls inside the picker instead of stretching the form.
  const scroll = form.locator(".version-scroll");
  expect((await scroll.boundingBox())!.height).toBeLessThanOrEqual(330);
  await form.getByLabel("Show snapshots and pre-releases").check();
  await expect(count).toHaveText("25 of 25 versions");
  await expect(rows.first()).toContainText("26.3-snapshot-2");
  await expect(rows.first().locator(".tag")).toHaveText("Snapshot");
  await expect(
    rows.filter({ hasText: "1.21.11-rc1" }).locator(".tag"),
  ).toHaveText("Pre-release");
  const search = form.getByRole("searchbox", { name: "Search versions" });
  await search.fill("1.21");
  await expect(rows.locator(".version-name")).toHaveText([
    "1.21.11",
    "1.21.11-rc1",
  ]);
  await search.fill("no such version");
  await expect(rows).toHaveCount(0);
  await form.getByRole("button", { name: "Clear search" }).click();
  await expect(search).toHaveValue("");
  await expect(count).toHaveText("23 of 25 versions");
  // Choosing a software filters the list and selects that software's newest
  // release; the selected version keeps it when it offers that software.
  const filter = form.getByRole("group", { name: "Filter by server software" });
  await filter.getByRole("button", { name: "Fabric" }).click();
  await expect(rows.locator(".version-name")).toHaveText(["1.21.11", "1.20.1"]);
  await expect(summary).toContainText("Fabric 1.21.11 · loader 0.19.3");
  await form.getByRole("radio", { name: /^1\.20\.1/ }).check();
  await expect(summary).toContainText("Fabric 1.20.1 · loader 0.18.0");
  await filter.getByRole("button", { name: "All software" }).click();
  await form.getByRole("radio", { name: /^1\.21\.11/ }).check();
  await form.locator('input[name="server-software"][value="paper"]').check();
  await expect(form.locator(".build-row .build-name")).toHaveText([
    "build 132",
    "build 130",
  ]);
  await form.locator('input[name="build"][value="paper/1.21.11/130"]').check();
  await form.locator('input[name="name"]').fill("Wide catalogue");
  await form
    .getByRole("button", { name: "Create server", exact: true })
    .click();
  await expect
    .poll(() =>
      state.commands
        .filter((c: any) => c.type === "server_create")
        .map((c: any) => [c.software, c.version, c.loader_version]),
    )
    .toEqual([["paper", "1.21.11", "130"]]);
});
