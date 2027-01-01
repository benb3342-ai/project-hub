// Walks through the month calendar in a real browser: finding, opening, filtering and dragging work, and milestones.
//
// Usage: node tests/browser/calendar.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("calendar", 18102, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const done = project.states.find((state) => state.category === "done").id;
  const add = (title, more) => send("POST", `/projects/${project.id}/items`, { title, ...more });
  // March 2026 starts on a Sunday and covers six weeks, and everything in it is in the past.
  const rack = await add("Fit out the rack", { start_date: "2026-03-05", due_date: "2026-03-10" });
  const badges = await add("Order door badges", { due_date: "2026-03-18", priority: "high" });
  await add("Measure the room", { due_date: "2026-03-03", state_id: done });
  await add("Book the electrician", { type: "task" });
  for (const number of [1, 2, 3, 4, 5, 6, 7]) await add(`Move desk ${number}`, { start_date: "2026-03-25" });
  await send("POST", `/projects/${project.id}/milestones`, { name: "Power on", date: "2026-03-18" });

  const week = (monday) => page.getByRole("group", { name: `Week of ${monday}` });
  const work = (title) => page.locator(".calendar-work", { hasText: title });

  // It opens on this month, and the buttons move between months.
  await page.goto(`${address}/p/OM/board`);
  await page.getByRole("link", { name: "Calendar", exact: true }).click();
  const thisMonth = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric" }).format(new Date());
  await page.getByRole("heading", { name: thisMonth }).waitFor();
  await page.getByText("Nothing has dates in this month.").waitFor();
  await page.getByText("1 unfinished work item has no dates").waitFor();
  await page.goto(`${address}/p/OM/calendar/2026-02`);
  await page.getByRole("button", { name: "Next month" }).click();
  await page.getByRole("heading", { name: "March 2026" }).waitFor();
  assert.equal(await page.locator(".calendar-week").count(), 6);

  // Work that crosses a weekend shows in both weeks.
  assert.equal(await work("Fit out the rack").count(), 2);
  assert.match(await work("Fit out the rack").first().getAttribute("title"), /^OM-1 Fit out the rack, 5 Mar to 10 Mar 2026, overdue$/);
  assert.match(await work("Measure the room").getAttribute("title"), /finished$/);

  // A busy day offers the rest.
  assert.equal(await work("Move desk").count(), 4);
  await picture("calendar");
  await page.getByRole("button", { name: "Show 3 more on 25 Mar 2026" }).click();
  assert.equal(await work("Move desk").count(), 7);
  await page.getByRole("button", { name: "Show fewer" }).click();
  assert.equal(await work("Move desk").count(), 4);

  // Dragging moves both dates by as many days as the card was carried, from wherever it was picked up.
  const dropOn = async (piece, from, monday, column) => {
    const box = await week(monday).boundingBox();
    const saved = page.waitForResponse((response) => response.request().method() === "PATCH" && response.ok());
    await piece.dragTo(week(monday), { sourcePosition: from, targetPosition: { x: (box.width * (column + 0.5)) / 7, y: box.height - 8 } });
    await saved;
  };
  await dropOn(work("Order door badges"), { x: 20, y: 10 }, "16 Mar 2026", 4);
  assert.equal((await send("GET", `/items/by-key/${badges.key}`)).due_date, "2026-03-20");
  assert.equal((await send("GET", `/items/by-key/${badges.key}`)).start_date, null);
  // The second piece starts on Monday the 9th, so dropping it on Thursday the 12th is three days later.
  await dropOn(work("Fit out the rack").nth(1), { x: 20, y: 10 }, "9 Mar 2026", 3);
  const moved = await send("GET", `/items/by-key/${rack.key}`);
  assert.deepEqual([moved.start_date, moved.due_date], ["2026-03-08", "2026-03-13"]);

  // Clicking opens the work item, and the month stays put.
  await work("Order door badges").click();
  await page.locator(".panel").getByText("OM-2", { exact: true }).first().waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".panel").waitFor({ state: "detached" });
  await page.getByRole("heading", { name: "March 2026" }).waitFor();

  // Milestones can be added and changed here.
  await page.getByRole("button", { name: "Milestone: Power on, 18 Mar 2026" }).click();
  await page.getByRole("dialog").getByLabel("Date").fill("2026-03-19");
  await page.getByRole("dialog").getByLabel("Reached").check();
  await page.getByRole("dialog").getByRole("button", { name: "Save" }).click();
  await page.getByRole("button", { name: "Milestone: Power on, 19 Mar 2026, reached" }).waitFor();
  await page.getByRole("button", { name: "Add milestone" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill("Keys handed over");
  await page.getByRole("dialog").getByLabel("Date").fill("2026-03-31");
  await page.getByRole("dialog").getByRole("button", { name: "Add milestone" }).click();
  await page.getByRole("button", { name: "Milestone: Keys handed over" }).waitFor();

  // Filters narrow the work, and milestones stay.
  await page.getByLabel("Search work items").fill("badges");
  await page.waitForFunction(() => document.querySelectorAll(".calendar-work").length === 1);
  assert.equal(await page.locator(".calendar-milestone").count(), 2);
  await page.getByRole("button", { name: "Clear" }).click();

  // Viewers can look, but not move anything.
  await send("POST", "/users", { name: "Vic", email: "vic@example.com", password: "correct horse battery" }).then((vic) =>
    send("PUT", `/projects/${project.id}/members/${vic.id}`, { role: "viewer" }),
  );
  await page.emulateMedia({ colorScheme: "dark" });
  await picture("calendar-dark");
  await page.setViewportSize({ width: 390, height: 780 });
  await picture("calendar-phone");
  await page.setViewportSize({ width: 1360, height: 820 });
  await page.getByRole("button", { name: "Sign out" }).click();
  await page.getByLabel("Email address").fill("vic@example.com");
  await page.getByLabel("Password").fill("correct horse battery");
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("button", { name: "Sign out" }).waitFor();
  await page.goto(`${address}/p/OM/calendar/2026-03`);
  await work("Order door badges").waitFor();
  assert.equal(await work("Order door badges").getAttribute("draggable"), "false");
  assert.equal(await page.getByRole("button", { name: "Add milestone" }).count(), 0);
});
