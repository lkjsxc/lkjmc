// Fixture screenshots for looking at every screen: `node tests/screens.mjs
// [name-filter]` after `npm run build`. Writes <repository>/tmp/screens/.
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";
import { mountFixture, sid, teamId } from "./fixture.mjs";

const out = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../tmp/screens",
);
const filter = process.argv[2] ?? "";
const only = (process.env.SCREENS ?? "1440-light,1440-dark,390-light,390-dark")
  .split(",")
  .filter(Boolean);
const sizes = { 1440: [1440, 900], 390: [390, 844] };
const language = process.env.SCREEN_LANGUAGE ?? "en";
const suffix = language === "en" ? "" : "-" + language;
const hosting = `/hosting/servers/${sid}`;
const running = (state) => {
  state.server.inspection = null;
  state.server.desired = state.server.observed = "running";
  state.server.players = 3;
  state.server.status = {
    ...state.server.status,
    game_state: "running",
    joinable: true,
    actions: {
      ...state.server.status.actions,
      start: { allowed: false, reason: "already_running" },
      stop: { allowed: true, reason: null },
    },
  };
};
const stopped = (state) => {
  state.server.inspection = null;
};
const pages = [
  ["landing", "/play", (state) => (state.failures["/api/v1/me"] = 401)],
  [
    "guide-signed-out",
    "/guide",
    (state) => (state.failures["/api/v1/me"] = 401),
  ],
  ["guide", "/guide"],
  ["play", "/play"],
  ["notifications", "/play/notifications"],
  ["worlds", "/worlds"],
  [
    "worlds-closed",
    "/worlds",
    (s) => {
      const join = (allowed, reason) => ({
        ...s.server.status,
        actions: { ...s.server.status?.actions, join: { allowed, reason } },
      });
      s.worlds = [
        {
          ...s.server,
          name: "lkjmcsmp",
          kind: "official",
          status: join(true, null),
        },
        { ...s.server, id: teamId, status: join(false, "maintenance") },
      ];
    },
  ],
  ["world", `/worlds/${sid}`],
  ["world-land", `/worlds/${sid}/world`, (s) => (s.server.kind = "official")],
  [
    "world-economy",
    `/worlds/${sid}/economy`,
    (s) => (s.server.kind = "official"),
  ],
  [
    "expeditions",
    `/worlds/${sid}/expeditions`,
    (s) => (s.server.kind = "official"),
  ],
  ["friends", "/people"],
  ["teams", "/people/teams"],
  ["team", `/people/teams/${teamId}`],
  ["party", "/people/parties"],
  ["timeline", "/timeline"],
  ["servers", "/hosting/servers"],
  [
    "servers-deleting",
    "/hosting/servers",
    (s) => s.scenario("deleting"),
    "retained",
  ],
  ["create", "/hosting/servers/new"],
  ["overview", hosting, stopped],
  ["overview-running", hosting, running],
  ["console", `${hosting}/console`, running],
  ["logs", `${hosting}/logs`],
  ["files", `${hosting}/files`],
  ["backups", `${hosting}/backups`, (s) => s.scenario("backups")],
  ["backups-empty", `${hosting}/backups`, stopped],
  [
    "backups-restore",
    `${hosting}/backups`,
    (s) => s.scenario("backups"),
    "restore",
  ],
  ["members", `${hosting}/members`],
  ["settings", `${hosting}/settings`, (s) => s.scenario("settings")],
  [
    "settings-delete",
    `${hosting}/settings`,
    (s) => s.scenario("settings"),
    "delete",
  ],
  [
    "settings-game",
    `${hosting}/settings?tab=game`,
    (s) => s.scenario("settings"),
  ],
  [
    "settings-conflict",
    `${hosting}/settings?tab=game`,
    (s) => s.scenario("settings"),
    "conflict",
  ],
  [
    "settings-startup",
    `${hosting}/settings?tab=startup`,
    (s) => s.scenario("settings"),
  ],
  [
    "settings-files",
    `${hosting}/settings?tab=files`,
    (s) => s.scenario("settings"),
  ],
  [
    "settings-managed",
    `${hosting}/settings?tab=managed`,
    (s) => s.scenario("imported"),
  ],
  ["settings-unrecorded", `${hosting}/settings?tab=game`, stopped],
  ["import", `${hosting}/import`, stopped],
  ["import-verified", `${hosting}/import`, (s) => s.scenario("imported")],
  ["account", "/account"],
  ["account-privacy", "/account/privacy"],
  ["account-linking", "/account/linking"],
  ["admin", "/admin"],
  ["admin-ranks", "/admin/ranks"],
  ["admin-operations", "/admin/operations"],
].filter(([name]) => name.includes(filter));

/** Steps that need the page: each leaves the screen in the named state. */
const steps = {
  async conflict(page, state) {
    await page.getByLabel(/Maximum players/).fill("40");
    await page.getByLabel(/Difficulty/).selectOption("peaceful");
    state.settings = {
      ...state.settings,
      revision: state.settings.revision + 1,
      settings: {
        ...state.settings.settings,
        properties: {
          ...state.settings.settings.properties,
          difficulty: "hard",
          "view-distance": "12",
        },
      },
    };
    await page.getByRole("button", { name: "Save settings" }).click();
    await page.locator(".merge-notice").waitFor();
  },
  async delete(page) {
    await page.getByRole("button", { name: "Delete this server" }).click();
    await page.locator(".delete-confirm").scrollIntoViewIfNeeded();
  },
  async retained(page) {
    await page.locator(".retained summary").first().click();
    await page.locator(".retained .backup-row").first().waitFor();
    await page
      .getByRole("button", { name: "Restore as a new server" })
      .first()
      .click();
  },
  async restore(page) {
    await page
      .getByRole("button", { name: "Restore as a new server" })
      .first()
      .click();
  },
};

await fs.mkdir(out, { recursive: true });
const browser = await chromium.launch();
let failed = 0;
for (const variant of only) {
  const [width, theme] = variant.split("-");
  const [w, h] = sizes[width];
  for (const [name, route, prepare, step] of pages) {
    const context = await browser.newContext({
      viewport: { width: w, height: h },
      deviceScaleFactor: 1,
      colorScheme: theme,
      hasTouch: width === "390",
      isMobile: width === "390",
      timezoneId: "Asia/Tokyo",
      locale: language === "ja" ? "ja-JP" : "en-US",
    });
    const state = await mountFixture(context, {
      language,
    });
    prepare?.(state);
    const page = await context.newPage();
    try {
      await page.goto("https://ux.fixture/#" + route);
      await page.waitForLoadState("networkidle");
      await page
        .locator(".loading")
        .first()
        .waitFor({ state: "detached", timeout: 5000 })
        .catch(() => {});
      // Server reads settle through a job; wait for their output.
      if (/console|logs|^files/.test(name))
        await page
          .locator(".output, .file-entry-icon")
          .first()
          .waitFor({ timeout: 12000 })
          .catch(() => {});
      page.setDefaultTimeout(6000);
      if (step) await steps[step](page, state);
      await page.waitForTimeout(250);
      await page.screenshot({
        path: path.join(out, `${name}-${width}-${theme}${suffix}.png`),
        fullPage: !!process.env.FULL,
      });
    } catch (error) {
      failed++;
      console.error(`${name} ${variant}: ${String(error).split("\n")[0]}`);
    }
    await context.close();
  }
}
await browser.close();
console.log(`${pages.length * only.length - failed} screenshots in ${out}`);
process.exitCode = failed ? 1 : 0;
