import { test, expect, type Page } from "@playwright/test";
import { mountFixture, sid } from "./fixture.mjs";
import english from "../../locales/en.json" with { type: "json" };
import japanese from "../../locales/ja.json" with { type: "json" };

const url = (path: string) => "https://ux.fixture/#" + path;
const action = (allowed: boolean, reason: string | null = null) => ({
  allowed,
  reason,
});
function status(overrides: Record<string, any> = {}) {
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
const modded = {
  description: null,
  category: "modded",
  min_version: null,
  loader: "neoforge",
  loader_version: "21.1.265",
  modpack: { name: "Community Create", version: "6.0.10", link: null },
  requires_client_mods: true,
  vanilla_client: false,
  direct_address: "packs.example.test:25593",
  bedrock: false,
  connection_mode: "direct",
  proxy_address: null,
};

test("a failed server says what to do next, once, and offers only what helps", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.inspection = null;
  state.server.error = JSON.stringify({
    id: "system.server_operation_failed",
    params: {},
  });
  state.server.status = status({
    game_state: "error",
    actions: { stop: action(true) },
  });
  await page.goto(url(`/hosting/servers/${sid}`));
  await expect(
    page.getByRole("heading", { name: "Your server needs attention" }),
  ).toBeVisible();
  const card = page.locator(".hosting-runtime");
  await expect(card.getByRole("alert")).toHaveText(
    english["hosting.error_next"],
  );
  await expect(page.getByRole("alert")).toHaveCount(1);
  await expect(
    card.getByRole("button", { name: "Start Minecraft", exact: true }),
  ).toBeEnabled();
  // Nothing is running, so there is nothing to stop.
  await expect(
    card.getByRole("button", { name: "Save and stop", exact: true }),
  ).toHaveCount(0);
  await expect(
    card.getByRole("link", { name: "Open logs", exact: true }),
  ).toHaveAttribute("href", `#/hosting/servers/${sid}/logs`);
  // Other tools keep the state in the identity strip, not a repeated banner.
  await page.goto(url(`/hosting/servers/${sid}/settings`));
  await expect(page.locator(".hosting-identity .status")).toHaveText(
    "Needs attention",
  );
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("a routine start shows one starting state without duplicate controls", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.inspection = null;
  state.server.maintenance = true;
  state.server.status = status({
    machine_state: "running",
    game_state: "starting",
    actions: {
      start: action(false, "maintenance"),
      stop: action(false, "maintenance"),
    },
  });
  state.server.active_operation = {
    id: "start-1",
    kind: "server.start",
    state: "leased",
    progress: {},
    can_inspect: true,
  };
  await page.goto(url(`/hosting/servers/${sid}`));
  await expect(
    page.getByRole("heading", { name: "Minecraft is starting" }),
  ).toBeVisible();
  await expect(page.locator(".hosting-runtime button")).toHaveCount(0);
  await expect(page.locator(".hosting-runtime .notice")).toHaveCount(0);
  await expect(
    page.getByRole("region", { name: "Current operation" }),
  ).toHaveCount(0);
  state.server.active_operation = {
    ...state.server.active_operation,
    state: "waiting",
    created_at: "2026-10-04T00:00:00Z",
    progress: { message: { id: "hosting.wait.start.memory_budget", params: {} } },
  };
  await page.reload();
  const waiting = page.getByRole("region", { name: "Current operation" });
  await expect(waiting.getByText(english["hosting.waiting_label"], { exact: true })).toBeVisible();
  await expect(waiting.getByRole("status")).toHaveText(english["hosting.wait.start.memory_budget"]);
  // An unusual operation is still surfaced.
  state.server.active_operation = {
    ...state.server.active_operation,
    kind: "server.restore",
    state: "leased",
    progress: {},
  };
  await page.reload();
  await expect(
    page.getByRole("region", { name: "Current operation" }),
  ).toBeVisible();
});

test("server cards show a server's own address and copy it without leaving the list", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  await stubClipboard(page);
  state.worlds = [
    {
      ...state.server,
      software: "neoforge",
      version: "1.21.1",
      listing: modded,
      players: 4,
      status: status({
        machine_state: "running",
        game_state: "running",
        joinable: true,
        actions: {
          start: action(false, "already_running"),
          stop: action(true),
        },
      }),
    },
  ];
  await page.goto(url("/hosting/servers"));
  const card = page.locator(".server-row");
  await expect(card.locator(".inventory-software")).toContainText(
    "NeoForge 1.21.1",
  );
  await expect(card.locator(".tag.mods")).toHaveText(/Needs mods/);
  await expect(card.locator(".inventory-players")).toHaveText("4 playing now.");
  await expect(card.locator("code")).toHaveText("packs.example.test:25593");
  // Keyboard order: the server link first, then its copy button.
  await card.getByRole("link", { name: "Workshop" }).focus();
  await page.keyboard.press("Tab");
  const copy = card.getByRole("button", { name: "Copy", exact: true });
  await expect(copy).toBeFocused();
  await page.keyboard.press("Enter");
  await expect
    .poll(() => page.evaluate(() => (window as any).__copied))
    .toBe("packs.example.test:25593");
  await expect(card.getByRole("button")).toHaveText("Copied");
  await expect(page).toHaveURL(url("/hosting/servers"));
});

