import { test, expect, type BrowserContext } from "@playwright/test";
import { mountFixture, sid, otherSid } from "./fixture.mjs";

const url = (path: string) => "https://ux.fixture/#" + path;

/** The official lkjmcsmp and the imported server it replaced, which kept the
 * same stored name. Core marks the old one `superseded`. */
async function twoSmps(context: BrowserContext, language = "en") {
  const state = await mountFixture(context, { language });
  state.server.name = "lkjmcsmp";
  state.server.kind = "custom";
  state.server.superseded = true;
  state.worlds = [
    {
      ...state.server,
      id: otherSid,
      kind: "official",
      superseded: false,
      delete_job_id: null,
    },
    state.server,
  ];
  return state;
}

test("the old server is labelled wherever the two lkjmcsmp entries appear", async ({
  context,
  page,
}) => {
  await twoSmps(context);
  await page.goto(url("/worlds"));
  const cards = page.locator(".world-card");
  await expect(cards).toHaveCount(2);
  const current = cards.nth(0);
  const old = cards.nth(1);
  await expect(current).toHaveAttribute("aria-label", "lkjmcsmp");
  await expect(current.locator(".tag.superseded")).toHaveCount(0);
  await expect(current).not.toHaveClass(/superseded/);
  await expect(old).toHaveAttribute("aria-label", "lkjmcsmp (old)");
  await expect(old.locator("h2 .tag.superseded")).toHaveText("Old");
  await expect(old.locator(".superseded-note")).toHaveText(
    "The old server from before the move. The current official lkjmcsmp is a separate world.",
  );

  await page.goto(url("/worlds/" + sid));
  await expect(page.locator("h1")).toHaveText("lkjmcsmp (old)");
  await expect(page).toHaveTitle("lkjmcsmp (old) · lkjsxc.com");
  await expect(page.locator(".superseded-note.page-note")).toContainText(
    "The old server from before the move.",
  );
  const breadcrumbs = page.getByRole("navigation", {
    name: "Breadcrumbs",
    exact: true,
  });
  await expect(breadcrumbs.locator("a, [aria-current=page]")).toHaveText([
    "Worlds",
    "lkjmcsmp (old)",
  ]);

  await page.goto(url("/hosting/servers"));
  const rows = page.locator(".server-row");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0).locator(".tag.superseded")).toHaveCount(0);
  await expect(rows.nth(1)).toHaveClass(/superseded/);
  await expect(rows.nth(1).locator("h2 .tag.superseded")).toHaveText("Old");
  // The stored name is untouched: the link still reads the plain name.
  await expect(rows.nth(1).locator("h2 a")).toHaveText("lkjmcsmp");
});

test("Japanese shows the old server as 旧", async ({ context, page }) => {
  await twoSmps(context, "ja");
  await page.goto(url("/worlds"));
  const old = page.locator(".world-card").nth(1);
  await expect(old).toHaveAttribute("aria-label", "lkjmcsmp（旧）");
  await expect(old.locator("h2 .tag.superseded")).toHaveText("旧");
  await page.goto(url("/worlds/" + sid));
  await expect(page.locator("h1")).toHaveText("lkjmcsmp（旧）");
});
