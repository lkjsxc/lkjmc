import { test, expect, type Page } from "@playwright/test";
import { mountFixture, sid, otherSid } from "./fixture.mjs";

test.use({ timezoneId: "UTC" });
const url = (path: string) => "https://ux.fixture/#" + path;
const settings = (tab = "") =>
  url(`/hosting/servers/${sid}/settings${tab ? "?tab=" + tab : ""}`);
const last = (state: any, type: string) =>
  state.commands.filter((c: any) => c.type === type).at(-1);
const row = (page: Page, key: string) =>
  page
    .locator(".setting-row")
    .filter({ has: page.getByText(key, { exact: true }) });

test("game settings are typed, save the whole document and wait for a restart", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  await page.goto(settings("game"));
  // Numbers are numbers, switches are switches, choices are choices.
  const players = page.getByLabel(/Maximum players/);
  await expect(players).toHaveAttribute("type", "number");
  await expect(players).toHaveValue("20");
  await expect(page.getByLabel(/Player combat/)).toBeChecked();
  await expect(page.getByLabel(/Difficulty/)).toHaveValue("normal");
  // A seed is text even though it looks like a number.
  await expect(row(page, "level-seed").locator("input")).not.toHaveAttribute(
    "type",
    "number",
  );
  const save = page.getByRole("button", { name: "Save settings" });
  await expect(save).toBeDisabled();

  await players.fill("0");
  await expect(row(page, "max-players").getByRole("alert")).toHaveText(
    "Enter a whole number from 1 to 1000.",
  );
  await expect(page.locator(".save-bar")).toContainText(
    "1 to fix before saving",
  );
  expect(state.commands.some((c: any) => c.type === "server_settings")).toBe(
    false,
  );
  await players.fill("40");
  await page.getByLabel(/Hardcore/).check();
  await expect(page.locator(".save-bar")).toContainText("2 unsaved");
  await expect(row(page, "max-players")).toHaveClass(/changed/);

  // Removing a key can be undone until it is saved.
  await page.getByRole("button", { name: "Remove resource-pack" }).click();
  await expect(row(page, "resource-pack")).toContainText("Removed");
  await row(page, "resource-pack")
    .getByRole("button", { name: "Undo" })
    .click();
  await expect(page.locator(".save-bar")).toContainText("2 unsaved");

  await save.click();
  await expect(page.locator(".save-bar")).toContainText("Saved");
  const sent = last(state, "server_settings");
  expect(sent.expected_revision).toBe(4);
  expect(sent.settings.properties["max-players"]).toBe("40");
  expect(sent.settings.properties.hardcore).toBe("true");
  // Unknown keys, config mappings and launch arguments travel untouched.
  expect(sent.settings.properties["custom-plugin-key"]).toBe("kept");
  expect(sent.settings.configs["spigot.yml"].messages.restart).toBe(
    "Server is restarting",
  );
  expect(sent.settings.jvm_args).toEqual([
    "-Xms512M",
    "-Xmx1G",
    "-XX:+UseG1GC",
    "-XX:MaxGCPauseMillis=200",
    "-Dfile.encoding=UTF-8",
  ]);
  const notice = page.locator(".restart-notice");
  await expect(notice).toContainText(
    "Saved settings take effect when Minecraft starts.",
  );
  await expect(notice).toContainText("Saved revision 5 · in use 3");
  await notice.getByRole("button", { name: "Start Minecraft" }).click();
  expect(last(state, "server_start").id).toBe(sid);
});

test("a discarded draft can be brought back", async ({ context, page }) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  await page.goto(settings("game"));
  await page.getByLabel(/Server list message/).fill("Reopening soon");
  await page.getByRole("button", { name: "Discard" }).click();
  await expect(page.getByLabel(/Server list message/)).toHaveValue(
    "Workshop: builders welcome",
  );
  await expect(page.locator(".save-bar")).toContainText("Changes discarded");
  await page.locator(".save-bar").getByRole("button", { name: "Undo" }).click();
  await expect(page.getByLabel(/Server list message/)).toHaveValue(
    "Reopening soon",
  );
  // Edits follow the owner across the settings tabs.
  await page.getByRole("link", { name: "Startup" }).click();
  await expect(page.locator(".save-bar")).toContainText("1 unsaved");
  await page.getByRole("link", { name: "Game" }).click();
  await expect(page.getByLabel(/Server list message/)).toHaveValue(
    "Reopening soon",
  );
});