test("an empty server list leads with creating the first server", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.worlds = [];
  await page.goto(url("/hosting/servers"));
  const empty = page.locator(".hosting-empty");
  await expect(empty.getByRole("heading")).toHaveText(
    "You have no servers yet",
  );
  await expect(
    empty.getByRole("link", { name: "Create a server", exact: true }),
  ).toHaveAttribute("href", "#/hosting/servers/new");
  await expect(
    page.getByRole("link", { name: "Create a server", exact: true }),
  ).toHaveCount(1);
});

test("a world page puts joining first and speaks to players, not operators", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.can_manage = false;
  state.server.can_administer = false;
  state.server.name = "Long Meadow";
  state.play = {
    preferred_server_id: sid,
    identity_ready: true,
    game_session: null,
  };
  await page.goto(url(`/worlds/${sid}`));
  const cards = page.locator(".world-overview-grid > .card");
  await expect(cards.first().getByRole("heading").first()).toHaveText(
    "How to join",
  );
  const join = cards.first();
  await expect(join.locator(".join-address code")).toHaveText(
    "example.test:25591",
  );
  await expect(join.locator(".join-editions h3")).toHaveText([
    "Java (computer)",
    "Bedrock (phone, tablet)",
  ]);
  await expect(join.locator(".join-steps").first()).toContainText(
    "Open Minecraft: Java Edition 1.21.11.",
  );
  // The lobby step is said once, and the asleep world is explained.
  await expect(
    join.getByText(
      "You arrive in the lobby. Type /worlds in chat and choose Long Meadow.",
    ),
  ).toHaveCount(1);
  await expect(join).toContainText(english["join.asleep_note"]);
  await expect(join).toContainText("Not needed — the normal game works");
  // Operator facts stay out of a player's view.
  await expect(page.getByText("Last checked", { exact: true })).toHaveCount(0);
  await expect(join).not.toContainText("Paper");

  state.server.status = status({ game_state: "error" });
  await page.reload();
  await expect(cards.nth(1).locator(".status")).toHaveText("Unavailable");
  await expect(page.locator("main")).not.toContainText("Needs attention");
  await page.goto(url("/worlds"));
  const card = page.locator(".world-card").first();
  await expect(card.locator(".status")).toHaveText("Unavailable");
  await expect(card.locator(".world-meta")).toHaveCount(0);
});

for (const language of ["en", "ja"] as const)
  test(`joining and hosting read naturally in ${language}`, async ({
    context,
    page,
  }) => {
    const catalog: Record<string, string> =
      language === "ja" ? japanese : english;
    const state = await mountFixture(context, { language });
    state.server.inspection = null;
    state.server.players = 3;
    state.server.status = status({
      machine_state: "running",
      game_state: "running",
      joinable: true,
      actions: { start: action(false, "already_running"), stop: action(true) },
    });
    await page.goto(url(`/hosting/servers/${sid}`));
    await expect(page.locator(".status-summary p")).toHaveText(
      catalog["text.players_can_connect_now"] +
        " " +
        catalog["hosting.players_now"].replace("{count}", "3"),
    );
    await expect(page.locator(".join-address small")).toHaveText(
      catalog["join.address"],
    );
    await expect(page.locator(".join-editions h3")).toHaveText([
      catalog["join.java_title"],
      catalog["join.bedrock_title"],
    ]);
    await expect(page.locator(".resource-grid dt")).toHaveText([
      catalog["text.memory"],
      catalog["text.cpu"],
      catalog["hosting.storage"],
    ]);
    await page.goto(url("/worlds"));
    await expect(
      page.locator(".world-card").first().locator(".world-meta"),
    ).toHaveText(catalog["world.players_online"].replace("{count}", "3"));
    if (language === "ja") {
      // Words Minecraft itself uses, and no item-vault word for disk space.
      expect(japanese["join.address"]).toBe("サーバーアドレス");
      expect(japanese["hosting.storage"]).toBe("ストレージ");
      expect(japanese["text.stopping"]).not.toBe(japanese["text.stopped"]);
    }
  });

