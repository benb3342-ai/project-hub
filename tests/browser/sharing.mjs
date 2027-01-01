// Walks through sharing a plan in a real browser: the timeline on paper and as a picture, and status reports.
//
// Usage: node tests/browser/sharing.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { copyFile, readFile } from "node:fs/promises";
import { join } from "node:path";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("sharing", 18110, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const pages = async () => ((await page.pdf({ preferCSSPageSize: true })).toString("latin1").match(/\/Type\s*\/Page\b/g) ?? []).length;
  const keep = async (from, name) => process.argv[3] && copyFile(from, join(process.argv[3], name));
  const dialog = page.getByRole("dialog");
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  await page.goto(`${address}/p/OM/timeline/print`);
  await page.getByText("there is no timeline to print").waitFor();

  const add = async (title, fields) => (await send("POST", `/projects/${project.id}/items`, { title, type: "task", ...fields })).id;
  const fitOut = await add("Fit out the office", { type: "epic" });
  const survey = await add("Survey the building", { parent_id: fitOut, start_date: day(-9), due_date: day(-5), state_id: project.states.find((state) => state.category === "done").id });
  const cables = await add("Run network cables & <test> them in every room of the new building", { parent_id: fitOut, start_date: day(-4), due_date: day(-1) });
  const racks = await add("Fit the racks", { parent_id: fitOut, start_date: day(0), due_date: day(9) });
  await add("Order new signs", { start_date: day(2), due_date: day(6), assignee_id: project.members[0].id });
  await send("PUT", `/items/${cables}/waits-for/${survey}`);
  await send("PUT", `/items/${racks}/waits-for/${cables}`);
  for (const [name, offset] of [["Keys handed over", -8], ["Move in", 12], ["Old lease ends", 13]]) {
    await send("POST", `/projects/${project.id}/milestones`, { name, date: day(offset), is_reached: offset < 0 });
  }
  await send("POST", `/projects/${project.id}/baselines`, { name: "Agreed plan" });
  await send("PATCH", `/items/${racks}`, { due_date: day(13) });

  // On paper, and as a picture that shows the whole plan.
  await page.goto(`${address}/p/OM/timeline`);
  await page.getByRole("link", { name: "Print or save" }).click();
  await page.getByLabel("Critical path").check();
  await page.getByLabel("Compare with").selectOption({ label: "Agreed plan" });
  const sheet = page.getByRole("img", { name: "Office Move timeline" });
  await sheet.getByText("Dates in Agreed plan").waitFor();
  assert.equal(await sheet.getByText(/^Run network cables & <test>.*…$/).count(), 1);
  await picture("timeline-print");
  assert.equal(await pages(), 1);
  const saving = page.waitForEvent("download");
  await page.getByRole("button", { name: "Save as a picture" }).click();
  const saved = await saving;
  assert.equal(saved.suggestedFilename(), `Office Move timeline ${day(0)}.png`);
  const png = await readFile(await saved.path());
  // A PNG says its width 16 bytes in.
  assert.equal(png.readUInt32BE(16), 2896);
  await keep(await saved.path(), "timeline-picture.png");

  // Write a report, which fits on a page and keeps what it said.
  await page.goto(`${address}/p/OM/dashboard`);
  await page.getByRole("link", { name: "Status reports" }).click();
  await page.getByRole("button", { name: "Write a report" }).click();
  await dialog.getByLabel("How is it going?").selectOption({ label: "At risk" });
  await dialog.getByLabel("Summary").fill("The survey is done and the signs are on order.\nThe cabling has run over by a few days.");
  await dialog.getByLabel("Risks").fill("We need a second electrician to catch up before the move.");
  await dialog.getByRole("button", { name: "Create report" }).click();
  const report = page.getByRole("article", { name: "Status report" });
  await report.getByText("1 of 4 work items").waitFor();
  await report.getByText("later than Agreed plan").waitFor();
  await report.getByRole("heading", { name: "Overdue (1)" }).waitFor();
  await report.getByRole("heading", { name: "Waiting for other work (1)" }).waitFor();
  await report.getByRole("heading", { name: "Dates changed in the last 7 days (1)" }).waitFor();
  await picture("status-report");
  await page.emulateMedia({ media: "print" });
  await picture("status-report-printed");
  await page.emulateMedia({ media: null });
  assert.equal(await pages(), 1);
  await page.setViewportSize({ width: 390, height: 780 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "The report is too wide for a phone");
  await page.setViewportSize({ width: 1360, height: 820 });

  await send("PATCH", `/items/${cables}`, { due_date: day(1) });
  await page.getByRole("button", { name: "Edit", exact: true }).click();
  await dialog.getByLabel("How is it going?").selectOption({ label: "On track" });
  await dialog.getByRole("button", { name: "Save" }).click();
  await report.getByText("On track").waitFor();
  await report.getByRole("heading", { name: "Overdue (1)" }).waitFor();
  await page.getByRole("link", { name: "All status reports" }).click();
  await page.getByRole("list", { name: "Status reports" }).getByText("The survey is done").click();
  await page.getByRole("button", { name: "Delete report" }).click();
  await dialog.getByRole("button", { name: "Delete report" }).click();
  await page.getByText("There are no reports yet.").waitFor();

  // A long plan goes over several pages.
  for (let index = 0; index < 40; index++) await add(`Room ${index + 1}`, { start_date: day(index * 9), due_date: day(index * 9 + 8) });
  await page.goto(`${address}/p/OM/timeline/print`);
  await page.getByText("It prints on 2 pages.").waitFor();
  assert.equal(await pages(), 2);
  await picture("timeline-print-long");
});
