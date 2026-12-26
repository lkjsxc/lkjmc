import fs from "node:fs";
import { test, expect, type BrowserContext, type Page } from "@playwright/test";
import { mountFixture, sid, otherSid, aid } from "./fixture.mjs";

const url = (path: string) => "https://ux.fixture/#" + path;
/** The starting settings a new world submits: shown defaults plus overrides. */
const starting = (properties: Record<string, string> = {}) => ({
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
    ...properties,
  },
  configs: {},
  jvm_args: null,
});
const expeditions = `/worlds/${sid}/expeditions`;
const catalogs = {
  en: JSON.parse(
    fs.readFileSync(new URL("../../locales/en.json", import.meta.url), "utf8"),
  ),
  ja: JSON.parse(
    fs.readFileSync(new URL("../../locales/ja.json", import.meta.url), "utf8"),
  ),
};
function japanese(english: string) {
  const id = Object.keys(catalogs.en).find(
    (key) => catalogs.en[key] === english,
  );
  if (!id || !catalogs.ja[id])
    throw new Error("Missing translation for " + english);
  return catalogs.ja[id] as string;
}
async function setup(context: BrowserContext, page: Page) {
  const state = await mountFixture(context);
  await page.clock.install({ time: new Date("2026-10-03T10:00:00Z") });
  return state;
}
async function setupExpeditions(context: BrowserContext, page: Page) {
  const state = await setup(context, page);
  state.server.kind = "official";
  state.server.name = "lkjmcsmp";
  return state;
}
async function tick(page: Page, count = 3) {
  for (let i = 0; i < count; i++) {
    await page.clock.fastForward(2500);
    await page.waitForTimeout(50);
  }
}
const action = (allowed: boolean, reason: string | null = null) => ({
  allowed,
  reason,
});
function serverStatus(overrides: Record<string, any> = {}) {
  return {
    machine_state: "stopped",
    game_state: "stopped",
    observation_fresh: true,
    joinable: false,
    activity: null,
    ...overrides,
    actions: {
      join: action(true),
      start: action(true),
      stop: action(false, "already_stopped"),
      logs: action(true),
      files: action(true),
      ...overrides.actions,
    },
  };
}

test("world selection follows projected identity, session and join permissions without an automatic transfer", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.play = {
    preferred_server_id: otherSid,
    identity_ready: false,
    game_session: null,
  };
  await page.goto(url("/play"));
  await page.getByRole("link", { name: "Second server", exact: true }).click();
  await expect(page).toHaveURL(url(`/worlds/${otherSid}`));
  await expect(
    page.getByRole("link", { name: "Link a game account", exact: true }),
  ).toHaveAttribute("href", "#/account/linking");
  await expect(
    page.getByRole("button", { name: /Join world|Wake and join/ }),
  ).toHaveCount(0);
  expect(
    state.commands.filter((command: any) => command.type === "server_join"),
  ).toHaveLength(0);

  state.play.identity_ready = true;
  await page.reload();
  await expect(page.locator(".topbar .connection")).toBeEnabled();
  await expect(
    page.getByRole("button", { name: /Join world|Wake and join/ }),
  ).toHaveCount(0);
  state.identities = [];
  state.play.game_session = { server_id: sid, client: "java" };
  await page.reload();
  await expect(
    page
      .locator(".world-actions")
      .getByRole("button", { name: "Wake and join", exact: true }),
  ).toBeEnabled();
  state.server.status = serverStatus({
    actions: { join: action(false, "permission_required") },
  });
  await page.reload();
  await expect(page.locator(".world-actions button")).toBeDisabled();
  expect(
    state.commands.filter((command: any) => command.type === "server_join"),
  ).toHaveLength(0);

  state.server.observed = "running";
  state.server.players = 777;
  state.server.status = serverStatus({
    machine_state: "unknown",
    game_state: "unknown",
    observation_fresh: false,
    actions: {
      join: action(false, "observation_stale"),
      start: action(false, "observation_stale"),
      stop: action(false, "observation_stale"),
    },
  });
  await page.reload();
  await expect(page.locator(".world-actions button")).toBeDisabled();
  await page.goto(url("/worlds"));
  await expect(
    page.locator(".world-card").first().locator(".status"),
  ).toHaveText("Checking status");
  await expect(
    page.locator(".world-card").first().locator(".world-meta"),
  ).toContainText("— players online");
  await expect(page.locator(".world-grid")).not.toContainText("777");
  await page.locator(".world-card").first().click();
  const playerCount = page
    .locator(".world-overview-grid .details-list > div")
    .filter({ has: page.getByText("Players online", { exact: true }) });
  await expect(playerCount.locator("dd")).toHaveText("—");
  await expect(page.locator("main")).not.toContainText("777");
});

for (const gameState of ["running", "stopped"]) {
  for (const needsMods of [false, true]) {
    test(`browser travel blocks direct-only ${needsMods ? "modded" : "vanilla"} worlds when ${gameState}`, async ({
      context,
      page,
    }) => {
      const state = await setup(context, page);
      state.play.game_session.server_id = otherSid;
      state.server.status = serverStatus({ game_state: gameState });
      // A stale internal capability and an allowed runtime action cannot override the listing.
      state.server.capabilities.proxy_join = true;
      state.server.listing.connection_mode = "direct";
      state.server.listing.requires_client_mods = needsMods;
      state.server.listing.direct_address = "direct.example.test:25570";
      await page.goto(url(`/worlds/${sid}`));
      const travel = page.locator(".world-actions button");
      await expect(travel).toBeDisabled();
      await expect(page.locator(".world-overview-grid code")).toHaveText(
        "direct.example.test:25570",
      );
      await expect(
        page.getByRole("button", { name: "Copy Minecraft address" }),
      ).toBeEnabled();
      await travel.evaluate((button: HTMLButtonElement) => button.click());
      expect(
        state.commands.filter((command: any) => command.type === "server_join"),
      ).toHaveLength(0);

      state.server.listing.connection_mode = "proxy";
      await page.reload();
      await expect(travel).toBeEnabled();
      await expect(travel).toHaveText(
        gameState === "running" ? "Join world" : "Wake and join",
      );
      await travel.click();
      await expect
        .poll(() =>
          state.commands.filter(
            (command: any) => command.type === "server_join",
          ),
        )
        .toEqual([{ type: "server_join", id: sid }]);
    });
  }
}

