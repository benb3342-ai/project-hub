// Walks through saving work for Excel, and importing it from files, in a real browser.
//
// Usage: node tests/browser/csv.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { walkthrough } from "./shared.mjs";

await walkthrough("csv", 18092, async ({ page, address, picture }) => {
  const send = async (method, path, data, session = page.request) => {
    const response = await session.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const add = async (name, role) => {
    const { id } = await send("POST", "/users", { name, email: `${name.split(" ")[0].toLowerCase()}@example.com`, password: "correct horse battery" });
    await send("PUT", `/projects/${project.id}/members/${id}`, { role });
    return id;
  };
  const grace = await add("Grace Hopper", "member");
  await add("Vera Rubin", "viewer");
  await send("POST", `/projects/${project.id}/sprints`, { name: "Sprint 1" });
  const get = (number) => send("GET", `/items/by-key/OM-${number}`);
  const dialog = page.getByRole("dialog");
  const choose = (name, text, encoding) => dialog.getByLabel("CSV file").setInputFiles({ name, mimeType: "text/csv", buffer: Buffer.from(text, encoding) });
  const saved = async (click) => {
    const [download] = await Promise.all([page.waitForEvent("download"), click()]);
    return { name: download.suggestedFilename(), text: await readFile(await download.path(), "utf8") };
  };

  // A Jira file from the empty backlog. Everything is matched by itself, apart from what only a person can know.
  await page.goto(`${address}/p/OM/backlog`);
  await page.getByRole("button", { name: "Import" }).click();
  await choose("book.xlsx", "PK\u0003\u0004");
  await dialog.getByText("That is an Excel workbook").waitFor();
  await choose(
    "jira.csv",
    `Summary,Issue key,Issue id,Issue Type,Status,Priority,Assignee,Due date,Labels,Labels,Sprint,Original estimate,Parent
New server room,OPS-1,1001,Epic,To Do,High,,,,,,,
Fit out the rack,OPS-2,1002,Story,In Review,Highest,G. Hopper,12/Feb/27 12:00 AM,network,power,OPS Sprint 7,14400,1001
Mount the firewall,OPS-3,1003,Sub-task,Done,Medium,G. Hopper,,network,,OPS Sprint 7,7200,1002
Label the cables,OPS-4,1004,Sub-task,To Do,Low,,soon,,,,,1002
`,
  );
  const row = (title) => dialog.getByRole("table", { name: "What will be added" }).getByRole("row").filter({ hasText: title }).first();
  await row("Fit out the rack").getByText("In progress").waitFor();
  await dialog.getByText("“soon” isn't a date").waitFor();
  await dialog.getByText("New labels: network, power").waitFor();
  assert.equal(await dialog.getByLabel("Hours are written in").inputValue(), "seconds");
  await dialog.getByLabel("Assignee G. Hopper becomes").selectOption("Grace Hopper");
  await row("Fit out the rack").getByText("Grace Hopper").waitFor();
  await dialog.getByLabel("Sprint OPS Sprint 7 becomes").selectOption("A new sprint");
  await dialog.getByText("1 new sprint will be made").waitFor();
  await picture("import-jira");
  await dialog.getByRole("button", { name: "Import 4 work items" }).click();
  await dialog.getByText("Imported 4 work items").waitFor();
  await dialog.getByRole("button", { name: "Done" }).click();
  await page.getByRole("heading", { name: "OPS Sprint 7" }).waitFor();
  const rack = await get(2);
  assert.deepEqual([rack.assignee_id, rack.hours, rack.due_date, rack.parent_id], [grace, 4, "2027-02-12", (await get(1)).id]);
  assert.match(rack.description, /OPS-2/);

  // An Excel file with unusual headings, saved the old way, where é isn't UTF-8.
  await page.getByRole("link", { name: "Table", exact: true }).click();
  await page.getByRole("button", { name: "Import" }).click();
  await choose("list.csv", "Job;When;Size\nPaint the café;03/04/2027;2,5\n", "latin1");
  await dialog.getByRole("combobox", { name: "Title", exact: true }).selectOption("Job");
  await row("Paint the café").waitFor();
  await dialog.getByRole("combobox", { name: "Due", exact: true }).selectOption("When");
  await row("Paint the café").getByText("3 Apr 2027").waitFor();
  await dialog.getByLabel("03/04/2027 means").selectOption("4 March 2027");
  await row("Paint the café").getByText("4 Mar 2027").waitFor();
  await dialog.getByRole("combobox", { name: "Points" }).selectOption("Size");
  await dialog.getByRole("button", { name: "Import 1 work item" }).click();
  await dialog.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: "Title of OM-5:" }).getByText("Paint the café").waitFor();
  assert.equal((await get(5)).points, 2.5);

  // Saving takes what the filters show, in the order of the table.
  await send("POST", `/items/${rack.id}/time`, { day: "2027-02-01", hours: 3, note: "Rails" });
  await page.reload();
  await page.getByRole("search").getByRole("button", { name: "Type" }).click();
  await page.locator(".popover-panel").getByLabel("Story", { exact: true }).check();
  await page.keyboard.press("Escape");
  await page.getByRole("columnheader", { name: "Title" }).getByRole("button").click();
  await page.getByRole("columnheader", { name: "Title" }).getByRole("button").click();
  await page.getByRole("button", { name: "Export" }).click();
  await page.getByText("Saves what the filters show").waitFor();
  await picture("export");
  const work = await saved(() => page.getByRole("button", { name: "2 work items" }).click());
  assert.match(work.name, /^OM work items .*\.csv$/);
  assert.deepEqual([...work.text.matchAll(/^OM-\d+/gm)].map(String), ["OM-5", "OM-2"]);
  await page.getByRole("button", { name: "Export" }).click();
  const time = await saved(() => page.getByRole("button", { name: "Time recorded on them" }).click());
  assert.match(time.text, /2027-02-01,Ada Lovelace,3,Rails,OM-2/);

  // Our own file needs no matching, and warns that it would make copies.
  await page.getByRole("button", { name: "Import" }).click();
  await choose(work.name, work.text);
  await dialog.getByText("2 rows have the number of a work item already in this project").waitFor();
  assert.equal(await dialog.getByText("What should these become?").count(), 0);
  await dialog.getByRole("button", { name: "Cancel" }).click();

  // Estimates.
  const estimate = await send("POST", `/projects/${project.id}/estimates`, { name: "Server room" });
  await send("POST", `/estimates/${estimate.id}/lines`, { task: "Install firewall", quantity: 1, hours_each: 2 });
  await page.getByRole("link", { name: "Estimates", exact: true }).click();
  const all = await saved(() => page.getByRole("link", { name: "Export all" }).click());
  await page.getByRole("link", { name: /Server room/ }).click();
  await page.getByRole("heading", { name: "Server room" }).waitFor();
  const one = await saved(() => page.getByRole("link", { name: "Export", exact: true }).click());
  assert.deepEqual([all.name, one.name], ["Estimates.csv", "Server room.csv"]);
  assert.match(one.text, /Server room,Draft,Labour,,Install firewall/);

  // Someone who can only look can export, but not import.
  const other = await page.context().browser().newContext();
  await send("POST", "/login", { email: "vera@example.com", password: "correct horse battery" }, other.request);
  const theirs = await other.newPage();
  await theirs.goto(`${address}/p/OM/table`);
  await theirs.getByRole("button", { name: "Export" }).waitFor();
  assert.equal(await theirs.getByRole("button", { name: "Import" }).count(), 0);
  await other.close();
});
