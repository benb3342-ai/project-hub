// Walks through linking work to milestones and looking at how busy people are, in a real browser.
//
// Usage: node tests/browser/milestones.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("milestones", 18108, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const [ada] = project.members;
  // From the Monday of the week after next, whatever today is.
  const monday = 7 + ((8 - new Date(`${day(7)}T00:00Z`).getUTCDay()) % 7);
  for (const [name, offset] of [["Move in", monday + 11], ["Lease ends", monday + 40]]) {
    await send("POST", `/projects/${project.id}/milestones`, { name, date: day(offset) });
  }
  const add = async (title, fields) => send("POST", `/projects/${project.id}/items`, { title, type: "task", assignee_id: ada.id, ...fields });
  const week = { start_date: day(monday), due_date: day(monday + 4) };
  const fitOut = await add("Fit out the office", { type: "epic" });
  const desks = await add("Build the desks", { ...week, hours: 30, parent_id: fitOut.id });
  await add("Run network cables", { ...week, hours: 20, parent_id: fitOut.id });
  await add("Hang the signs", { start_date: day(monday + 14), due_date: day(monday + 15), hours: 6, parent_id: fitOut.id });
  await add("Book the movers", { hours: 2 });

  // Linking the epic links what is inside it. One piece is planned for after the date.
  await page.goto(`${address}/p/OM/timeline?item=OM-1`);
  await page.getByRole("combobox", { name: "Milestone", exact: true }).selectOption({ label: "Move in" });
  await page.getByText("set the milestone to Move in").waitFor();
  await page.getByRole("button", { name: "Close", exact: true }).click();
  const list = page.getByRole("region", { name: "Work for each milestone" });
  await list.getByText("0 of 3 done").waitFor();
  await list.getByText("1 work item planned after it").waitFor();
  assert.equal(await list.getByRole("list", { name: "Left before Move in" }).getByRole("listitem").count(), 3);
  await send("PATCH", `/items/${desks.id}`, { state_id: project.states.find((state) => state.category === "done").id });
  await page.reload();
  await list.getByText("1 of 3 done").waitFor();
  await list.getByText("26 hours left").waitFor();
  await picture("milestone-work");
  await send("PATCH", `/items/${desks.id}`, { state_id: project.states[0].id });

  // The dashboard says the same.
  await send("POST", `/projects/${project.id}/panels`, { kind: "milestones", settings: {} });
  await page.goto(`${address}/p/OM/dashboard`);
  await page.getByText("0 of 3 done").waitFor();

  // Change several at once, and filter by milestone in the table.
  await page.goto(`${address}/p/OM/table`);
  await page.getByLabel("Tick OM-5").check();
  await page.getByRole("button", { name: "Change it" }).click();
  await page.getByRole("dialog").getByRole("combobox", { name: "Milestone" }).selectOption({ label: "Lease ends" });
  await page.getByRole("button", { name: "Change 1" }).click();
  await page.getByRole("dialog").waitFor({ state: "detached" });
  assert.ok((await send("GET", "/items/by-key/OM-5")).milestone_id);

  // 50 hours don't fit in a week of 37.
  await page.goto(`${address}/p/OM/timeline`);
  await page.getByRole("link", { name: "Workload" }).click();
  const busy = page.getByRole("button", { name: /^Ada Lovelace.*: 50 of 37 hours, too much/ });
  await busy.click();
  await page.getByRole("region", { name: "Work in the chosen week" }).getByText("20 h this week").waitFor();
  await page.getByText("1 work item not counted").waitFor();
  await picture("workload");
  await page.setViewportSize({ width: 390, height: 780 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "The workload is too wide for a phone");
});