test("a revision saved elsewhere is merged, the clash is shown, and nothing is lost", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  await page.goto(settings("game"));
  await page.getByLabel(/Maximum players/).fill("40");
  await page.getByLabel(/Difficulty/).selectOption("peaceful");
  // Someone else saves revision 5 with a clashing and a separate change.
  state.settings = {
    ...state.settings,
    revision: 5,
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
  const notice = page.locator(".merge-notice");
  await expect(notice).toContainText("Someone else saved settings");
  await expect(notice.locator("li")).toHaveCount(1);
  await expect(notice.locator("li")).toContainText(
    "theirs hard · yours peaceful",
  );
  // Their separate change arrived; my edits are still in the form.
  await expect(page.getByLabel(/View distance/)).toHaveValue("12");
  await expect(page.getByLabel(/Maximum players/)).toHaveValue("40");
  await expect(page.getByLabel(/Difficulty/)).toHaveValue("peaceful");
  expect(state.settings.revision).toBe(5);

  await notice.getByRole("button", { name: "Use theirs" }).click();
  await expect(page.getByLabel(/Difficulty/)).toHaveValue("hard");
  await expect(page.locator(".save-bar")).toContainText("1 unsaved");
  await page.getByRole("button", { name: "Save settings" }).click();
  await expect(page.locator(".save-bar")).toContainText("Saved");
  const sent = last(state, "server_settings");
  expect(sent.expected_revision).toBe(5);
  expect(sent.settings.properties).toMatchObject({
    difficulty: "hard",
    "view-distance": "12",
    "max-players": "40",
  });
});

test("a busy server keeps the draft and says why it cannot save", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  await page.goto(settings("game"));
  await page.getByLabel(/Maximum players/).fill("12");
  // The host starts other work after the page was read.
  state.server.maintenance = true;
  await page.getByRole("button", { name: "Save settings" }).click();
  await expect(page.locator(".save-bar").getByRole("alert")).toContainText(
    "Not saved: the server is busy",
  );
  await expect(page.getByLabel(/Maximum players/)).toHaveValue("12");
  await expect(page.locator(".merge-notice")).toHaveCount(0);
});

test("open files block saving before anything is sent", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  state.server.inspection = {
    id: "fixture-inspection",
    state: "ready",
    guest_ready: true,
    expires_at: "2026-10-03T10:10:00Z",
  };
  await page.goto(settings("game"));
  await page.getByLabel(/Maximum players/).fill("12");
  await expect(page.locator(".save-bar")).toContainText("Close Files to save.");
  await expect(
    page.getByRole("button", { name: "Save settings" }),
  ).toBeDisabled();
});

test("startup memory is edited as numbers within the server's allowance", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  await page.goto(settings("startup"));
  const maximum = page.getByLabel("Maximum memory (-Xmx)", { exact: true });
  await expect(maximum).toHaveAttribute("type", "number");
  await expect(maximum).toHaveValue("1");
  await expect(page.getByLabel("Maximum memory (-Xmx) unit")).toHaveValue("g");
  await expect(page.locator(".field-help").first()).toHaveText(
    "Up to 1024 MiB of this server's 2048 MiB can go to Minecraft.",
  );
  await maximum.fill("2");
  await expect(page.locator(".heap-field").getByRole("alert")).toHaveText(
    "At most 1024 MiB fits this server.",
  );
  await maximum.fill("1");
  await page.getByLabel("Initial memory (-Xms)", { exact: true }).fill("768");
  const flags = page.getByLabel("Other JVM flags");
  await flags.fill("-XX:+UseZGC\n-jar");
  await expect(page.getByRole("alert")).toHaveText(
    "-jar is set by lkjsxc.com and cannot be used here.",
  );
  await flags.fill("-XX:+UseZGC\n\n-Dfile.encoding=UTF-8");
  await page.getByRole("button", { name: "Save settings" }).click();
  await expect(page.locator(".save-bar")).toContainText("Saved");
  expect(last(state, "server_settings").settings.jvm_args).toEqual([
    "-Xms768M",
    "-Xmx1G",
    "-XX:+UseZGC",
    "-Dfile.encoding=UTF-8",
  ]);
});

