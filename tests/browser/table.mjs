// Walks through the table view, editing in place, and changing several work items at once in a real browser.
//
// Usage: node tests/browser/table.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("table", 18088, async ({ page, address, picture }) => {
  const send = async (method, path, data, session = page.request) => {
    const response = await session.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const me = (await send("GET", "/me")).id;
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const add = async (name, role) => {
    const { id } = await send("POST", "/users", { name, email: `${name.split(" ")[0].toLowerCase()}@example.com`, password: "correct horse battery" });
    await send("PUT", `/projects/${project.id}/members/${id}`, { role });
    return id;
  };
  const grace = await add("Grace Hopper", "member");
  await add("Vera Rubin", "viewer");
  await send("POST", `/projects/${project.id}/labels`, { name: "Network", colour: "#2f6fc4" });
  await send("POST", `/projects/${project.id}/labels`, { name: "Building", colour: "#a86200" });
  const [building, network] = (await send("GET", "/projects/OM")).labels.toSorted((a, b) => a.name.localeCompare(b.name));
  await send("POST", `/projects/${project.id}/sprints`, { name: "Sprint 1", start_date: day(-3), end_date: day(9) });
  const create = (fields) => send("POST", `/projects/${project.id}/items`, fields);
  const epic = await create({ title: "New server room", type: "epic", priority: "high" });
  await create({ title: "Fit out the rack", type: "story", parent_id: epic.id, priority: "high", points: 5, assignee_id: me, due_date: day(3) });
  await create({ title: "Mount the firewall", type: "task", priority: "urgent", points: 2, assignee_id: me, due_date: day(-2), label_ids: [network.id] });
  await create({ title: "Label the cables", type: "task", points: 13, assignee_id: grace });
  await create({ title: "Order door badges", type: "task", priority: "low", due_date: day(20) });
  await create({ title: "Badge printer jams", type: "bug", priority: "high", assignee_id: grace, label_ids: [building.id] });

  const cell = (number, column, on = page) => on.getByRole("button", { name: `${column} of OM-${number}:` });
  const get = (number) => send("GET", `/items/by-key/OM-${number}`);
  /** Waits until the rows are in this order. */
  const order = async (...numbers) => {
    const wanted = numbers.map((number) => `OM-${number}`).join(" ");
    const showing = () => page.locator("tbody .key").allInnerTexts().then((found) => found.join(" "));
    for (let tries = 0; tries < 40 && (await showing()) !== wanted; tries++) await page.waitForTimeout(50);
    assert.equal(await showing(), wanted);
  };
  /** Waits until the server has a value. */
  const saved = async (number, field, value) => {
    for (let tries = 0; tries < 40 && (await get(number))[field] !== value; tries++) await page.waitForTimeout(50);
    assert.equal((await get(number))[field], value);
  };
  const heading = (name) => page.getByRole("columnheader", { name }).getByRole("button").click();

  // Sorting goes up, down, then back to the order of the backlog. Empty cells stay last.
  await page.goto(`${address}/p/OM/table`);
  await order(1, 2, 3, 4, 5, 6);
  await heading("Points");
  await order(3, 2, 4, 1, 5, 6);
  await heading("Points");
  await order(4, 2, 3, 1, 5, 6);
  await heading("Points");
  await order(1, 2, 3, 4, 5, 6);

  // Typing in a cell: Enter saves, Escape doesn't, and a click elsewhere saves.
  await cell(2, "Title").click();
  await page.getByLabel("New value").fill("Fit out both racks");
  await page.keyboard.press("Enter");
  await saved(2, "title", "Fit out both racks");
  await cell(2, "Title").getByText("Fit out both racks").waitFor();
  await cell(2, "Title").click();
  await page.getByLabel("New value").fill("Never mind");
  await page.keyboard.press("Escape");
  await cell(2, "Title").getByText("Fit out both racks").waitFor();
  await cell(5, "Points").click();
  await page.getByLabel("New value").fill("3");
  await page.getByRole("heading", { name: "Office Move" }).click();
  await saved(5, "points", 3);

  // The arrow keys move about, from wherever the last change was.
  await cell(2, "Status").focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction(() => document.activeElement.innerText.startsWith("Assignee of OM-3:"));
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Enter");
  await page.getByLabel("New value").selectOption("Low");
  await saved(3, "priority", "low");
  await page.waitForFunction(() => document.activeElement.innerText.startsWith("Priority of OM-3:"));
  await cell(4, "Due").click();
  await page.getByLabel("New value").fill(day(5));
  await page.keyboard.press("Enter");
  await saved(4, "due_date", day(5));

  // Choosing columns, which are remembered along with the sorting.
  await page.getByRole("button", { name: "Columns" }).click();
  await page.getByLabel("Labels", { exact: true }).check();
  await page.getByLabel("Type", { exact: true }).uncheck();
  await page.keyboard.press("Escape");
  await heading("Assignee");
  await order(2, 3, 4, 6, 1, 5);
  await page.reload();
  await order(2, 3, 4, 6, 1, 5);
  assert.equal(await page.getByRole("columnheader", { name: "Type" }).count(), 0);
  await cell(3, "Labels").click();
  await page.locator(".cell-editor").getByText("Building").click();
  await page.locator(".cell-editor").getByText("Network").click();
  await picture("labels");
  await page.getByRole("heading", { name: "Office Move" }).click();
  await cell(3, "Labels").getByText("Building").waitFor();
  assert.deepEqual((await get(3)).label_ids, [building.id]);

  await page.getByRole("button", { name: "Columns" }).click();
  await page.getByLabel("Type", { exact: true }).check();
  await page.keyboard.press("Escape");

  // Tick a run of rows, and change them together.
  await heading("Assignee");
  await heading("Assignee");
  await order(1, 2, 3, 4, 5, 6);
  await page.getByLabel("Tick OM-2").check();
  await page.getByLabel("Tick OM-5").click({ modifiers: ["Shift"] });
  await page.getByText("4 ticked").waitFor();
  await page.getByLabel("Tick OM-3").uncheck();
  await picture("ticked");
  await page.getByRole("button", { name: "Change them" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Change 3" }).click();
  await dialog.getByText("Choose something to change").waitFor();
  await dialog.getByLabel("Status").selectOption("In progress");
  await dialog.getByLabel("Assignee").selectOption("Grace Hopper");
  await dialog.getByLabel("Sprint").selectOption("Sprint 1");
  await dialog.getByLabel("Due").selectOption("Choose a date");
  await dialog.getByLabel("Due on").fill(day(9));
  await dialog.getByRole("group", { name: "Add labels" }).getByRole("button", { name: "Network" }).click();
  await picture("change-several");
  await dialog.getByRole("button", { name: "Change 3" }).click();
  await dialog.waitFor({ state: "detached" });
  await page.getByText("ticked").waitFor({ state: "detached" });
  for (const number of [2, 4, 5]) {
    const item = await get(number);
    assert.deepEqual([item.assignee_id, item.due_date, item.label_ids], [grace, day(9), [network.id]]);
    assert.ok(item.sprint_id);
  }
  assert.equal((await get(3)).sprint_id, null);

  // Ticks on work that a filter hides don't count.
  await page.getByLabel("Tick every row shown").check();
  await page.getByText("6 ticked").waitFor();
  await page.getByRole("search").getByRole("button", { name: "Type" }).click();
  await page.locator(".popover-panel").getByLabel("Bug", { exact: true }).check();
  await page.getByText("1 ticked").waitFor();
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await page.getByRole("button", { name: "Clear ticks" }).click();
  await picture("table");

  // A change the server refuses is explained and put back.
  await cell(1, "Type").click();
  await page.getByLabel("New value").selectOption("Task");
  await page.getByRole("alert").getByText("can't become a task").waitFor();
  await cell(1, "Type").filter({ hasText: /Epic$/ }).waitFor();

  // The number opens the work item beside the table.
  await page.getByRole("link", { name: "OM-3" }).click();
  await page.getByRole("complementary", { name: "OM-3 Mount the firewall" }).waitFor();
  await page.keyboard.press("Escape");

  // The backlog has ticks too.
  await page.getByRole("link", { name: "Backlog", exact: true }).click();
  await page.getByLabel("Tick OM-3").check();
  await page.getByLabel("Tick OM-6").check();
  await picture("backlog");
  await page.getByRole("button", { name: "Change them" }).click();
  await dialog.getByLabel("Parent").selectOption("OM-1 New server room");
  await dialog.getByRole("button", { name: "Change 2" }).click();
  await dialog.waitFor({ state: "detached" });
  assert.equal((await get(6)).parent_id, epic.id);

  // Someone who can only look sees the table without the controls.
  const other = await page.context().browser().newContext();
  await send("POST", "/login", { email: "vera@example.com", password: "correct horse battery" }, other.request);
  const theirs = await other.newPage();
  await theirs.goto(`${address}/p/OM/table`);
  await theirs.getByText("Mount the firewall").waitFor();
  assert.equal(await theirs.locator("tbody :is(button, input)").count(), 0);
  await other.close();
});
