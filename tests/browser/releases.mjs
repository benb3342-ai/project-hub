// Walks through releases and their notes, modules, and goals in a real browser.
//
// Usage: node tests/browser/releases.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("releases", 18144, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  await send("POST", "/projects", { name: "Website", key: "WEB" });
  await send("POST", "/projects", { name: "Operations", key: "OPS" });
  const project = await send("GET", "/projects/WEB");
  const operations = await send("GET", "/projects/OPS");
  const column = (name) => project.states.find((state) => state.name === name).id;
  const add = (title, fields, to = project) => send("POST", `/projects/${to.id}/items`, { title, ...fields });
  const epic = await add("Online booking", { type: "epic" });
  const done = { state_id: column("Done") };
  await add("Choose a time *and* a place", { type: "story", parent_id: epic.id, ...done });
  await add("Pay by card", { type: "story", parent_id: epic.id, due_date: day(40) });
  const bug = await add("The calendar skips Sundays", { type: "bug", ...done });
  await add("Train the front desk", { type: "task", due_date: day(20) }, operations);

  const dialog = page.getByRole("dialog");
  const closed = () => dialog.waitFor({ state: "detached" });
  await page.goto(`${address}/p/WEB/releases`);
  for (const [name, date] of [["2.0", day(14)], ["2.1", ""]]) {
    await page.getByRole("button", { name: "Add release" }).click();
    await dialog.getByLabel("Name").fill(name);
    await dialog.getByLabel("Date").fill(date);
    await dialog.getByRole("button", { name: "Add release" }).click();
    await closed();
  }

  // Modules.
  await page.getByRole("link", { name: "Modules", exact: true }).click();
  await page.getByRole("button", { name: "Add module" }).click();
  await dialog.getByLabel("Name").fill("Booking");
  await dialog.getByLabel("What it covers").fill("Times, places and payment");
  await dialog.getByLabel("Looked after by").selectOption("Ada Lovelace");
  await dialog.getByRole("button", { name: "Add module" }).click();
  await closed();

  // Work goes in a release and a module from its panel, and brings what is inside it.
  const panel = page.getByRole("complementary");
  await page.goto(`${address}/p/WEB/board?item=${epic.key}`);
  await panel.getByLabel("Release").selectOption("2.0");
  await panel.getByLabel("Module").selectOption("Booking");
  await panel.getByText("set the module to Booking").waitFor();
  await page.goto(`${address}/p/WEB/board?item=${bug.key}`);
  await panel.getByLabel("Release").selectOption("2.0");
  await panel.getByText("set the release to 2.0").waitFor();

  await page.goto(`${address}/p/WEB/releases/modules`);
  await page.getByText("1 of 2 done").waitFor();
  await picture("modules");
  await page.getByRole("button", { name: "Show the work in Booking" }).click();
  await page.getByRole("row").filter({ hasText: "Online booking" }).waitFor();
  assert.equal(await page.getByRole("row").filter({ hasText: "calendar" }).count(), 0);

  await page.getByRole("link", { name: "Releases", exact: true }).click();
  await page.getByText("2 of 3 done").waitFor();
  await page.getByText("1 work item planned after it").waitFor();
  await picture("releases");
  await page.getByRole("link", { name: /^2\.0/ }).click();
  await page.getByRole("button", { name: "Edit release notes" }).click();
  await page.getByRole("button", { name: "Add the finished work" }).click();
  const notes = page.getByRole("textbox", { name: "Release notes" });
  assert.match(await notes.inputValue(), /^## New and improved\n\n- Choose a time \\\*and\\\* a place \(WEB-2\)\n\n## Fixed/);
  await page.getByRole("button", { name: "Save notes" }).click();
  await page.getByText("Choose a time *and* a place (").waitFor();
  await picture("release-notes");

  await page.getByRole("button", { name: "Mark as released" }).click();
  await dialog.getByLabel(/^Move the 1 unfinished work item/).selectOption("2.1");
  await dialog.getByRole("button", { name: "Mark as released" }).click();
  await closed();
  await page.getByText("2 of 2 done").waitFor();
  await page.getByRole("button", { name: "Copy to the wiki" }).click();
  await page.getByRole("heading", { name: "2.0 release notes" }).waitFor();

  // A goal with a number to watch, and work in two projects.
  await page.getByRole("link", { name: "Goals", exact: true }).click();
  await page.getByRole("button", { name: "Add goal" }).click();
  await dialog.getByLabel("What you want to achieve").fill("Fewer calls to the front desk");
  await dialog.getByLabel("By", { exact: true }).fill(day(90));
  await dialog.getByRole("button", { name: "Add a measure" }).click();
  await dialog.getByLabel("Measure 1", { exact: true }).fill("Calls a week");
  await dialog.getByLabel("Starts at").fill("40");
  await dialog.getByLabel("Aiming for").fill("10");
  await picture("goal-form");
  await dialog.getByRole("button", { name: "Add goal" }).click();
  await closed();
  const finder = page.getByLabel("Link work to this goal");
  for (const words of ["front desk", "online"]) {
    await finder.fill(words);
    await page.getByRole("button", { name: words === "online" ? /Online booking/ : /Train the front/ }).click();
    await page.getByRole("list", { name: "Work for this goal" }).getByText(words === "online" ? "Online booking" : "Train the front").waitFor();
  }
  await page.getByText("1 of 3 done").waitFor();
  await page.getByLabel("Calls a week now").fill("25");
  await page.getByRole("button", { name: "Update" }).click();
  await page.getByText("25 from 40, aiming for 10").waitFor();
  await picture("goal");
  await page.getByRole("link", { name: "All goals" }).click();
  await page.getByText("50%").waitFor();
  await page.goto(`${address}/p/WEB/board?item=${epic.key}`);
  await panel.getByRole("link", { name: "Fewer calls to the front desk" }).waitFor();

  await page.setViewportSize({ width: 390, height: 780 });
  const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  await page.goto(`${address}/goals`);
  await page.getByText("50%").waitFor();
  assert.ok(await fits(), "The goals are too wide for a phone");
  await page.getByRole("link", { name: /^Fewer calls/ }).click();
  await page.getByRole("heading", { name: "Measures" }).waitFor();
  assert.ok(await fits(), "A goal is too wide for a phone");
  await page.goto(`${address}/p/WEB/releases`);
  await page.getByRole("link", { name: /^2\.0/ }).click();
  await page.getByText("2 of 2 done").waitFor();
  assert.ok(await fits(), "A release is too wide for a phone");
});
