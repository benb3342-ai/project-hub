// Walks through a project's dashboard in a real browser: its charts, and choosing what it shows.
//
// Usage: node tests/browser/dashboard.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("dashboard", 18106, async ({ page, address, picture, data }) => {
  const send = async (method, path, body) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data: body });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const { id } = await send("GET", "/projects/OM");

  // A new project has a dashboard with nothing to show yet.
  await page.goto(`${address}/p/OM/board`);
  await page.getByRole("link", { name: "Dashboard", exact: true }).click();
  const panel = (name) => page.getByRole("article", { name, exact: true });
  await panel("Cumulative flow").getByText("There has been no work to chart").waitFor();
  await panel("Cycle time").getByText("This chart appears once work is finished.").waitFor();
  await panel("Overdue").getByText("There is nothing here").waitFor();

  await send("POST", `/projects/${id}/states`, { name: "Review", category: "in_progress" });
  const { states } = await send("GET", "/projects/OM");
  const column = (name) => states.find((state) => state.name === name).id;
  const add = (title, more) => send("POST", `/projects/${id}/items`, { title, ...more });

  // Two months of work, where Review gets slower. Only the database can be given a past.
  const database = new DatabaseSync(join(data, "data.db"));
  const time = (daysAgo) => new Date(Date.now() - daysAgo * 86_400_000).toISOString().replace(/\.\d+/, "");
  const rooms = ["Lobby", "Kitchen", "Server room", "Meeting room", "Workshop", "Store"];
  const jobs = ["Cable", "Paint", "Furnish", "Light", "Carpet"];
  for (let index = 0; index < 30; index++) {
    const asked = 60 - index * 1.9;
    const started = asked - 2 - (index % 4);
    const reviewed = started - 1 - (index % 5);
    const finished = reviewed - 1 - index / 3 - (index % 3);
    const past = [["To do", asked], ["In progress", started], ["Review", reviewed], ["Done", finished]].filter(([, ago]) => ago > 0);
    const item = await add(`${jobs[index % 5]} the ${rooms[index % 6].toLowerCase()}`, { state_id: column(past.at(-1)[0]), points: 1 + (index % 5), type: index % 7 ? "story" : "bug" });
    database.prepare("DELETE FROM stays WHERE item_id = ?").run(item.id);
    database.prepare("UPDATE items SET created_at = ?, state_since = ? WHERE id = ?").run(time(asked), time(past.at(-1)[1]), item.id);
    past.forEach(([name, ago], place) => {
      const until = past[place + 1] ? time(past[place + 1][1]) : null;
      database.prepare("INSERT INTO stays (item_id, state_id, since, until) VALUES (?, ?, ?, ?)").run(item.id, column(name), time(ago), until);
    });
  }
  database.close();
  const late = await add("Return the old keys", { due_date: day(-3), state_id: column("In progress") });
  const waiting = await add("Hand back the lease", { due_date: day(2) });
  await send("PUT", `/items/${waiting.id}/waits-for/${late.id}`);
  await send("POST", `/projects/${id}/milestones`, { name: "Moving day", date: day(20) });

  // The usual panels say where work stands.
  await page.reload();
  const figure = (name) => panel("Key numbers").locator("dl > div", { has: page.getByText(name, { exact: true }) }).locator("strong");
  await figure("Blocked").waitFor();
  assert.deepEqual([await figure("Blocked").textContent(), await figure("Overdue").textContent()], ["1", "1"]);
  await panel("Overdue").getByRole("link", { name: /Return the old keys/ }).waitFor();
  await panel("Cumulative flow").getByText(/^Review has grown from 0 to \d+ since/).waitFor();
  assert.equal(await panel("Cumulative flow").locator(".flow-band").count(), 5);
  await panel("Cycle time").getByText(/is typical\. 85% took .* or less/).waitFor();
  await picture("dashboard");

  // Pointing at a chart gives the figures.
  await panel("Cumulative flow").locator("svg").hover();
  await panel("Cumulative flow").locator(".tooltip", { hasText: "Review:" }).waitFor();
  await panel("Cycle time").locator(".work-dot").first().hover();
  await panel("Cycle time").locator(".tooltip", { hasText: /Took .* days?, finished/ }).waitFor();
  await panel("Cycle time").locator(".work-dot").first().click();
  await page.locator(".panel").waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".panel").waitFor({ state: "detached" });

  // A bar opens its work in the table.
  const reviewing = await panel("Unfinished work by status").locator("li", { hasText: "Review" }).locator("strong").textContent();
  await panel("Unfinished work by status").getByRole("button", { name: /Review/ }).click();
  await page.waitForURL("**/p/OM/table");
  await page.waitForFunction((count) => document.querySelectorAll(".work-table tbody tr").length === count, Number(reviewing));
  await page.getByRole("button", { name: "Clear" }).click();

  // The two charts also have a screen each.
  await page.goto(`${address}/p/OM/dashboard/flow`);
  await page.locator(".flow-band").first().waitFor();
  await picture("flow");
  await page.getByLabel("Period").selectOption("30 days");
  await page.getByText("Show the daily figures").click();
  await page.waitForFunction(() => document.querySelectorAll("tbody tr").length === 30);
  await page.getByRole("link", { name: "Cycle and lead time" }).click();
  await page.locator(".work-dot").first().waitFor();
  await picture("times");
  const cycle = await page.locator("figcaption").textContent();
  await page.getByRole("button", { name: "Lead time" }).click();
  await page.getByRole("img", { name: /^Lead time chart/ }).waitFor();
  assert.notEqual(await page.locator("figcaption").textContent(), cycle);

  // Members choose the panels: add, rename, move and remove.
  await send("POST", `/projects/${id}/views`, { name: "Bugs", is_shared: true, filters: { text: "", rules: [{ field: "type", is_not: false, values: ["bug"] }] } });
  await page.goto(`${address}/p/OM/dashboard`);
  await page.getByRole("button", { name: "Change dashboard" }).click();
  const dialog = page.getByRole("dialog");
  await page.getByRole("button", { name: "Add a panel" }).click();
  await dialog.getByLabel("Show").selectOption("List of work");
  await dialog.getByLabel("Work to list").selectOption("A saved view");
  await dialog.locator("select[name=view_id]").selectOption("Bugs");
  await picture("add-panel");
  await dialog.getByRole("button", { name: "Add panel" }).click();
  await panel("Bugs").getByRole("link", { name: "Open in the table" }).waitFor();
  assert.equal(await panel("Bugs").locator("li").count(), 5);
  await page.getByRole("button", { name: "Add a panel" }).click();
  await dialog.getByLabel("Show").selectOption("Milestones");
  await dialog.getByLabel("Name (optional)").fill("Big dates");
  await dialog.getByRole("button", { name: "Add panel" }).click();
  await panel("Big dates").getByText("Moving day").waitFor();

  const order = () => page.locator(".dashboard-panel h2").allTextContents();
  const saved = () => page.waitForResponse((response) => response.url().endsWith("/projects/OM") && response.ok());
  const reloaded = saved();
  await page.getByRole("button", { name: "Move Big dates earlier" }).click();
  await reloaded;
  await page.waitForFunction(() => [...document.querySelectorAll(".dashboard-panel h2")].at(-1).textContent === "Bugs");
  // Tall enough to drag without scrolling.
  await page.setViewportSize({ width: 1360, height: 1400 });
  await panel("Big dates").locator("header").dragTo(panel("Cumulative flow"), { targetPosition: { x: 100, y: 20 } });
  await page.waitForFunction(() => document.querySelectorAll(".dashboard-panel h2")[1].textContent === "Big dates");
  assert.deepEqual(await order(), ["Key numbers", "Big dates", "Cumulative flow", "Cycle time", "Unfinished work by status", "Overdue", "Bugs"]);
  await picture("changing");
  await page.setViewportSize({ width: 1360, height: 820 });
  await page.getByRole("button", { name: "Edit Cycle time" }).click();
  await dialog.getByLabel("Measure").selectOption({ index: 1 });
  await dialog.getByLabel("Use the full width").check();
  await dialog.getByRole("button", { name: "Save" }).click();
  await panel("Lead time").waitFor();
  await page.getByRole("button", { name: "Remove Big dates" }).click();
  await panel("Big dates").waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Done" }).click();
  assert.equal(await page.getByRole("button", { name: /^Remove/ }).count(), 0);

  // The other charts are there too, and say so when they have nothing to show.
  for (const kind of ["burndown", "velocity"]) await send("POST", `/projects/${id}/panels`, { kind, settings: {} });
  await page.emulateMedia({ colorScheme: "dark" });
  await page.reload();
  await panel("Burndown").getByText("No sprint is running.").waitFor();
  await panel("Velocity").getByText("appears once a sprint is completed").waitFor();
  await panel("Lead time").locator(".work-dot").first().waitFor();
  await picture("dashboard-dark");
  await page.setViewportSize({ width: 390, height: 900 });
  await picture("dashboard-phone");
  await page.setViewportSize({ width: 1360, height: 820 });

  // Viewers can look, but not change it.
  const vic = await send("POST", "/users", { name: "Vic", email: "vic@example.com", password: "correct horse battery" });
  await send("PUT", `/projects/${id}/members/${vic.id}`, { role: "viewer" });
  await page.getByRole("button", { name: "Sign out" }).click();
  await page.getByLabel("Email address").fill("vic@example.com");
  await page.getByLabel("Password").fill("correct horse battery");
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("button", { name: "Sign out" }).waitFor();
  await page.goto(`${address}/p/OM/dashboard`);
  await panel("Cumulative flow").locator(".flow-band").first().waitFor();
  assert.equal(await page.getByRole("button", { name: "Change dashboard" }).count(), 0);
});
