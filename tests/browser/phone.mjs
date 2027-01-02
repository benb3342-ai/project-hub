// Walks through Project Hub on a phone, and moves cards with a finger, in a real browser.
//
// Usage: node tests/browser/phone.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { join } from "node:path";
import { walkthrough } from "./shared.mjs";

await walkthrough("phone", 18137, async ({ page: desktop, address }) => {
  const send = (path, data) => desktop.request.post(`${address}/api${path}`, { data }).then((answer) => answer.json());
  const get = (path) => desktop.request.get(`${address}/api${path}`).then((answer) => answer.json());
  await send("/projects", { name: "Leeds Office", key: "LO" });
  const project = await get("/projects/LO");
  for (const title of ["Fit the rack", "Order switches", "Label cables"]) await send(`/projects/${project.id}/items`, { title });

  const context = await desktop.context().browser().newContext({
    viewport: { width: 390, height: 780 },
    hasTouch: true,
    isMobile: true,
    locale: "en-GB",
    storageState: await desktop.context().storageState(),
  });
  const page = await context.newPage();
  page.setDefaultTimeout(5000);
  page.on("pageerror", (error) => assert.fail(String(error)));
  const pictures = process.argv[3];
  const picture = async (title) => pictures && page.screenshot({ path: join(pictures, `${title}.png`) });

  // The sidebar becomes a menu.
  await page.goto(address);
  const menu = page.getByRole("navigation", { name: "Main" });
  await page.getByRole("button", { name: "Menu" }).tap();
  await menu.getByRole("link", { name: "LO Leeds Office" }).waitFor();
  await picture("phone-menu");
  await menu.getByRole("link", { name: "LO Leeds Office" }).tap();
  await menu.waitFor({ state: "hidden" });
  const column = (name) => page.getByRole("list", { name, exact: true });
  await column("Backlog").getByText("Fit the rack").waitFor();
  await picture("phone-board");

  // Filters stay out of the way until they are asked for.
  assert.equal(await page.getByRole("button", { name: "Priority" }).isVisible(), false);
  await page.getByRole("button", { name: "Filters", exact: true }).tap();
  await page.getByRole("button", { name: "Priority" }).waitFor();
  await page.getByRole("button", { name: "Filters", exact: true }).tap();

  // Every screen fits. Only things that are meant to, such as the board, scroll sideways.
  for (const path of ["/", "/inbox", "/time", "/admin", "/account", ...["overview", "dashboard", "board", "backlog", "table", "sprints", "calendar", "timeline", "estimates", "wiki", "settings", "board?item=LO-1"].map((tab) => `/p/LO/${tab}`)]) {
    await page.goto(address + path);
    await page.locator("main h1, .panel .key").first().waitFor();
    const isWide = () => page.evaluate(() => ["html", "main", ".panel"].filter((name) => {
      const box = document.querySelector(name);
      return box && box.scrollWidth > box.clientWidth + 1;
    }));
    assert.deepEqual(await isWide(), [], path);
  }
  await page.locator(".panel .title-input").waitFor();
  await picture("phone-item");

  // Hold a card, then carry it to the next column. The board scrolls when the finger nears its edge.
  await page.goto(`${address}/p/LO/board`);
  await column("Backlog").getByText("Order switches").waitFor();
  const finger = await context.newCDPSession(page);
  const touch = (type, x, y) => finger.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y }] });
  const card = await column("Backlog").locator(".card", { hasText: "Order switches" }).boundingBox();
  const [x, y] = [card.x + 60, card.y + 20];
  await touch("touchStart", x, y);
  await page.locator(".in-hand").waitFor();
  await touch("touchMove", x + 60, y + 5);
  await touch("touchMove", 375, y);
  await page.waitForFunction(() => document.querySelector('[aria-label="To do"]').getBoundingClientRect().left < 100);
  await touch("touchMove", 220, y + 10);
  await page.locator('[aria-label="To do"].drop-end').waitFor();
  await picture("phone-moving");
  await touch("touchEnd");
  await column("To do").getByText("Order switches").waitFor();
  assert.equal(await page.locator(".in-hand, .panel").count(), 0);
  await page.waitForFunction(async () => (await (await fetch("/api/items/by-key/LO-2")).json()).state_id === (await (await fetch("/api/projects/LO")).json()).states[1].id);

  // A tap still opens a card, and a quick swipe still scrolls.
  await column("To do").getByText("Order switches").tap();
  await page.getByRole("complementary").getByText("LO-2", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Close" }).tap();
  const first = await column("Backlog").locator(".card").first().boundingBox();
  await touch("touchStart", first.x + 20, first.y + 20);
  await touch("touchMove", first.x + 20, first.y - 40);
  await page.waitForTimeout(400);
  assert.equal(await page.locator(".in-hand").count(), 0);
  await touch("touchEnd");
  assert.equal((await get("/items/by-key/LO-1")).state_id, project.states[0].id);
  await context.close();
});
