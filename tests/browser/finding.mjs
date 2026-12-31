// Walks through filters, saved views and searching everything in a real browser.
//
// Usage: node tests/browser/finding.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("finding", 18087, async ({ page, address, picture }) => {
  const send = async (method, path, data, session = page.request) => {
    const response = await session.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const me = (await send("GET", "/me")).id;
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  await send("POST", "/projects", { name: "Help Desk", key: "HD" });
  const project = await send("GET", "/projects/OM");
  const desk = await send("GET", "/projects/HD");
  const grace = await send("POST", "/users", { name: "Grace Hopper", email: "grace@example.com", password: "correct horse battery" });
  await send("PUT", `/projects/${project.id}/members/${grace.id}`, { role: "member" });
  await send("POST", `/projects/${project.id}/labels`, { name: "Network", colour: "#2f6fc4" });
  const { labels } = await send("GET", "/projects/OM");
  const skill = await send("POST", "/skills", { name: "Network Engineer" });
  const sprint = await send("POST", `/projects/${project.id}/sprints`, { name: "Sprint 1", start_date: day(-3), end_date: day(9) });
  const state = (name) => project.states.find((option) => option.name === name).id;
  const create = (fields) => send("POST", `/projects/${project.id}/items`, fields);
  const epic = await create({ title: "New server room", type: "epic" });
  const rack = await create({ title: "Fit out the rack", type: "story", parent_id: epic.id, priority: "high", assignee_id: me, due_date: day(3) });
  await create({ title: "Mount the firewall", type: "task", parent_id: rack.id, priority: "urgent", assignee_id: me, skill_id: skill.id, sprint_id: sprint.id, due_date: day(-2) });
  await create({ title: "Label the cables", type: "task", parent_id: rack.id, label_ids: [labels[0].id], sprint_id: sprint.id, assignee_id: grace.id });
  await create({ title: "Order door badges", type: "task", priority: "low", due_date: day(20) });
  await create({ title: "Badge printer jams", type: "bug", priority: "high", assignee_id: grace.id });
  await create({ title: "Book the movers", type: "task", state_id: state("Done"), due_date: day(-9) });
  await send("POST", `/items/${rack.id}/comments`, { body: "The firewall needs two people to lift. ![Rack](/api/attachments/9/picture)" });
  await send("POST", `/projects/${project.id}/pages`, { title: "Rack plan", body: "## U12\n\nThe **firewall** goes here, below the patch panel." });
  await send("POST", `/projects/${desk.id}/items`, { title: "Replace the old firewall", type: "task" });

  const link = (name) => page.getByRole("link", { name, exact: true }).click();
  const filter = (name) => page.getByRole("search").getByRole("button", { name });
  const tick = (name) => page.locator(".popover-panel").getByLabel(name, { exact: true }).check();
  /** Waits until just these work items are showing. */
  const shows = async (...keys) => {
    const wanted = keys.map((number) => `OM-${number}`).sort().join(" ");
    const showing = () => page.locator(":is(.row, .card) .key").allInnerTexts().then((found) => found.sort().join(" "));
    for (let tries = 0; tries < 30 && (await showing()) !== wanted; tries++) await page.waitForTimeout(50);
    assert.equal(await showing(), wanted);
  };

  // More than one choice, and leaving things out.
  await page.goto(`${address}/p/OM/backlog`);
  await shows(1, 2, 3, 4, 5, 6);
  await filter("Priority").click();
  await tick("Urgent");
  await tick("High");
  await shows(2, 3, 6);
  await picture("filter");
  await page.getByRole("button", { name: "Is not", exact: true }).click();
  await shows(1, 4, 5);
  await page.getByRole("button", { name: "Is", exact: true }).click();
  await page.keyboard.press("Escape");
  await filter("Person").click();
  await tick("Me");
  await shows(2, 3);
  await page.getByRole("heading", { name: "Backlog", exact: true }).click();
  assert.equal(await page.locator(".popover-panel").count(), 0, "clicking elsewhere closes the choices");

  // Filters last when changing screen and reloading the page.
  await link("Board");
  await page.getByRole("combobox", { name: "Show" }).selectOption("all");
  await shows(2, 3);
  await page.reload();
  await filter("Priority: Urgent or High").waitFor();
  await filter("Person: Me").waitFor();
  await link("Backlog");

  // Save them, first just for me and then for everyone.
  await filter("Views").click();
  await page.getByRole("button", { name: "Save as a new view" }).click();
  await page.getByLabel("Name", { exact: true }).fill("My pressing work");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await filter("View: My pressing work").waitFor();
  await filter("Clear").click();
  await shows(1, 2, 3, 4, 5, 6);

  // The less common filters, dates, and finished work.
  const more = async (name) => {
    await filter("More filters").click();
    await page.locator(".popover-panel").getByRole("button", { name, exact: true }).click();
  };
  await more("Parent");
  await tick("OM-1 New server room");
  await shows(2, 3, 4);
  await filter("Clear").click();
  await more("Due");
  await tick("Overdue");
  await tick("In the next 7 days");
  await shows(2, 3);
  await page.getByLabel("From").fill(day(15));
  await shows(2, 3, 5);
  await filter("Clear").click();
  await more("Skill needed");
  await tick("Network Engineer");
  await shows(3);
  await filter("Clear").click();
  await filter("Status").click();
  await tick("Done");
  await shows(7);
  await filter("Clear").click();
  await more("Sprint");
  await tick("No sprint");
  await tick("Sprint 1");
  await page.keyboard.press("Escape");
  await more("Label");
  await tick("Network");
  await shows(4);
  await link("Board");
  await shows(4);
  assert.equal(await page.getByRole("combobox", { name: "Show" }).count(), 0, "a sprint filter replaces the board's own choice");

  // Change a view, put it back, change it for good, and share it.
  await filter("Views").click();
  await page.getByRole("button", { name: "My pressing work", exact: true }).click();
  await shows(2, 3);
  await filter("Priority").click();
  await page.getByLabel("High", { exact: true }).uncheck();
  await shows(3);
  await filter("My pressing work (changed)").click();
  await page.getByRole("button", { name: "Undo changes" }).click();
  await shows(2, 3);
  await filter("Person").click();
  await tick("Grace Hopper");
  await shows(2, 3, 6);
  await filter("My pressing work (changed)").click();
  await page.getByRole("button", { name: "Update My pressing work" }).click();
  await filter("(changed)").waitFor({ state: "detached" });
  await filter("My pressing work").click();
  await page.getByRole("button", { name: "Edit My pressing work" }).click();
  await page.getByLabel("Name", { exact: true }).fill("Pressing work");
  await page.getByLabel("Share with everyone").check();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await filter("View: Pressing work").click();
  await page.getByRole("list", { name: "Shared with the project" }).getByText("Pressing work").waitFor();
  await picture("views");
  await page.keyboard.press("Escape");

  // Someone else sees it, and "Me" now means them.
  const other = await page.context().browser().newContext();
  await send("POST", "/login", { email: "grace@example.com", password: "correct horse battery" }, other.request);
  const theirs = await other.newPage();
  await theirs.goto(`${address}/p/OM/backlog`);
  await theirs.getByRole("button", { name: "Views" }).click();
  await theirs.getByRole("button", { name: "Pressing work", exact: true }).waitFor();
  assert.equal(await theirs.getByRole("button", { name: "Edit Pressing work" }).count(), 0);
  await theirs.getByRole("button", { name: "Pressing work", exact: true }).click();
  await theirs.waitForFunction(() => document.querySelectorAll(".row").length === 1);
  await other.close();

  // One search covers every project, from any screen.
  await link("Home");
  await page.keyboard.press("Control+k");
  const box = page.getByLabel("Search every project");
  await box.fill("firewall");
  const results = page.getByRole("option");
  await results.first().waitFor();
  assert.equal(await page.getByRole("group", { name: "Work items" }).getByRole("option").count(), 2);
  await page.getByRole("group", { name: "Wiki pages" }).getByText("Rack plan").waitFor();
  await page.getByRole("group", { name: "Comments" }).getByText("[picture]").waitFor();
  await picture("search");
  await box.fill("PLAN rack");
  await page.waitForFunction(() => document.querySelectorAll(".result").length === 1);
  await box.press("Enter");
  await page.getByRole("heading", { name: "Rack plan" }).waitFor();
  assert.equal(await page.getByRole("dialog").count(), 0);

  // The arrow keys choose, and a work item's number finds it.
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Search" }).click();
  await box.fill("firewall");
  await results.nth(1).waitFor();
  const second = await results.nth(1).locator(".key").innerText();
  await box.press("ArrowDown");
  await box.press("Enter");
  await page.locator(".panel").getByText(second, { exact: true }).waitFor();
  await page.keyboard.press("Control+k");
  await box.fill("hd-1");
  await page.locator('.result[aria-selected="true"]', { hasText: "HD-1" }).click();
  await page.locator(".panel header .key", { hasText: "HD-1" }).waitFor();
  await page.keyboard.press("Control+k");
  await box.fill("nothing like this");
  await page.getByText("Nothing matches").waitFor();
});
