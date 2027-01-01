// Walks through filling in a week's timesheet and adding up time in reports, in a real browser.
//
// Usage: node tests/browser/timesheets.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("timesheets", 18127, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const me = await send("GET", "/me");
  for (const [name, key] of [["Office Move", "OM"], ["Support", "SUP"]]) await send("POST", "/projects", { name, key });
  const [move, support] = [await send("GET", "/projects/OM"), await send("GET", "/projects/SUP")];
  const { id: skill_id } = await send("POST", "/skills", { name: "Network Engineer" });
  const state_id = move.states.find((state) => state.category === "in_progress").id;
  await send("POST", `/projects/${move.id}/items`, { title: "Install firewalls", assignee_id: me.id, state_id, skill_id });
  await send("POST", `/projects/${support.id}/items`, { title: "Answer the phones" });
  const monday = day(-((new Date().getUTCDay() + 6) % 7));
  await send("POST", "/holidays", { name: "Founder's day", start_date: monday });

  await page.reload();
  await page.getByRole("link", { name: "Time", exact: true }).click();
  const box = (key, weekday) => page.getByRole("textbox", { name: new RegExp(`^${key}, ${weekday}`) });
  const saved = () => page.waitForResponse((response) => response.request().method() === "PUT" && response.ok());
  const week = page.getByLabel("Total for the week");
  await page.getByText("Founder's day").waitFor();
  await box("OM-1", "Mon").fill("7.5");
  // Enter goes down a row, and leaves the last one.
  let done = saved();
  await page.keyboard.press("Enter");
  await done;
  await page.getByLabel("Add work to the timesheet").fill("phones");
  await page.getByRole("button", { name: /SUP-1/ }).click();
  await box("SUP-1", "Tue").fill("1:30");
  done = saved();
  await page.keyboard.press("Tab");
  await done;
  await week.getByText("9", { exact: true }).waitFor();
  await box("OM-1", "Wed").fill("lots");
  await page.keyboard.press("Tab");
  assert.equal(await box("OM-1", "Wed").getAttribute("aria-invalid"), "true");
  await box("OM-1", "Wed").fill("6");
  await page.keyboard.press("Tab");
  await week.getByText("15", { exact: true }).waitFor();
  assert.equal(await box("SUP-1", "Tue").inputValue(), "1.5");
  await picture("timesheet");

  // Emptying a box takes the time away. Another week starts with the unfinished work from this one.
  await box("OM-1", "Wed").fill("");
  await page.keyboard.press("Tab");
  await week.getByText("9", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Week after" }).click();
  await week.getByText("0", { exact: true }).waitFor();
  await box("SUP-1", "Mon").waitFor();
  await page.getByRole("button", { name: "This week" }).click();
  await week.getByText("9", { exact: true }).waitFor();

  await page.getByRole("link", { name: "Reports" }).click();
  await page.getByLabel("Period").selectOption("This week");
  await page.getByLabel("A row for each").selectOption("Project");
  await page.getByLabel("A column for each").selectOption("Skill needed");
  const row = (name) => page.getByRole("row", { name });
  await row("Support 1.5 1.5").waitFor();
  await row("Total 7.5 1.5 9").waitFor();
  await picture("time-report");
  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "Export this table" }).click();
  const file = await readFile(await (await download).path(), "utf8");
  assert.match(file, /Project,Network Engineer,No skill set,Total hours\r\nOffice Move,7\.5,,7\.5\r\nSupport,,1\.5,1\.5/);
  await page.getByLabel("A column for each").selectOption("Only totals");
  await page.getByLabel(/^Project/).selectOption("Support");
  await row(/^Total 1\.5/).waitFor();
  assert.equal(await row(/Office Move/).count(), 0);

  await page.setViewportSize({ width: 390, height: 780 });
  assert.ok(await fits(), "The report is too wide for a phone");
  await page.getByRole("link", { name: "Your week" }).click();
  await week.waitFor();
  assert.ok(await fits(), "The timesheet is too wide for a phone");
});
