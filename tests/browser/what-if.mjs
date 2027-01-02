// Walks through what-if plans and levelling the workload in a real browser.
//
// Usage: node tests/browser/what-if.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("what-if", 18142, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  await send("POST", "/projects", { name: "Leeds Office", key: "LO" });
  const project = await send("GET", "/projects/LO");
  // Every day is a working day, so the dates below don't depend on today's.
  await send("PATCH", `/projects/${project.id}`, { working_hours: [7.5, 7.5, 7.5, 7.5, 7.5, 7.5, 7.5] });
  const me = await send("GET", "/me");
  const grace = await send("POST", "/users", { name: "Grace Hopper", email: "grace@example.com", password: "correct horse battery" });
  await send("PUT", `/projects/${project.id}/members/${grace.id}`, { role: "member" });
  const add = (title, start, due, rest = {}) =>
    send("POST", `/projects/${project.id}/items`, { title, start_date: day(start), due_date: day(due), assignee_id: me.id, ...rest });
  const survey = await add("Survey the room", 1, 4, { priority: "high" });
  const racks = await add("Fit the racks", 5, 10);
  await add("Order the switches", 2, 5);
  await add("Write the handover", 9, 12);
  await add("Book the lift", 3, 8, { assignee_id: grace.id });
  await send("PUT", `/items/${racks.id}/waits-for/${survey.id}`);
  const dates = async (key) => {
    const item = await send("GET", `/items/by-key/${key}`);
    return [item.start_date, item.due_date];
  };

  // Try something out. Dragging a bar only changes the what-if plan.
  await page.goto(`${address}/p/LO/timeline`);
  await page.getByRole("button", { name: "What if" }).click();
  await page.getByLabel("Name for the new plan").fill("Survey runs late");
  await page.getByRole("button", { name: "Start a new one" }).click();
  await page.getByText("You are trying out Survey runs late").waitFor();
  const bar = page.getByRole("button", { name: /^Survey the room, / });
  const box = await bar.boundingBox();
  await page.mouse.move(box.x + 10, box.y + 10);
  await page.mouse.down();
  await page.mouse.move(box.x + 10 + 13 * 3, box.y + 10, { steps: 4 });
  await page.mouse.up();
  const changes = page.getByRole("region", { name: "What this plan changes" });
  await changes.getByText("3 working days later").waitFor();
  await page.getByRole("button", { name: "Move it later" }).click();
  await changes.getByRole("link", { name: "LO-2 Fit the racks" }).waitFor();
  await page.getByText(/It would end on .* instead of/).waitFor();
  await picture("what-if-plan");
  assert.deepEqual(await dates("LO-1"), [day(1), day(4)]);

  // Put one change back, then throw the plan away.
  await changes.getByRole("button", { name: "Put back Fit the racks" }).click();
  await changes.getByRole("link", { name: "LO-2 Fit the racks" }).waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Throw it away" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Throw it away" }).click();
  await page.getByText("You are trying out").waitFor({ state: "detached" });
  assert.deepEqual(await dates("LO-2"), [day(5), day(10)]);

  // Level the workload, look at the result, and use it.
  await page.getByRole("link", { name: "Workload" }).click();
  await page.getByRole("button", { name: "Level the workload" }).click();
  await page.getByText("You are trying out Levelled workload").waitFor();
  await changes.getByRole("link", { name: /Order the switches/ }).waitFor();
  assert.equal(await changes.getByText("Survey the room").count(), 0);
  assert.equal(await changes.getByText("Book the lift").count(), 0);
  await picture("levelled-workload");
  await page.getByRole("button", { name: "Use this plan" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Use this plan" }).click();
  await page.getByText("You are trying out").waitFor({ state: "detached" });
  assert.deepEqual(await dates("LO-1"), [day(1), day(4)]);
  const spans = (await Promise.all(["LO-1", "LO-2", "LO-3", "LO-4"].map(dates))).sort();
  for (const [index, [start]] of spans.slice(1).entries()) assert.ok(start > spans[index][1], JSON.stringify(spans));
  await page.getByRole("link", { name: "Workload" }).click();
  await page.getByRole("button", { name: "Level the workload" }).click();
  await page.getByText("Nobody is double-booked").waitFor();
});