test("import guides an owner before it starts and reports the result after", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  await stubClipboard(page);
  state.administrator = false;
  state.server.runtime_ref = "paper:1.21.11:116";
  await page.goto(url(`/hosting/servers/${sid}/import`));
  await expect(page.locator(".import-stages [aria-current=step]")).toHaveText(
    "1Prepare",
  );
  // The fixture server has files open, so one requirement is not yet met.
  const checks = page.locator(".import-checks .check");
  await expect(checks.nth(0)).toHaveClass(/met/);
  await expect(checks.nth(2)).not.toHaveClass(/met/);
  await expect(checks.nth(2)).toContainText("Its files are closed — not yet");
  await expect(checks.nth(3)).toContainText("Storage is 16 GiB");
  await expect(
    page.getByRole("heading", {
      name: "Ask an administrator to start the import",
    }),
  ).toBeVisible();
  const reference = page.locator(".import-reference");
  await expect(reference.locator("code")).toHaveText([
    sid,
    "paper:1.21.11:116",
  ]);
  await reference.getByRole("button", { name: "Copy" }).first().click();
  await expect
    .poll(() => page.evaluate(() => (window as any).__copied))
    .toBe(sid);
  await expect(
    page.getByRole("button", { name: "Verify and import" }),
  ).toHaveCount(0);

  state.importReport = {
    state: "verified",
    job_id: sid,
    job: { id: sid, kind: "server.import", state: "succeeded" },
    identities: [
      {
        source: "ops.json",
        native_uuid: "00000000-0000-0000-0000-0000000000aa",
        display_name: "Bea",
        status: "mapped",
      },
      {
        source: "whitelist.json",
        native_uuid: "00000000-0000-0000-0000-0000000000bb",
        display_name: "Cyd",
        status: "pending",
      },
    ],
  };
  await page.reload();
  await expect(page.locator(".import-stages [aria-current=step]")).toHaveText(
    "3Review and start",
  );
  await expect(page.locator(".import-verified")).toContainText(
    "Import complete and verified.",
  );
  await expect(
    page.getByRole("link", { name: "Open Overview", exact: true }),
  ).toHaveAttribute("href", `#/hosting/servers/${sid}`);
  await expect(page.locator(".import-identities li")).toHaveText([
    /Bea\s*Operator\s*Linked to an account here/,
    /Cyd\s*Whitelist\s*Linked when they first join/,
  ]);
  await expect(reference).toHaveCount(0);
});

test("an administrator cannot submit an import until the checklist is met", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.runtime_ref = "paper:1.21.11:116";
  await page.goto(url(`/hosting/servers/${sid}/import`));
  const submit = page.getByRole("button", { name: "Verify and import" });
  await expect(submit).toBeDisabled();
  await expect(page.locator("#import-blocked")).toHaveText(
    "Not ready yet. Finish the checklist above first.",
  );
  state.server.inspection = null;
  await page.reload();
  await expect(submit).toBeEnabled();
  await expect(page.locator("#import-blocked")).toHaveCount(0);
  // The administrator is already here; no values to hand over.
  await expect(page.locator(".import-reference")).toHaveCount(0);
});

test("phone layouts keep copy and preset controls large enough to tap", async ({
  context,
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const state = await mountFixture(context);
  state.worlds = [{ ...state.server, listing: modded }];
  await page.goto(url("/hosting/servers"));
  const copy = page.locator(".server-row").getByRole("button");
  expect((await copy.boundingBox())!.height).toBeGreaterThanOrEqual(40);
  await page.goto(url("/hosting/servers/new"));
  for (const preset of await page
    .locator(".memory-profiles button, .version-row")
    .all())
    expect((await preset.boundingBox())!.height).toBeGreaterThanOrEqual(40);
  // Tabs keep their place whether or not the status pill is shown.
  await page.goto(url(`/hosting/servers/${sid}/console`));
  const tabs = page.locator(".section-nav");
  // The tabs show before the server has loaded; measure once the pill is there.
  await expect(page.locator(".hosting-identity .status")).toBeVisible();
  const withPill = (await tabs.boundingBox())!.y;
  await page.goto(url(`/hosting/servers/${sid}`));
  await expect(page.locator(".hosting-identity")).toBeVisible();
  await expect(page.locator(".hosting-identity .status")).toHaveCount(0);
  expect((await tabs.boundingBox())!.y).toBe(withPill);
});
