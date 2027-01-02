// Walks through the timeline of every project, and the ways that work can wait for other work, in a real browser.
//
// Usage: node tests/browser/all-projects.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("all-projects", 18141, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  const projects = {};
  for (const [name, key] of [["Leeds Office", "LO"], ["Network Upgrade", "NET"], ["Website", "WEB"]]) {
    await send("POST", "/projects", { name, key });
    projects[key] = await send("GET", `/projects/${key}`);
  }
  const add = (key, title, start, due, rest = {}) =>
    send("POST", `/projects/${projects[key].id}/items`, { title, start_date: day(start), due_date: day(due), ...rest });
  const epic = await send("POST", `/projects/${projects.LO.id}/items`, { title: "New server room", type: "epic" });
  const survey = await add("LO", "Survey the room", 0, 6, { parent_id: epic.id });
  await add("LO", "Fit the racks", 7, 16, { parent_id: epic.id });
  await add("LO", "Test the power", 9, 12, { parent_id: epic.id });
  await add("NET", "Run the cables", 10, 24);
  await add("NET", "Set up the switches", 26, 37);
  await add("WEB", "Move the website", 12, 30);
  await send("POST", `/projects/${projects.NET.id}/milestones`, { name: "Network live", date: day(40) });

  // Work can start together, with a gap.
  await page.goto(`${address}/p/LO/timeline?item=LO-4`);
  const panel = page.getByRole("complementary");
  await panel.getByLabel("Work to link to").selectOption({ label: "LO-3 Fit the racks" });
  await panel.getByRole("button", { name: "Can start after it finishes" }).click();
  await panel.getByLabel("Timing").selectOption({ label: "Start together" });
  await panel.getByLabel("Gap in working days").fill("1");
  await picture("kinds-of-dependency");
  await panel.getByRole("button", { name: "Save" }).click();
  await panel.getByRole("button", { name: "Can start 1 working day after it starts" }).waitFor();

  // Work can wait for another project.
  await page.goto(`${address}/p/NET/timeline?item=NET-1`);
  await panel.getByLabel("Work to link to").selectOption({ label: "Work in another project…" });
  await panel.getByLabel("Number in the other project").fill("lo-3");
  await panel.getByRole("button", { name: "Link", exact: true }).click();
  await panel.getByRole("list", { name: "Waits for" }).getByText("Fit the racks").waitFor();
  await page.getByText("1 work item is too early for the work it waits for.").waitFor();

  // Every project together. Closed up, each is one line.
  await page.getByRole("link", { name: "All timelines" }).click();
  await page.getByText("1 work item is too early").waitFor();
  const names = page.locator(".timeline-name");
  assert.deepEqual(await names.locator("a").allTextContents(), ["Leeds Office", "Network Upgrade", "Website"]);
  assert.equal(await page.locator(".arrow").count(), 1);
  await page.getByRole("img", { name: /^Network live/ }).waitFor();
  await page.getByRole("button", { name: "Show the work in Leeds Office" }).click();
  assert.equal(await names.count(), 7);
  assert.equal(await page.locator(".arrow").count(), 2);
  await page.getByRole("button", { name: "Show the work", exact: true }).click();
  await names.filter({ hasText: "Move the website" }).waitFor();
  await picture("all-timelines");
  await page.getByRole("button", { name: "Every project" }).click();
  await page.getByRole("checkbox", { name: "Website" }).uncheck();
  await names.filter({ hasText: "Move the website" }).waitFor({ state: "detached" });

  // The project's own timeline moves what is too early.
  await names.getByRole("link", { name: "Network Upgrade" }).click();
  await page.getByRole("button", { name: "Move it later" }).click();
  await page.getByText("too early").waitFor({ state: "detached" });
  const moved = await send("GET", "/items/by-key/NET-1");
  assert.ok(moved.start_date > day(16), moved.start_date);
  assert.equal((await send("GET", "/items/by-key/LO-2")).start_date, survey.start_date);
});