test("browser travel requires a listing even when the runtime join action is allowed", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.server.listing = undefined;
  await page.goto(url(`/worlds/${sid}`));
  await expect(page.locator(".world-actions button")).toBeDisabled();
  expect(state.commands).toHaveLength(0);
});

test("offline Play copies the address without submitting a transfer", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.server.name = "建築ワールド";
  state.play = {
    preferred_server_id: sid,
    identity_ready: true,
    game_session: null,
  };
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async (value: string) => {
          (window as any).__copiedAddress = value;
        },
      },
    });
  });
  await page.goto(url("/play"));
  await expect(
    page.getByRole("link", { name: "建築ワールド", exact: true }),
  ).toBeVisible();
  await page.locator(".topbar .connection").click();
  await expect
    .poll(() => page.evaluate(() => (window as any).__copiedAddress))
    .toBe("example.test:25591");
  expect(
    state.commands.filter((command: any) => command.type === "server_join"),
  ).toHaveLength(0);
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("online world selection sends one join and waits for the actual transfer receipt", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.play = {
    preferred_server_id: otherSid,
    identity_ready: true,
    game_session: { server_id: sid, client: "java" },
  };
  state.joinResult = {
    effect: "committed",
    session_id: "session-42",
    server_id: otherSid,
    actual_server_id: otherSid,
  };
  state.pausedJobs = true;
  await page.goto(url("/play"));
  await page.getByRole("link", { name: "Second server", exact: true }).click();
  await expect(page).toHaveURL(url(`/worlds/${otherSid}`));
  await page
    .locator(".world-actions")
    .getByRole("button", { name: "Wake and join", exact: true })
    .click();
  await expect(
    page
      .locator(".world-actions")
      .getByRole("button", { name: "Joining…", exact: true }),
  ).toBeDisabled();
  expect(
    state.commands.filter((command: any) => command.type === "server_join"),
  ).toEqual([{ type: "server_join", id: otherSid }]);
  await page
    .locator(".toast")
    .getByRole("button", { name: "View details", exact: true })
    .click();
  const dialog = page.getByRole("dialog");
  await tick(page);
  await expect(
    dialog.getByText("Transfer completed.", { exact: true }),
  ).toHaveCount(0);
  state.pausedJobs = false;
  await tick(page);
  await expect(
    dialog.getByText("Transfer completed.", { exact: true }),
  ).toBeVisible();
  await dialog.getByText("Full response", { exact: true }).click();
  await expect(dialog.locator(".job-response pre")).toContainText(
    `"actual_server_id": "${otherSid}"`,
  );
  await expect(
    dialog.getByRole("link", { name: "Open server", exact: true }),
  ).toHaveAttribute("href", `#/worlds/${otherSid}`);
  expect(
    state.commands.filter((command: any) => command.type === "server_join"),
  ).toHaveLength(1);
});

