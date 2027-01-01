// Walks through keeping a plan on track in a real browser: holidays, the critical path and baselines.
//
// Usage: node tests/browser/tracking.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("tracking", 18109, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const dialog = page.getByRole("dialog");
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");

  // Add bank holidays, and a day of our own in a week that is still to come.
  const monday = 7 + ((8 - new Date(`${day(7)}T00:00Z`).getUTCDay()) % 7);
  await page.getByRole("link", { name: "Admin", exact: true }).click();
  await page.getByLabel("Year of bank holidays").selectOption(String(Number(day(0).slice(0, 4)) + 1));
  await page.getByRole("button", { name: "Add bank holidays" }).click();
  await page.getByText(/Added 8 bank holidays/).waitFor();
  await page.getByLabel("Another holiday").fill("Founders' Day");
  await page.getByLabel("First day").fill(day(monday + 1));
  await page.getByRole("button", { name: "Add holiday", exact: true }).click();
  await page.getByRole("list", { name: "Holidays" }).getByText("Founders' Day").waitFor();
  await picture("holidays");

  // Three tasks in a row and one beside them, laid out from Monday. Tuesday is the holiday.
  const add = async (title, hours) => (await send("POST", `/projects/${project.id}/items`, { title, type: "task", hours })).id;
  const [survey, cabling, racks, signs] = [await add("Survey the building", 15), await add("Run network cables", 30), await add("Fit out the racks", 15), await add("Order new signs", 7)];
  await send("PUT", `/items/${cabling}/waits-for/${survey}`);
  await send("PUT", `/items/${racks}/waits-for/${cabling}`);
  await send("PUT", `/items/${racks}/waits-for/${signs}`);
  await page.goto(`${address}/p/OM/timeline`);
  await page.getByLabel("Choose all").check();
  await page.getByLabel("Start from").fill(day(monday));
  await page.getByRole("button", { name: "Schedule 4" }).click();
  const bar = (title) => page.locator(".bar").and(page.getByRole("button", { name: title }));
  await bar("Survey the building").waitFor();
  const due = async (key) => (await send("GET", `/items/by-key/${key}`)).due_date;
  assert.equal(await due("OM-1"), day(monday + 2));
  assert.equal(await page.locator(".day-off[title=\"Founders' Day\"]").count(), 1);

  // Everything but the signs is on the critical path.
  await page.getByRole("button", { name: "Critical path" }).click();
  await page.getByText("The 3 highlighted work items decide").waitFor();
  assert.equal(await page.locator(".bar.critical").count(), 3);
  assert.match(await bar("Order new signs").getAttribute("title"), /can slip 6 working days/);

  // Save the plan, let the cabling run on, and push the racks back.
  await page.getByRole("button", { name: "Baselines" }).click();
  await page.getByLabel("Name for the new baseline").fill("Agreed plan");
  await page.getByRole("button", { name: "Save the plan as it is now" }).click();
  await page.getByText("Nothing in the baseline has moved.").waitFor();
  const item = await send("GET", "/items/by-key/OM-2");
  await send("PATCH", `/items/${cabling}`, { due_date: new Date(Date.parse(item.due_date) + 2 * 86_400_000).toISOString().slice(0, 10) });
  await send("POST", `/projects/${project.id}/schedule`, {});
  await add("Not in the plan", 1);
  await send("PATCH", `/items/${await add("Test the phones", 4)}`, { start_date: day(monday + 9), due_date: day(monday + 9) });
  await page.reload();
  await page.getByRole("button", { name: "Critical path" }).click();
  await page.getByRole("button", { name: "Baselines" }).click();
  await page.getByRole("button", { name: /^Agreed plan/ }).click();
  const summary = page.getByRole("region", { name: "Compared with Agreed plan" });
  await summary.getByText("2 working days later").first().waitFor();
  await summary.getByText("Added since").last().waitFor();
  assert.equal(await summary.getByRole("row").count(), 4);
  assert.equal(await page.locator(".planned-bar").count(), 4);
  await picture("critical-path-and-baseline");
  await page.emulateMedia({ colorScheme: "dark" });
  await picture("critical-path-and-baseline-dark");
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 390, height: 780 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "The timeline is too wide for a phone");
  await page.setViewportSize({ width: 1360, height: 820 });

  // Delete the baseline, which leaves the plan alone.
  await page.getByRole("button", { name: "Compared with Agreed plan" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await dialog.getByRole("button", { name: "Delete", exact: true }).click();
  await summary.waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Baselines" }).waitFor();

  await page.goto(`${address}/p/OM/calendar/${day(monday + 1).slice(0, 7)}`);
  await page.getByText("Founders' Day").waitFor();
  await picture("calendar-holiday");
});