test("config files edit typed values in place and keep the rest of the mapping", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  await page.goto(settings("files"));
  await page.locator(".setting-head select").selectOption("spigot.yml");
  const range = page.getByLabel("world-settings.default.mob-spawn-range");
  await expect(range).toHaveAttribute("type", "number");
  await range.fill("4");
  await page.getByLabel("world-settings.default.nerf-spawner-mobs").check();
  await page.getByRole("button", { name: "Save settings" }).click();
  await expect(page.locator(".save-bar")).toContainText("Saved");
  expect(last(state, "server_settings").settings.configs["spigot.yml"]).toEqual(
    {
      "world-settings": {
        default: {
          "mob-spawn-range": 4,
          "merge-radius": { item: 2.5, exp: 3 },
          "nerf-spawner-mobs": true,
        },
      },
      messages: { restart: "Server is restarting" },
    },
  );
});

test("editing a two-line message or config text keeps its line break", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  const { properties, configs } = state.settings.settings;
  properties.motd = "ようこそ\n土曜は建築の日";
  configs["spigot.yml"].messages.restart = "再起動中\nPlease wait";
  await page.goto(settings("game"));
  const motd = page.getByLabel(/Server list message/);
  await motd.fill((await motd.inputValue()).replace("土曜", "日曜"));
  await page.getByRole("link", { name: "Config files" }).click();
  await page.locator(".setting-head select").selectOption("spigot.yml");
  const restart = page.getByLabel("messages.restart");
  await restart.fill((await restart.inputValue()) + "!");
  await page.getByRole("button", { name: "Save settings" }).click();
  await expect(page.locator(".save-bar")).toContainText("Saved");
  const sent = last(state, "server_settings").settings;
  expect(sent.properties.motd).toBe("ようこそ\n日曜は建築の日");
  expect(sent.configs["spigot.yml"].messages.restart).toBe(
    "再起動中\nPlease wait!",
  );
});

test("an emptied config number blocks saving, never saves a leftover digit", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("settings");
  await page.goto(settings("files"));
  await page.getByLabel("spawn-limits.monsters").fill("50");
  const throttle = page.getByLabel("settings.connection-throttle");
  // Backspacing 4000 passes through 400, 40 and 4.
  for (const text of ["400", "40", "4", ""]) await throttle.fill(text);
  await page.getByRole("button", { name: "Save settings" }).click();
  await expect(throttle).toBeFocused();
  expect(last(state, "server_settings")).toBeUndefined();
  await throttle.fill("5000");
  await page.getByRole("button", { name: "Save settings" }).click();
  await expect(page.locator(".save-bar")).toContainText("Saved");
  expect(last(state, "server_settings").settings.configs["bukkit.yml"]).toEqual({
    settings: { "allow-end": true, "connection-throttle": 5000 },
    "spawn-limits": { monsters: 50, animals: 10 },
  });
});

test("a server without a recorded document shows no editor that could wipe it", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.inspection = null;
  await page.goto(settings("game"));
  await expect(page.locator(".empty")).toContainText(
    "This server's game settings are not recorded yet.",
  );
  await expect(page.getByRole("button", { name: "Save settings" })).toHaveCount(
    0,
  );
  await expect(page.locator(".restart-notice")).toHaveCount(0);
  expect(state.commands.some((c: any) => c.type === "server_settings")).toBe(
    false,
  );
});