test("Worlds gives each world its own title and keeps expeditions under that SMP server", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.server.kind = "official";
  state.server.name = "建築の森";
  await page.goto(url("/worlds"));
  const menu = page.getByRole("navigation", { name: "Main menu", exact: true });
  await expect(
    menu.getByRole("link", { name: "Worlds", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(
    page.getByRole("link", { name: "Expeditions", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("link", { name: "Explore expeditions", exact: true }),
  ).toHaveCount(0);
  const world = page.locator(".world-card").filter({
    has: page.getByRole("heading", { name: "建築の森", exact: true }),
  });
  await world.click();
  await expect(page).toHaveURL(url(`/worlds/${sid}`));
  await expect(page.locator("h1")).toHaveText("建築の森");
  await expect(page).toHaveTitle("建築の森 · lkjsxc.com");
  const tabs = page.getByRole("navigation", { name: "Page menu", exact: true });
  await expect(tabs.getByRole("link")).toHaveText([
    "Overview",
    "World",
    "Economy",
    "Expeditions",
  ]);
  await expect(
    page.getByRole("link", { name: "End expeditions", exact: true }),
  ).toHaveAttribute("href", "#" + expeditions);
  await page
    .getByRole("link", { name: "End expeditions", exact: true })
    .click();
  await expect(page).toHaveURL(url(expeditions));
  await expect(page.locator("h1")).toHaveText("Expeditions");
  await expect(page).toHaveTitle("Expeditions · 建築の森 · lkjsxc.com");
  const breadcrumbs = page.getByRole("navigation", {
    name: "Breadcrumbs",
    exact: true,
  });
  await expect(breadcrumbs.locator("a, [aria-current=page]")).toHaveText([
    "Worlds",
    "建築の森",
    "Expeditions",
  ]);
  await expect(
    tabs.getByRole("link", { name: "Expeditions", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(tabs.locator("[aria-current=page]")).toHaveCount(1);
  await expect(
    menu.getByRole("link", { name: "Worlds", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.locator("main")).not.toContainText("Private End");
  await tabs.getByRole("link", { name: "Overview", exact: true }).click();
  await expect(page).toHaveURL(url(`/worlds/${sid}`));
  await expect(page.locator("h1")).toHaveText("建築の森");
});

test("custom and lobby worlds cannot expose expedition data through nested direct links", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  const id = "00000000-0000-0000-0000-000000000042";
  state.expeditions = [
    {
      id,
      state: "active",
      participants: [{ name: "Private expedition roster" }],
      can_enter: true,
    },
  ];
  for (const kind of ["custom", "lobby"]) {
    state.server.kind = kind;
    await page.goto(url(`/worlds/${sid}`));
    await expect(page.locator("h1")).toHaveText("Workshop");
    await expect(
      page
        .getByRole("navigation", { name: "Page menu", exact: true })
        .getByRole("link", { name: "Expeditions", exact: true }),
    ).toHaveCount(0);
    await expect(
      page.getByRole("link", { name: "End expeditions", exact: true }),
    ).toHaveCount(0);
    for (const suffix of ["", "/journal", "/" + id]) {
      const reads = state.requests.filter(
        (path: string) =>
          path === "/api/v1/view/expedition" ||
          path.startsWith("/api/v1/expeditions"),
      ).length;
      await page.goto(url(expeditions + suffix));
      await expect(page.getByRole("alert")).toContainText(
        "This world is unavailable.",
      );
      await expect(
        page.locator(".expedition-entry, .expedition-preparation"),
      ).toHaveCount(0);
      await expect(page.locator("main")).not.toContainText(
        "Private expedition roster",
      );
      expect(
        state.requests.filter(
          (path: string) =>
            path === "/api/v1/view/expedition" ||
            path.startsWith("/api/v1/expeditions"),
        ),
      ).toHaveLength(reads);
    }
  }
  expect(state.commands).toEqual([]);
});

for (const status of [403, 404])
  test(`expedition detail command ${status} removes private data without waiting for a poll`, async ({
    context,
    page,
  }) => {
    const state = await setupExpeditions(context, page);
    const id = "00000000-0000-0000-0000-000000000042";
    const parentPath = `/api/v1/servers/${sid}`;
    const detailPath = "/api/v1/expeditions/" + id;
    state.expeditions = [
      {
        id,
        state: "active",
        participants: [{ name: "Private expedition roster" }],
        can_enter: true,
      },
    ];
    await page.goto(url(expeditions + "/" + id));
    await expect(page.locator(".expedition-entry")).toContainText(
      "Private expedition roster",
    );
    const readCounts = [parentPath, detailPath].map(
      (path) =>
        state.requests.filter((request: string) => request === path).length,
    );
    state.failures["/api/v1/commands"] = status;
    const command = page.waitForRequest(
      (request) =>
        new URL(request.url()).pathname === "/api/v1/commands" &&
        request.method() === "POST",
    );
    await page
      .getByRole("button", { name: "Enter expedition", exact: true })
      .click();
    expect((await command).postDataJSON().command).toEqual({
      type: "expedition_enter",
      id,
    });
    const error =
      status === 403
        ? "You do not have permission to do this."
        : "The requested item could not be found.";
    await expect(
      page.getByRole("alert").filter({ hasText: error }).first(),
    ).toBeVisible();
    await expect(page.locator(".expedition-entry")).toHaveCount(0);
    await expect(
      page.getByRole("button", { name: "Enter expedition", exact: true }),
    ).toHaveCount(0);
    await expect(page.locator("main")).not.toContainText(
      "Private expedition roster",
    );
    expect(
      [parentPath, detailPath].map(
        (path) =>
          state.requests.filter((request: string) => request === path).length,
      ),
    ).toEqual(readCounts);
  });

test("direct expedition details resolve the SMP parent first and revoke data when the parent fails", async ({
  context,
  page,
}) => {
  const state = await setupExpeditions(context, page);
  const id = "00000000-0000-0000-0000-000000000042";
  const parentPath = `/api/v1/servers/${sid}`;
  const detailPath = "/api/v1/expeditions/" + id;
  state.expeditions = [
    {
      id,
      state: "active",
      participants: [{ name: "Private expedition roster" }],
      can_enter: true,
    },
  ];
  await page.goto(url(expeditions + "/" + id));
  await expect(page.locator(".expedition-entry")).toContainText(
    "Private expedition roster",
  );
  expect(state.requests.indexOf(parentPath)).toBeGreaterThanOrEqual(0);
  expect(state.requests.indexOf(detailPath)).toBeGreaterThan(
    state.requests.indexOf(parentPath),
  );
  const breadcrumbs = page.getByRole("navigation", {
    name: "Breadcrumbs",
    exact: true,
  });
  await expect(breadcrumbs.locator("a, [aria-current=page]")).toHaveText([
    "Worlds",
    "lkjmcsmp",
    "Expeditions",
    "End expedition",
  ]);
  const returnLink = page
    .locator("main a.button.quiet")
    .filter({ hasText: /^Expeditions$/ });
  await expect(returnLink).toHaveAttribute("href", "#" + expeditions);
  await returnLink.click();
  await expect(page).toHaveURL(url(expeditions));
  await expect(page.locator(".expedition-preparation")).toBeVisible();
  await breadcrumbs
    .getByRole("link", { name: "lkjmcsmp", exact: true })
    .click();
  await expect(page).toHaveURL(url(`/worlds/${sid}`));
  await expect(page.locator("h1")).toHaveText("lkjmcsmp");
  await page.goto(url(expeditions + "/" + id));
  await expect(page.locator(".expedition-entry")).toContainText(
    "Private expedition roster",
  );
  const detailReads = state.requests.filter(
    (path: string) => path === detailPath,
  ).length;
  state.failures[parentPath] = 403;
  await tick(page, 7);
  await expect(page.getByRole("alert")).toContainText(
    "You do not have permission to do this.",
  );
  await expect(page.locator(".expedition-entry")).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Enter expedition", exact: true }),
  ).toHaveCount(0);
  await expect(page.locator("main")).not.toContainText(
    "Private expedition roster",
  );
  expect(
    state.requests.filter((path: string) => path === detailPath),
  ).toHaveLength(detailReads);

  for (const failure of ["missing", "mismatched"] as const) {
    if (failure === "missing") state.failures[parentPath] = 404;
    else {
      delete state.failures[parentPath];
      state.server.id = otherSid;
    }
    await page.reload();
    await expect(page.getByRole("alert")).toBeVisible();
    await expect(
      page.locator(".expedition-entry, .expedition-preparation"),
    ).toHaveCount(0);
    expect(
      state.requests.filter((path: string) => path === detailPath),
    ).toHaveLength(detailReads);
  }
  expect(state.commands).toEqual([]);
});

test("expedition preparation reviews the server-owned price and lifetime", async ({
  context,
  page,
}) => {
  const state = await setupExpeditions(context, page);
  state.expeditionCost = { coins: 2750, ender_eyes: 7 };
  state.durationSeconds = 5400;
  await page.goto(url(expeditions));
  await expect(page.locator(".expedition-requirements strong")).toHaveText([
    "2,750",
    "7",
    "1.5",
  ]);
  await page
    .getByRole("button", { name: "Prepare expedition", exact: true })
    .click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading")).toHaveText(
    "Prepare an End expedition",
  );
  await expect(dialog.locator(".modal-note")).toContainText(
    "Reserve 2,750 coins and 7 Eyes of Ender.",
  );
  await expect(dialog.locator(".modal-note")).toContainText(
    "The world closes 1.5 hours after opening.",
  );
  await page
    .getByRole("button", { name: "Reserve and prepare", exact: true })
    .click();
  await expect
    .poll(() =>
      state.commands.filter(
        (command: any) => command.type === "expedition_prepare",
      ),
    )
    .toEqual([{ type: "expedition_prepare" }]);
});

test("expedition preparation shows the roster and wallet while honoring server eligibility", async ({
  context,
  page,
}) => {
  const state = await setupExpeditions(context, page);
  const ready = {
    account_id: aid,
    name: "Alex",
    ready: true,
    online: true,
    in_combat: false,
    occupied: false,
  };
  const friend = { ...ready, account_id: "bea", name: "勇者" };
  const cases = [
    {
      preparation: {
        is_leader: true,
        available_coins: 10000,
        can_prepare: false,
        participants: [ready, { ...friend, online: false }],
      },
      reason: "Must be online in SMP",
    },
    {
      preparation: {
        is_leader: false,
        available_coins: 10000,
        can_prepare: false,
        participants: [ready, friend],
      },
      reason: "Ask your party leader to prepare this Expedition.",
    },
    {
      preparation: {
        is_leader: true,
        available_coins: 499,
        can_prepare: false,
        participants: [ready, friend],
      },
      reason: "More coins needed",
    },
    {
      preparation: {
        is_leader: true,
        available_coins: 10000,
        can_prepare: false,
        participants: [ready, friend],
      },
      reason: "Unavailable",
    },
  ];
  for (const [index, entry] of cases.entries()) {
    state.preparation = entry.preparation;
    if (index === 0) await page.goto(url(expeditions));
    else await page.reload();
    await expect(page.locator(".preparation-roster li strong")).toHaveText([
      "Alex",
      "勇者",
    ]);
    await expect(page.locator(".expedition-preparation")).toContainText(
      `Available: ${entry.preparation.available_coins.toLocaleString("en-US")} coins`,
    );
    await expect(page.locator(".preparation-reason")).toContainText(
      entry.reason,
    );
    await expect(
      page.getByRole("button", { name: "Prepare expedition", exact: true }),
    ).toBeDisabled();
    await expect(page.getByRole("dialog")).toHaveCount(0);
  }
  expect(
    state.commands.filter(
      (command: any) => command.type === "expedition_prepare",
    ),
  ).toHaveLength(0);
  state.preparation = {
    is_leader: true,
    available_coins: 10000,
    can_prepare: true,
    participants: [ready, friend],
  };
  await page.reload();
  await expect(
    page.getByRole("button", { name: "Prepare expedition", exact: true }),
  ).toBeEnabled();
  await expect(page.locator(".preparation-reason")).toHaveCount(0);
});

test("expedition journal pages and scoped details revoke private data and reject late old-session responses", async ({
  context,
  page,
}) => {
  const state = await setupExpeditions(context, page);
  const recent = {
    id: "00000000-0000-0000-0000-000000000042",
    state: "closed",
    participants: [{ name: "Recent explorers" }],
    created_at: "2026-10-03T09:00:00Z",
    can_enter: false,
    can_return: false,
    can_cancel: false,
  };
  const older = {
    id: "00000000-0000-0000-0000-000000000043",
    state: "active",
    participants: [{ name: "Private older roster" }],
    created_at: "2026-10-03T08:00:00Z",
    can_enter: true,
    can_return: false,
    can_cancel: false,
  };
  const cursor = "opaque/older:42";
  state.expeditionPages = {
    latest: { expeditions: [recent], next_cursor: cursor },
    [cursor]: { expeditions: [older], next_cursor: null },
  };
  await page.goto(url(expeditions + "/journal"));
  await expect(page.locator("h1")).toHaveText("Expedition journal");
  const breadcrumbs = page.getByRole("navigation", {
    name: "Breadcrumbs",
    exact: true,
  });
  await expect(breadcrumbs.locator("a, [aria-current=page]")).toHaveText([
    "Worlds",
    "lkjmcsmp",
    "Expeditions",
    "Expedition journal",
  ]);
  await expect(page.locator(".expedition-entry")).toHaveCount(1);
  await expect(page.locator(".expedition-entry")).toContainText(
    "Recent explorers",
  );
  const pagination = page.getByRole("navigation", {
    name: "History pages",
    exact: true,
  });
  await pagination.getByRole("link", { name: "Older", exact: true }).click();
  await expect(page).toHaveURL(
    url(expeditions + "/journal?cursor=" + encodeURIComponent(cursor)),
  );
  await expect(page.locator(".expedition-entry")).toContainText(
    "Private older roster",
  );
  await expect(page.locator("main")).not.toContainText("Recent explorers");
  await expect(
    pagination.getByRole("link", { name: "Older", exact: true }),
  ).toHaveCount(0);
  await expect(
    pagination.getByRole("link", { name: "Latest", exact: true }),
  ).toHaveAttribute("href", "#" + expeditions + "/journal");
  await page
    .locator(".expedition-entry")
    .getByRole("link", { name: "View details", exact: true })
    .click();
  await expect(page).toHaveURL(url(expeditions + "/" + older.id));
  await page.reload();
  await expect(breadcrumbs.locator("a, [aria-current=page]")).toHaveText([
    "Worlds",
    "lkjmcsmp",
    "Expeditions",
    "End expedition",
  ]);
  await expect(
    breadcrumbs.getByRole("link", { name: "Expeditions", exact: true }),
  ).toHaveAttribute("href", "#" + expeditions);
  await expect(
    page
      .getByRole("navigation", { name: "Page menu", exact: true })
      .getByRole("link", { name: "Expeditions", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.locator(".expedition-entry")).toHaveCount(1);
  await expect(
    page.getByRole("button", { name: "Enter expedition", exact: true }),
  ).toBeVisible();
  const detailPath = "/api/v1/expeditions/" + older.id;
  state.failures[detailPath] = 403;
  await tick(page, 7);
  await expect(page.getByRole("alert")).toContainText(
    "You do not have permission to do this.",
  );
  await expect(page.locator(".expedition-entry")).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Enter expedition", exact: true }),
  ).toHaveCount(0);
  await expect(page.locator("main")).not.toContainText("Private older roster");

  delete state.failures[detailPath];
  state.responseDelays[detailPath] = 700;
  const pending = page.waitForRequest(
    (request) => new URL(request.url()).pathname === detailPath,
  );
  await page.getByRole("button", { name: "Reload", exact: true }).click();
  await pending;
  state.failures["/api/v1/me"] = 401;
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(
    page.getByRole("link", { name: "Join the community", exact: true }),
  ).toBeVisible();
  await page.waitForTimeout(900);
  await expect(page.locator(".expedition-entry")).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText("Private older roster");
});

test("missing expedition requirements prevent preparation", async ({
  context,
  page,
}) => {
  const state = await setupExpeditions(context, page);
  state.expeditionCost = null;
  state.durationSeconds = 10800;
  await page.goto(url(expeditions));
  await expect(
    page.getByText(
      "Expedition requirements are unavailable. Try again once the service is ready.",
      { exact: true },
    ),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Prepare expedition", exact: true }),
  ).toBeDisabled();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(
    state.commands.filter(
      (command: any) => command.type === "expedition_prepare",
    ),
  ).toHaveLength(0);
  state.expeditionCost = { coins: 1000, ender_eyes: 12 };
  state.durationSeconds = 0;
  await page.reload();
  await expect(
    page.getByRole("button", { name: "Prepare expedition", exact: true }),
  ).toBeDisabled();
});

test("expedition capabilities govern entry, return, cancellation and the historical journal", async ({
  context,
  page,
}) => {
  const state = await setupExpeditions(context, page);
  state.expeditions = [
    {
      id: "preparing-42",
      state: "preparing",
      participants: [{ name: "準備組" }],
      created_at: "2026-10-03T09:00:00Z",
      can_cancel: true,
      can_enter: false,
      can_return: false,
    },
    {
      id: "active-42",
      state: "active",
      participants: [{ name: "冒険組" }],
      created_at: "2026-10-03T08:00:00Z",
      expires_at: "2026-10-03T11:30:00Z",
      can_cancel: false,
      can_enter: true,
      can_return: false,
    },
    {
      id: "return-42",
      state: "active",
      participants: [{ name: "帰還組" }],
      created_at: "2026-10-03T08:00:00Z",
      expires_at: "2026-10-03T11:30:00Z",
      can_cancel: false,
      can_enter: false,
      can_return: true,
    },
    {
      id: "closed-42",
      state: "closed",
      participants: [{ name: "歴史組" }],
      created_at: "2026-10-01T08:00:00Z",
      can_cancel: false,
      can_enter: false,
      can_return: false,
    },
    {
      id: "refunded-42",
      state: "refunded",
      participants: [{ name: "返却組" }],
      created_at: "2026-10-02T08:00:00Z",
      material_asset: "materials-42",
      can_receive: true,
    },
  ];
  await page.goto(url(expeditions));
  const current = page.locator("section.card").filter({
    has: page.getByRole("heading", {
      name: "Current expeditions",
      exact: true,
    }),
  });
  const journal = page.locator("section.card").filter({
    has: page.getByRole("heading", {
      name: "Expedition journal",
      exact: true,
    }),
  });
  await expect(current.locator(".expedition-entry")).toHaveCount(3);
  await expect(journal.locator(".expedition-entry")).toHaveCount(2);
  const active = current
    .locator(".expedition-entry")
    .filter({ hasText: "冒険組" });
  await expect(active).toContainText("90 minutes remaining");
  await expect(
    active.getByRole("button", { name: "Cancel preparation", exact: true }),
  ).toHaveCount(0);
  await expect(
    active.getByRole("button", { name: "Return to survival", exact: true }),
  ).toHaveCount(0);
  const returning = current
    .locator(".expedition-entry")
    .filter({ hasText: "帰還組" });
  await expect(
    returning.getByRole("button", { name: "Enter expedition", exact: true }),
  ).toHaveCount(0);
  await active
    .getByRole("button", { name: "Enter expedition", exact: true })
    .click();
  await returning
    .getByRole("button", { name: "Return to survival", exact: true })
    .click();
  await expect
    .poll(() =>
      state.commands.filter((command: any) =>
        command.type.startsWith("expedition_"),
      ),
    )
    .toEqual([
      { type: "expedition_enter", id: "active-42" },
      { type: "expedition_return", id: "return-42" },
    ]);
  const closed = journal
    .locator(".expedition-entry")
    .filter({ hasText: "歴史組" });
  await expect(closed.getByRole("button")).toHaveCount(0);
  await journal
    .getByRole("button", { name: "Collect returned items", exact: true })
    .click();
  await expect
    .poll(() =>
      state.commands.find((command: any) => command.type === "asset_receive"),
    )
    .toEqual({ type: "asset_receive", id: "materials-42" });
  await current
    .getByRole("button", { name: "Cancel preparation", exact: true })
    .click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText(
    "Check the result until the refund completes.",
  );
  await dialog
    .getByRole("button", { name: "Cancel and refund", exact: true })
    .click();
  await expect
    .poll(() =>
      state.commands.find(
        (command: any) => command.type === "expedition_cancel",
      ),
    )
    .toEqual({ type: "expedition_cancel", id: "preparing-42" });
});

test("anonymous language switching updates all Landing copy", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.failures["/api/v1/me"] = 401;
  await page.goto(url("/play"));
  const heading = "A world is better with people.";
  const lead =
    "Build a home. Find your people. Set off on an adventure. A Minecraft community that keeps it all connected.";
  await expect(page.locator("h1")).toHaveText(heading);
  await page
    .getByRole("combobox", { name: "Language", exact: true })
    .selectOption("ja");
  await expect(page.locator("html")).toHaveAttribute("lang", "ja");
  await expect(page.locator("h1")).toHaveText(japanese(heading));
  await expect(page.locator(".lead")).toHaveText(japanese(lead));
  await expect(
    page.getByRole("link", {
      name: japanese("Join the community"),
      exact: true,
    }),
  ).toBeVisible();
  await page
    .getByRole("combobox", { name: japanese("Language"), exact: true })
    .selectOption("en");
  await expect(page.locator("h1")).toHaveText(heading);
  await expect(page.locator(".lead")).toHaveText(lead);
});

test("a language change from another tab relocalizes an open dialog and keeps the field draft", async ({
  context,
  page,
}) => {
  await setup(context, page);
  await page.goto(url(`/hosting/servers/${sid}/files`));
  await tick(page);
  const upload = page.locator(".files-workspace input[type=file]");
  await expect(upload).toBeEnabled();
  await upload.setInputFiles({
    name: "資料.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("player-authored file"),
  });
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading")).toHaveText(
    "Apply an uploaded file",
  );
  await dialog
    .getByLabel("Destination in server", { exact: true })
    .fill("資料.txt");
  const other = await context.newPage();
  await other.goto(url("/play"));
  await expect(other.locator("h1")).toHaveText("Play");
  await other.evaluate(() => localStorage.setItem("lkjmc.language", "ja"));
  await expect(page.locator("html")).toHaveAttribute("lang", "ja");
  await expect(dialog.getByRole("heading")).toHaveText(
    japanese("Apply an uploaded file"),
  );
  await expect(
    dialog.getByLabel(japanese("Destination in server"), { exact: true }),
  ).toHaveValue("資料.txt");
  await expect(dialog.locator(".modal-note")).toContainText(
    japanese(
      "The uploaded file is saved. Stop the server before applying it. World ZIPs are extracted into the specified folder.",
    ),
  );
  await expect(
    dialog.getByRole("button", { name: japanese("Apply file"), exact: true }),
  ).toBeVisible();
  await other.close();
});

test("Hosting shows independent host and Minecraft observations and blocks stale power changes", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.server.observed = "running";
  state.server.status = serverStatus({
    machine_state: "running",
    game_state: "stopped",
  });
  await page.goto(url(`/hosting/servers/${sid}`));
  await expect(page.locator(".runtime-phases")).toContainText("Host is awake");
  await expect(
    page.getByRole("heading", { name: "Minecraft is stopped", exact: true }),
  ).toBeVisible();
  // Only the action that applies is offered.
  await expect(
    page.getByRole("button", { name: "Start Minecraft", exact: true }),
  ).toBeEnabled();
  await expect(
    page.getByRole("button", { name: "Save and stop", exact: true }),
  ).toHaveCount(0);
  // Host and Minecraft phases are detail on demand, closed until asked for.
  await expect(page.locator(".runtime-phases")).toBeHidden();
  await page.getByText("Status details", { exact: true }).click();
  await expect(page.locator(".runtime-phases")).toBeVisible();
  // The page states the state once: no second pill beside the heading.
  await expect(page.locator(".hosting-identity .status")).toHaveCount(0);
  await expect(page.locator(".resource-grid")).toContainText("2 GiB");
  await expect(page.locator(".resource-grid")).toContainText("2 vCPU");

  state.server.inspection = null;
  state.server.status = serverStatus({
    machine_state: "unknown",
    game_state: "running",
    joinable: true,
    actions: { start: action(false, "already_running"), stop: action(true) },
  });
  await page.reload();
  await expect(page.locator(".runtime-phases")).toContainText(
    "Host status unknown",
  );
  await expect(page.locator(".runtime-phases")).toContainText(
    "Ready for players",
  );
  await expect(
    page.getByRole("heading", { name: "Minecraft is running", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Start Minecraft", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Save and stop", exact: true }),
  ).toBeEnabled();

  state.server.status = serverStatus({
    machine_state: "unknown",
    game_state: "unknown",
    observation_fresh: false,
    joinable: false,
    actions: {
      start: action(false, "observation_stale"),
      stop: action(false, "observation_stale"),
    },
  });
  await page.reload();
  await expect(
    page.getByRole("heading", { name: "Checking your server", exact: true }),
  ).toBeVisible();
  await expect(page.locator(".runtime-phases")).not.toContainText(
    "Ready for players",
  );
  // Nothing can be done yet, so no power button is shown; the reason is.
  await expect(
    page.getByRole("button", { name: "Start Minecraft", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Save and stop", exact: true }),
  ).toHaveCount(0);
  await expect(page.locator(".hosting-runtime .notice")).toHaveText(
    catalogs.en["text.wait_for_a_current_observation_before_changing_power"],
  );
  expect(
    state.commands.filter((command: any) =>
      ["server_start", "server_stop"].includes(command.type),
    ),
  ).toHaveLength(0);
});

test("Hosting exposes coarse operations without granting access to another actor's details", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  state.administrator = false;
  state.server.inspection = null;
  state.server.status = serverStatus({
    actions: {
      start: action(false, "restore_in_progress"),
      stop: action(false, "restore_in_progress"),
    },
  });
  state.server.active_operation = {
    id: "restore-42",
    kind: "server.restore",
    state: "waiting",
    progress: { phase: "restoring" },
    can_inspect: false,
  };
  await page.goto(url(`/hosting/servers/${sid}`));
  const operation = page.getByRole("region", {
    name: "Current operation",
    exact: true,
  });
  await expect(operation.getByRole("heading")).toHaveText(
    "Restore as a new server",
  );
  await expect(
    operation.getByRole("button", { name: "View details", exact: true }),
  ).toHaveCount(0);
  await expect(
    operation.getByRole("link", { name: "Open logs", exact: true }),
  ).toHaveAttribute("href", `#/hosting/servers/${sid}/logs`);
  expect(state.jobGets).not.toContain("restore-42");

  state.server.active_operation = null;
  state.server.operation_status = {
    id: "console-42",
    kind: "server.console",
    state: "failed",
    phase: "delivery_unknown",
    terminal: true,
    outcome: "delivery_unknown",
    automatic_retry: false,
    can_inspect: false,
  };
  await page.reload();
  await expect(operation).toContainText(
    "This command may have been delivered. Check the logs before sending a new command.",
  );
  await expect(
    operation.getByRole("button", { name: /Retry|Send command/ }),
  ).toHaveCount(0);
  expect(
    state.commands.filter((command: any) => command.type === "server_console"),
  ).toHaveLength(0);
});

test("Hosting inventory separates owned allocations from active reservations and uses projected creation eligibility", async ({
  context,
  page,
}) => {
  const state = await setup(context, page);
  await page.goto(url("/hosting/servers"));
  const capacity = page.locator(".hosting-capacity");
  await expect(capacity.locator("dt")).toHaveText([
    "Owned servers",
    "Allocated storage",
    "Active servers",
    "Reserved memory",
    "Reserved CPU",
  ]);
  await expect(capacity.locator("dd")).toHaveText([
    "1 / 3",
    "16 GiB / 32 GiB",
    "1 / 2",
    "2 GiB / 4 GiB",
    "2 vCPU / 4 vCPU",
  ]);
  // The allowance is detail on demand below the servers, not a header.
  await expect(capacity).toBeHidden();
  await page.getByText("Your allowance", { exact: true }).click();
  await expect(capacity).toBeVisible();
  await expect(page.locator(".hosting-collection-toolbar")).toContainText(
    "1 of 3 servers",
  );
  const inventory = page.locator(".server-cards");
  await expect(inventory.getByRole("listitem")).toHaveCount(2);
  await expect(page.getByRole("table")).toHaveCount(0);
  const card = inventory.locator(".server-row").first();
  await expect(card.getByRole("heading")).toHaveText("Workshop");
  await expect(card.locator(".inventory-software")).toHaveText("Paper 1.21.11");
  await expect(inventory.locator(".status").first()).toHaveText("Stopped");
  await expect(inventory).not.toContainText("Asleep");
  // A lobby-routed server has no address of its own to copy.
  await expect(card.getByRole("button")).toHaveCount(0);
  await expect(
    page
      .locator(".hosting-collection")
      .getByRole("link", { name: "Create a server", exact: true }),
  ).toBeVisible();

  // Eligibility can be denied even when the numeric allowance has room.
  state.hosting.can_create = false;
  state.hosting.creation_blocked_reason = { id: "error.forbidden", params: {} };
  state.worlds = [];
  await page.reload();
  await expect(
    page.getByRole("button", { name: "Create a server", exact: true }),
  ).toBeDisabled();
  await expect(page.locator(".hosting-eligibility")).toHaveText(
    "You do not have permission to do this.",
  );
  await expect(page.locator(".hosting-empty")).toContainText(
    "An administrator can invite you to an existing server.",
  );
  await page.goto(url("/hosting/servers/new"));
  await expect(page.locator(".hosting-create input").first()).toBeDisabled();
  await expect(
    page.getByRole("button", { name: "Create server", exact: true }),
  ).toBeDisabled();
  expect(
    state.commands.filter((c: any) => c.type === "server_create"),
  ).toHaveLength(0);
});

for (const language of ["en", "ja"] as const)
  test(`Hosting creation retains software drafts and submits exact GiB/vCPU allocations in ${language}`, async ({
    context,
    page,
  }) => {
    const state = await mountFixture(context, { language });
    await page.setViewportSize({ width: 320, height: 900 });
    state.hosting.minimum_server_storage_mib = 4096;
    state.hosting.remaining.storage_mib = 8192;
    await page.goto(url("/hosting/servers/new"));
    const form = page.locator(".hosting-create-form");
    const name = form.locator('input[name="name"]');
    const memory = form.locator('input[name="memory"]');
    const cpu = form.locator('input[name="cpu"]');
    const storage = form.locator('input[name="storage"]');
    const visibility = form.locator("select").last();
    const version = (value: string) =>
      form.locator(`input[name="minecraft-version"][value="${value}"]`);
    await expect(version("1.21.11")).toBeChecked();
    await expect(memory).toHaveAttribute("min", "0.5");
    await expect(memory).toHaveAttribute("max", "4");
    await expect(cpu).toHaveAttribute("min", "1");
    await expect(cpu).toHaveAttribute("step", "1");
    await expect(storage).toHaveValue("4");
    await expect(storage).toHaveAttribute("max", "8");
    await name.fill("Workshop draft");
    await memory.fill("1.5");
    await cpu.fill("2");
    await storage.fill("6.5");
    await visibility.selectOption("invite");
    await form.locator('select[name="gamemode"]').selectOption("creative");
    await form.locator('input[name="level-seed"]').fill("draft seed");
    await version("custom").check();
    await form.locator('input[name="version"]').fill("1.21.11-custom");
    await version("1.21.11").check();
    await expect(form.locator('input[name="version"]')).toHaveCount(0);
    await expect(name).toHaveValue("Workshop draft");
    await expect(memory).toHaveValue("1.5");
    await expect(cpu).toHaveValue("2");
    await expect(storage).toHaveValue("6.5");
    await expect(visibility).toHaveValue("invite");
    await version("custom").check();
    await expect(form.locator('input[name="version"]')).toHaveValue(
      "1.21.11-custom",
    );
    await expect(form.locator('input[name="level-seed"]')).toHaveValue(
      "draft seed",
    );
    await expect(page.locator(".hosting-create-summary")).toContainText(
      "1.5 GiB",
    );
    const dimensions = await page.evaluate(() => ({
      client: document.documentElement.clientWidth,
      scroll: document.documentElement.scrollWidth,
    }));
    expect(dimensions.scroll).toBeLessThanOrEqual(dimensions.client);

    state.failNext.server_create = { id: "error.forbidden", params: {} };
    const submit = form.getByRole("button", {
      name: catalogs[language]["text.create_server"],
      exact: true,
    });
    await submit.click();
    await expect(form.getByRole("alert")).toHaveText(
      catalogs[language]["error.forbidden"],
    );
    await expect(name).toHaveValue("Workshop draft");
    await expect(storage).toHaveValue("6.5");
    state.delays.server_create = 300;
    await submit.click();
    await expect(
      form.getByRole("button", {
        name: catalogs[language]["hosting.create_loading"],
        exact: true,
      }),
    ).toBeDisabled();
    await expect(page).toHaveURL(url(`/hosting/servers/${otherSid}`));
    expect(
      state.commands.filter((c: any) => c.type === "server_create"),
    ).toEqual([
      {
        type: "server_create",
        community: null,
        name: "Workshop draft",
        software: "custom",
        version: "1.21.11-custom",
        loader_version: null,
        memory_mib: 1536,
        cpu_millis: 2000,
        storage_mib: 6656,
        visibility: "invite",
        settings: starting({
          gamemode: "creative",
          "level-seed": "draft seed",
        }),
      },
      {
        type: "server_create",
        community: null,
        name: "Workshop draft",
        software: "custom",
        version: "1.21.11-custom",
        loader_version: null,
        memory_mib: 1536,
        cpu_millis: 2000,
        storage_mib: 6656,
        visibility: "invite",
        settings: starting({
          gamemode: "creative",
          "level-seed": "draft seed",
        }),
      },
    ]);
  });

for (const build of ["116", "130", "132"])
  test(`Hosting submits Paper's selected build ${build} with runtime resource defaults`, async ({
    context,
    page,
  }) => {
    const state = await mountFixture(context);
    const catalog = JSON.parse(
      fs.readFileSync(
        new URL("../../ops/server-runtimes.lock.json", import.meta.url),
        "utf8",
      ),
    );
    state.presets = catalog
      .filter((p: any) => p.software === "paper" && p.version === "1.21.11")
      .map((p: any) => ({ ...p, memory_mib: 4096, cpu_millis: 2000 }));
    await page.goto(url("/hosting/servers/new"));
    const form = page.locator(".hosting-create-form");
    const buildChoice = form.locator('input[name="build"]');
    const buildRows = form.locator(".build-row");
    const memory = form.locator('input[name="memory"]');
    const cpu = form.locator('input[name="cpu"]');
    await expect(form.getByRole("radio", { name: /^1\.21\.11/ })).toBeChecked();
    await expect(form.getByRole("radio", { name: /^Paper/ })).toBeChecked();
    // Builds are named as builds, newest first; Java is shown, not chosen.
    await expect(buildRows.locator(".build-name")).toHaveText([
      "build 132",
      "build 130",
      "build 116",
    ]);
    await expect(buildRows.first()).toContainText("Newest");
    await expect(buildRows.first()).toContainText("Java 21");
    await expect(
      form.locator('input[name="build"][value="paper/1.21.11/132"]'),
    ).toBeChecked();
    await expect(buildChoice).toHaveCount(3);
    await form
      .locator(`input[name="build"][value="paper/1.21.11/${build}"]`)
      .check();
    await expect(page.locator(".hosting-create-summary")).toContainText(
      `Paper 1.21.11 · build ${build}`,
    );
    await expect(
      form.getByRole("radio", { name: /^Paper/ }),
    ).toHaveAccessibleName(
      "Paper " + catalogs.en["hosting.software_help.paper"],
    );
    await expect(memory).toHaveValue("4");
    await expect(memory).toHaveAttribute("min", "4");
    await expect(cpu).toHaveValue("2");
    await expect(cpu).toHaveAttribute("min", "2");
    await expect(memory.locator("..")).toContainText("At least 4 GiB");
    await expect(cpu.locator("..")).toContainText("At least 2 vCPU");
    await form.locator('input[name="name"]').fill("Paper build");
    const submit = form.getByRole("button", {
      name: "Create server",
      exact: true,
    });
    for (const [field, invalid, valid] of [
      [memory, "3", "4"],
      [cpu, "1", "2"],
    ] as const) {
      await field.fill(invalid);
      await submit.click();
      expect(
        state.commands.filter((c: any) => c.type === "server_create"),
      ).toHaveLength(0);
      expect(
        await field.evaluate(
          (e: HTMLInputElement) => e.validity.rangeUnderflow,
        ),
      ).toBe(true);
      await field.fill(valid);
    }
    await submit.click();
    await expect(page).toHaveURL(url(`/hosting/servers/${otherSid}`));
    expect(
      state.commands.filter((c: any) => c.type === "server_create"),
    ).toEqual([
      {
        type: "server_create",
        community: null,
        name: "Paper build",
        software: "paper",
        version: "1.21.11",
        loader_version: build,
        memory_mib: 4096,
        cpu_millis: 2000,
        storage_mib: 1024,
        visibility: "private",
        settings: starting(),
      },
    ]);
  });

test("Hosting runtime switching raises minima, preserves larger drafts, and blocks insufficient allowances", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.hosting.limits.memory_mib = 16384;
  state.hosting.limits.cpu_millis = 8000;
  state.presets = [
    {
      software: "paper",
      version: "1.21.11",
      loader_version: "130",
      java: 21,
      memory_mib: 4096,
      cpu_millis: 2000,
    },
    {
      listing: { requires_client_mods: true },
      software: "forge",
      version: "1.20.1",
      loader_version: "47.4.10",
      java: 17,
      memory_mib: 12288,
      cpu_millis: 6000,
    },
  ];
  await page.goto(url("/hosting/servers/new"));
  const form = page.locator(".hosting-create-form");
  const version = (value: string) =>
    form.locator(`input[name="minecraft-version"][value="${value}"]`);
  const memory = form.locator('input[name="memory"]');
  const cpu = form.locator('input[name="cpu"]');
  // Newest first, each version naming the software it offers.
  await expect(form.locator(".version-row")).toHaveText([
    "1.21.11Paper",
    "1.20.1Forge",
    catalogs.en["hosting.other_version"] + catalogs.en["text.custom_jar"],
  ]);
  await expect(form.locator(".version-count")).toHaveText("2 of 2 versions");
  await version("1.20.1").check();
  await expect(page.locator(".hosting-create-summary")).toContainText(
    "Forge 1.20.1 · loader 47.4.10",
  );
  await expect(form.getByRole("radio", { name: /^Forge/ })).toBeChecked();
  await expect(form.locator(".build-row .build-name")).toHaveText(
    "loader 47.4.10",
  );
  await expect(
    form.locator(".check-field").filter({ hasText: "Forge" }),
  ).toContainText(catalogs.en["hosting.software_help.forge"]);
  await expect(memory).toHaveValue("12");
  await expect(memory).toHaveAttribute("min", "12");
  await expect(cpu).toHaveValue("6");
  await expect(cpu).toHaveAttribute("min", "6");
  await memory.fill("14");
  await cpu.fill("7");
  await version("1.21.11").check();
  await expect(memory).toHaveValue("14");
  await expect(cpu).toHaveValue("7");
  await version("custom").check();
  await expect(memory).toHaveAttribute("min", "0.5");
  await expect(cpu).toHaveAttribute("min", "1");
  await memory.fill("1");
  await cpu.fill("1");
  await version("1.20.1").check();
  await expect(memory).toHaveValue("12");
  await expect(cpu).toHaveValue("6");

  state.hosting.limits.memory_mib = 4096;
  state.hosting.limits.cpu_millis = 4000;
  await page.reload();
  await version("1.20.1").check();
  await form.locator('input[name="name"]').fill("Too large");
  await form
    .getByRole("button", { name: "Create server", exact: true })
    .click();
  await expect(memory).toHaveAttribute("min", "12");
  await expect(memory).toHaveAttribute("max", "4");
  expect(
    await memory.evaluate((e: HTMLInputElement) => e.validity.rangeOverflow),
  ).toBe(true);
  expect(
    state.commands.filter((c: any) => c.type === "server_create"),
  ).toHaveLength(0);
});
