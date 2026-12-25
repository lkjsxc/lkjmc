import { test, expect } from "@playwright/test";
import { mountFixture, otherSid } from "./fixture.mjs";

const url = (path: string) => "https://ux.fixture/#" + path;
const third = "00000000-0000-4000-8000-0000000000c3";
const join = (allowed: boolean, reason: string | null) => ({
  game_state: "stopped",
  actions: { join: { allowed, reason } },
});

test("lists offer only worlds that can be joined and count the rest", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context, { language: "en" });
  state.worlds = [
    {
      ...state.server,
      name: "lkjmcsmp",
      kind: "official",
      status: join(true, null),
    },
    {
      ...state.server,
      id: otherSid,
      name: "Closed",
      status: join(false, "maintenance"),
    },
    // Seen only because the reader is an administrator.
    { ...state.server, id: third, name: "Private", listed: false },
  ];
  for (const path of ["/worlds", "/play"]) {
    await page.goto(url(path));
    const cards = page.locator(".world-card");
    await expect(cards).toHaveCount(1);
    await expect(cards.first()).toContainText("Survival.");
    await expect(page.locator(".worlds-closed")).toHaveText(
      "Other worlds you cannot join are not shown: 1",
    );
  }
});

test("the guide is readable with and without an account", async ({
  context,
  page,
}) => {
  const state = await mountFixture(context, { language: "en" });
  await page.goto(url("/play"));
  await page.locator(".guide-link").click();
  await expect(page.locator("h1")).toHaveText("Guide");
  // It opens with how to get in; whose server this is comes last.
  await expect(page.locator(".guide h2").first()).toHaveText("Joining");
  await expect(page.locator(".guide section").last()).toContainText(
    "official server of the ZEN University Minecraft society",
  );
  state.failures["/api/v1/me"] = 401;
  await page.goto("about:blank");
  await page.goto(url("/guide"));
  await expect(page.locator(".landing .guide section")).toHaveCount(7);
  await expect(page.locator(".landing-card")).toBeHidden();
});