test("managed overrides show old and new values and never a secret", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("imported");
  await page.goto(settings("managed"));
  const table = page.locator(".override-table");
  await expect(table.locator("tbody tr")).toHaveCount(4);
  const port = table.locator("tbody tr").filter({ hasText: "server-port" });
  await expect(port.locator("td").nth(0)).toHaveText("25565");
  await expect(port.locator("td").nth(1)).toHaveText("25593");
  const redacted = table.locator("tbody tr").filter({ hasText: "rcon.password" });
  await expect(redacted.locator("td").nth(0)).toHaveText("hidden");
  await expect(redacted.locator("td").nth(1)).toHaveText("hidden");
  await expect(table).not.toContainText("redacted");
  // The same record closes the import report.
  await page.goto(url(`/hosting/servers/${sid}/import`));
  await page.getByText("Settings replaced by lkjsxc.com (4)").click();
  await expect(page.locator(".import-overrides tbody tr")).toHaveCount(4);
});

test("deleting keeps a final backup by default, shows progress, and the backup restores as a new server", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.inspection = null;
  state.server.owner = state.accountId;
  state.pausedJobs = true;
  await page.goto(settings());
  await page.getByRole("button", { name: "Delete this server" }).click();
  const confirm = page.locator(".delete-confirm");
  await expect(confirm.getByRole("heading")).toHaveText("Delete Workshop?");
  await expect(confirm.getByLabel(/Keep a final backup/)).toBeChecked();
  // Escape backs out without sending anything.
  await page.keyboard.press("Escape");
  await expect(confirm).toHaveCount(0);
  expect(state.commands.some((c: any) => c.type === "server_delete")).toBe(
    false,
  );

  await page.getByRole("button", { name: "Delete this server" }).click();
  await confirm.getByRole("button", { name: "Delete server" }).click();
  await expect(page).toHaveURL(/#\/hosting\/servers$/);
  expect(last(state, "server_delete")).toMatchObject({
    id: sid,
    skip_backup: false,
  });
  const deleting = page.locator(".server-row.deleting");
  await expect(deleting).toContainText("Workshop");
  await expect(deleting).toContainText("Deleting");
  await expect(deleting.getByRole("progressbar")).toBeVisible();
  // A server on its way out offers no tools.
  await expect(deleting.getByRole("link")).toHaveCount(0);

  state.pausedJobs = false;
  await expect(
    page.getByRole("status").filter({ hasText: "Workshop" }),
  ).toHaveText(/Workshop was deleted\. Its final backup is kept below\./);
  await expect(deleting).toHaveCount(0);
  const retained = page.locator(".retained");
  await expect(retained.getByRole("heading")).toHaveText("Deleted servers");
  await expect(retained).toContainText("Deleted 2026/11/15 · 1 backup");
  // The section opens on the server just deleted.
  const backup = retained.locator(".backup-row");
  await expect(backup).toHaveCount(1);
  await backup.getByRole("button", { name: "Restore as a new server" }).click();
  await expect(backup.locator(".row-confirm")).toContainText(
    "Creates a private server from 2026/11/15 02:58.",
  );
  await backup.getByRole("button", { name: "Create server" }).click();
  await expect.poll(() => last(state, "server_restore")).toMatchObject({
    id: sid,
    backup: "backup-final",
  });
  await expect(
    backup.getByRole("link", { name: "Open the new server" }),
  ).toHaveAttribute("href", `#/hosting/servers/${otherSid}`);
});

test("deleting without a backup needs the server's name; a failed deletion is reported", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.inspection = null;
  state.server.owner = state.accountId;
  state.deleteFailure = true;
  await page.goto(settings());
  await page.getByRole("button", { name: "Delete this server" }).click();
  const confirm = page.locator(".delete-confirm");
  await confirm.getByLabel(/Keep a final backup/).uncheck();
  const submit = confirm.getByRole("button", {
    name: "Delete without a backup",
  });
  await expect(submit).toBeDisabled();
  await expect(confirm).toContainText(
    "Without a backup the world cannot be recovered.",
  );
  await confirm
    .getByLabel("Type Workshop to delete without a backup")
    .fill("Workshop");
  await submit.click();
  expect(last(state, "server_delete").skip_backup).toBe(true);
  await expect(page.getByRole("alert")).toContainText(
    "Workshop was not deleted.",
  );
  // The server is still there, with its tools.
  await expect(page.getByRole("link", { name: "Workshop" })).toBeVisible();
});

