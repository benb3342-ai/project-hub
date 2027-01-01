// Walks through planning who has time for a sprint in a real browser.
//
// Usage: node tests/browser/capacity.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("capacity", 18104, async ({ page, address, picture }) => {
  const send = async (method, path, data, request = page.request) => {
    const response = await request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const join = async (name, role) => {
    const { id } = await send("POST", "/users", { name, email: `${name.split(" ")[0].toLowerCase()}@example.com`, password: "correct horse battery" });
    await send("PUT", `/projects/${project.id}/members/${id}`, { role });
    return id;
  };
  const grace = await join("Grace Hopper", "member");
  const alan = await join("Alan Turing", "member");
  await join("Vera Rubin", "viewer");

  await page.goto(`${address}/p/OM/sprints/capacity`);
  await page.getByText("There is no sprint to plan.").waitFor();

  // Two whole weeks, from a Monday that is still to come: 74 hours each.
  const monday = 7 + ((8 - new Date(`${day(7)}T00:00Z`).getUTCDay()) % 7);
  const sprint = (await send("POST", `/projects/${project.id}/sprints`, { name: "Sprint 1", start_date: day(monday), end_date: day(monday + 13) })).id;
  const add = (title, hours, assignee_id, more = {}) =>
    send("POST", `/projects/${project.id}/items`, { title, type: "task", hours, assignee_id, sprint_id: sprint, ...more });
  const racks = await add("Fit out the racks", 40, grace);
  await add("Run network cables", 30, grace);
  await add("Move the phones", 20, alan);
  await add("Label the patch panel", 6, null);
  await add("Plan the weekend", null, alan);
  await add("Everything else", 500, alan, { type: "epic" });
  const done = project.states.find((state) => state.category === "done").id;
  await add("Order the racks", 50, alan, { state_id: done });
  await send("POST", `/items/${racks.id}/time`, { day: day(0), hours: 4 });

  await page.reload();
  const row = (name) => page.getByRole("row").filter({ has: page.getByRole("rowheader", { name }) });
  await row("Grace Hopper").getByText("8 h free").waitFor();
  await page.getByText("1 work item has no hours, so it isn't counted here.").waitFor();
  assert.match(await row("Alan Turing").innerText(), /20 h\s+74 h\s+54 h free/);
  assert.match(await row("Nobody yet").innerText(), /6 h/);
  assert.equal(await row("Vera Rubin").count(), 0);

  // Grace is off for two days and works half of a third, which leaves too little time.
  await page.getByRole("button", { name: "Days off for Grace Hopper" }).click();
  const dialog = page.getByRole("dialog", { name: "Days off" });
  await dialog.getByLabel("First day").fill(day(monday));
  await dialog.getByLabel("Last day").fill(day(monday + 1));
  await dialog.getByRole("button", { name: "Add days off" }).click();
  await dialog.getByRole("listitem").waitFor();
  await dialog.getByLabel("First day").fill(day(monday + 2));
  await dialog.getByLabel("Only half of each day").check();
  await dialog.getByRole("button", { name: "Add days off" }).click();
  await dialog.getByText("(half)").waitFor();
  await picture("days-off");
  await dialog.getByRole("button", { name: "Close" }).click();
  await row("Grace Hopper").getByText("10.8 h too much").waitFor();

  // Alan gives this team half of the week.
  const share = page.getByLabel("Percentage of Alan Turing's time for this team");
  await share.fill("50");
  await share.press("Enter");
  await row("Alan Turing").getByText("17 h free").waitFor();

  // Open the work, and give some of it to someone else.
  await page.getByRole("button", { name: "2 items for Grace Hopper" }).click();
  await page.getByRole("list", { name: "Work for Grace Hopper" }).getByText("36 h left of 40 h").waitFor();
  await picture("capacity");
  await page.emulateMedia({ colorScheme: "dark" });
  await picture("capacity-dark");
  await page.getByRole("link", { name: "Run network cables" }).click();
  await page.locator(".panel").getByLabel("Assignee").selectOption({ label: "Ada Lovelace" });
  await row("Ada Lovelace").getByText("44 h free").waitFor();
  await row("Grace Hopper").getByText("19.3 h free").waitFor();

  // Members can change their own time only, and viewers don't see the screen.
  await send("POST", "/logout");
  await send("POST", "/login", { email: "grace@example.com", password: "correct horse battery" });
  await page.goto(`${address}/p/OM/sprints/capacity/${sprint}`);
  await page.getByRole("button", { name: "Days off for Grace Hopper" }).waitFor();
  assert.equal(await page.getByRole("button", { name: /Days off for/ }).count(), 1);
  assert.equal(await page.getByLabel(/Percentage of/).count(), 1);
  await send("POST", "/logout");
  await send("POST", "/login", { email: "vera@example.com", password: "correct horse battery" });
  await page.goto(`${address}/p/OM/sprints/capacity`);
  await page.getByRole("heading", { name: "Sprint 1" }).waitFor();
  assert.equal(await page.getByRole("link", { name: "Capacity" }).count(), 0);
});