test("deleting is offered to the owner or a platform administrator only, and not while files are open", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.server.owner = "someone-else";
  state.administrator = false;
  await page.goto(settings());
  await expect(
    page.getByRole("heading", { name: "Server", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Delete this server" }),
  ).toHaveCount(0);
  state.server.owner = state.accountId;
  await page.reload();
  const open = page.getByRole("button", { name: "Delete this server" });
  await expect(open).toBeDisabled();
  await expect(page.locator(".danger-zone")).toContainText(
    "Close Files before deleting.",
  );
});

test("a backup restores into a new private server and links to it; nothing overwrites this one", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context);
  state.scenario("backups");
  await page.goto(url(`/hosting/servers/${sid}/backups`));
  const rows = page.locator(".backup-row");
  await expect(rows).toHaveCount(4);
  // Absolute dates, the same in every language.
  await expect(rows.nth(1).locator("strong")).toHaveText("2026/11/14 18:00");
  await expect(rows.nth(1)).toContainText("Automatic · 3 GiB");
  // Still saving: a state, not an action.
  await expect(rows.nth(0)).toContainText("Saving");
  await expect(rows.nth(0).getByRole("button")).toHaveCount(0);
  // Saved before backups carried their settings: said, not offered.
  await expect(rows.nth(3)).toContainText("Saved without its settings");
  await expect(rows.nth(3).getByRole("button")).toHaveCount(0);
  await expect(page.getByText(/replaces the current world/)).toHaveCount(0);

  await rows
    .nth(2)
    .getByRole("button", { name: "Restore as a new server" })
    .click();
  await expect(rows.nth(2).locator(".row-confirm")).toContainText(
    "This server is not changed.",
  );
  await rows.nth(2).getByRole("button", { name: "Cancel" }).click();
  expect(state.commands.some((c: any) => c.type === "server_restore")).toBe(
    false,
  );
  await rows
    .nth(2)
    .getByRole("button", { name: "Restore as a new server" })
    .click();
  await rows.nth(2).getByRole("button", { name: "Create server" }).click();
  expect(last(state, "server_restore")).toEqual({
    type: "server_restore",
    id: sid,
    backup: "backup-2",
  });
  await expect(
    rows.nth(2).getByRole("link", { name: "Open the new server" }),
  ).toHaveAttribute("href", `#/hosting/servers/${otherSid}`);
  // The link survives leaving and returning in the same session.
  await page.getByRole("link", { name: "Overview" }).click();
  await page.getByRole("link", { name: "Backups", exact: true }).click();
  await expect(
    rows.nth(2).getByRole("link", { name: "Open the new server" }),
  ).toBeVisible();
});

for (const language of ["en", "ja"] as const)
  test(`settings fit a 390px phone in ${language} with the save bar above the navigation`, async ({
    context,
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const state = await mountFixture(context, { language });
    state.scenario("settings");
    for (const tab of ["", "game", "startup", "files", "managed"]) {
      await page.goto(settings(tab));
      await expect(
        page.locator(".task-tabs [aria-current=page]"),
      ).toBeVisible();
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= window.innerWidth,
        ),
      ).toBe(true);
    }
    await page.goto(settings("game"));
    const save = page.locator(".save-bar button.primary");
    await expect(save).toBeVisible();
    const bar = (await save.boundingBox())!;
    const navigation = (await page
      .locator(".mobile-navigation")
      .boundingBox())!;
    expect(bar.y + bar.height).toBeLessThanOrEqual(navigation.y);
    expect(bar.height).toBeGreaterThanOrEqual(40);
  });
