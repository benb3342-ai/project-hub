// Walks through waterfall planning in a real browser: estimate it, schedule it, and write it up.
//
// Usage: node tests/browser/planning.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("planning", 18082, async ({ page, address, picture }) => {
  const dialog = page.getByRole("dialog");
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const tab = (name) => page.getByRole("navigation", { name: "Project" }).getByRole("link", { name, exact: true }).click();
  const closed = () => dialog.waitFor({ state: "detached" });

  // Add two skills, one charged by the hour and one by the day.
  await page.getByRole("link", { name: "Admin", exact: true }).click();
  for (const [name, box, rate] of [["Network Engineer", "Hourly rate", "55"], ["Architect", "Day rate", "740"]]) {
    await press("Add skill");
    await dialog.getByLabel("Skill name").fill(name);
    await dialog.getByLabel(box).fill(rate);
    await press("Add skill", dialog);
    await closed();
  }
  await page.getByText("£740.00 a day").waitFor();
  await picture("rates");

  await page.getByRole("link", { name: "Home", exact: true }).click();
  await press("Create a project");
  await dialog.getByLabel("Name").fill("Office Move");
  await press("Create project", dialog);
  await closed();

  // Build an estimate.
  await tab("Estimates");
  await press("New estimate");
  await dialog.getByLabel("Name").fill("New server room");
  await press("Create estimate", dialog);
  const add = async ({ library, ...fields }) => {
    await press("Add task");
    await dialog.getByRole("textbox", { name: "Task" }).waitFor();
    if (library) await dialog.getByRole("combobox", { name: "Start from the library" }).selectOption({ index: 1 });
    for (const [label, value] of Object.entries(fields)) {
      if (label === "Skill") await dialog.getByRole("combobox", { name: "Skill" }).selectOption({ label: value });
      else if (label === "Task") await dialog.getByRole("textbox", { name: "Task" }).fill(value);
      else await dialog.getByLabel(label).fill(value);
    }
    if (fields.Task === "Install a firewall into a rack") await dialog.getByLabel("Save to the library").check();
    await press("Add task", dialog);
    await closed();
  };
  await add({ Task: "Design the rack layout", "Hours each": "14.8", Skill: "Architect", Phase: "Design" });
  await add({
    Task: "Install a firewall into a rack",
    Quantity: "3",
    "Hours each": "2",
    Skill: "Network Engineer",
    Phase: "Install",
    Basis: "Average of the last four installs",
  });
  await add({ library: true, Phase: "Install", Quantity: "1", Task: "Install a spare firewall" });
  // Two days at £740, and 8 hours at £55.
  await page.locator(".figures").getByText("£1,920.00").waitFor();
  await picture("estimate-draft");
  await press("Edit details");
  await dialog.getByLabel("Assumptions").fill("The racks are already in place.");
  await press("Save", dialog);
  await closed();
  await press("Approve");
  await page.getByText("Approved by Ada Lovelace").waitFor();
  assert.equal(await page.getByRole("button", { name: "Add task" }).count(), 0);
  await press("Create work items");
  await page.getByText("Created 3 tasks").waitFor();
  await picture("estimate");

  // Make the installs wait for the design.
  await tab("Timeline");
  const panel = page.locator(".panel");
  const waitFor = async (title, other) => {
    await page.locator(".undated").getByRole("link", { name: title }).click();
    await panel.getByLabel("Add work this waits for").selectOption({ label: other });
    await panel.locator(".linked").getByText(other.slice(other.indexOf(" ") + 1)).waitFor();
    await page.keyboard.press("Escape");
    await panel.waitFor({ state: "detached" });
  };
  await waitFor("Install a firewall into a rack (× 3)", "OM-3 Design the rack layout");
  await waitFor("Install a spare firewall", "OM-5 Install a firewall into a rack (× 3)");

  // Schedule everything from the hours. From a Monday: two days of design, then a day for each install.
  const monday = day((8 - new Date().getUTCDay()) % 7 || 7);
  const from = (count) => new Date(Date.parse(monday) + count * 86_400_000).toISOString().slice(0, 10);
  await page.getByLabel("Choose all").check();
  await page.getByLabel("Start from").fill(monday);
  await press("Schedule 3");
  const bar = (title) => page.locator(".bar").and(page.getByRole("button", { name: title }));
  await bar("Design the rack layout").waitFor();
  const itemDates = async (key) => {
    const item = await (await page.request.get(`${address}/api/items/by-key/${key}`)).json();
    return [item.start_date, item.due_date];
  };
  assert.deepEqual(await itemDates("OM-3"), [monday, from(1)]);
  assert.deepEqual(await itemDates("OM-5"), [from(2), from(2)]);
  assert.deepEqual(await itemDates("OM-6"), [from(3), from(3)]);

  await press("Add milestone");
  await dialog.getByLabel("Name").fill("Room ready");
  await dialog.getByLabel("Date").fill(from(4));
  await press("Add milestone", dialog);
  await page.getByRole("button", { name: "Room ready" }).waitFor();
  await press("Days");
  await picture("timeline");

  // Stretch the design by two days. The installs now start too soon, so push them back.
  const box = await bar("Design the rack layout").boundingBox();
  await page.mouse.move(box.x + box.width - 3, box.y + 10);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width + 61, box.y + 10, { steps: 5 });
  await page.mouse.up();
  await page.getByText("before the work it waits for has finished").waitFor();
  assert.deepEqual(await itemDates("OM-3"), [monday, from(3)]);
  await picture("timeline-clash");
  await page.getByRole("button", { name: /^Move (it|them) later$/ }).click();
  await page.getByText("before the work it waits for has finished").waitFor({ state: "detached" });
  assert.deepEqual(await itemDates("OM-5"), [from(4), from(4)]);
  // The last install skips the weekend.
  assert.deepEqual(await itemDates("OM-6"), [from(7), from(7)]);

  // Drag a whole bar, then open it with a click.
  const last = await bar("Install a spare firewall").boundingBox();
  await page.mouse.move(last.x + 8, last.y + 10);
  await page.mouse.down();
  await page.mouse.move(last.x + 40, last.y + 10, { steps: 5 });
  await page.mouse.up();
  await page.waitForResponse((response) => response.url().endsWith("/timeline"));
  assert.deepEqual(await itemDates("OM-6"), [from(8), from(8)]);
  await bar("Install a firewall into a rack").click();

  // Record time against the install.
  await panel.getByLabel("Hours worked").fill("7");
  await panel.getByLabel("Note about the time").fill("Second rack was tight");
  await press("Record time", panel);
  await panel.getByText("7 hours recorded of 6 estimated").waitFor();
  await picture("work-item-planning");
  await page.keyboard.press("Escape");
  await panel.waitFor({ state: "detached" });

  // Write it up in the wiki.
  await tab("Wiki");
  const create = async (title, body) => {
    await press("+ New page");
    await dialog.getByLabel("Title").fill(title);
    await press("Create page", dialog);
    await closed();
    await page.getByRole("heading", { name: title, exact: true }).waitFor();
    await press("Edit");
    await page.getByLabel("Page text").fill(body);
    await press("Save page");
    await press("Edit").then(() => press("Cancel"));
  };
  await create("Rack standards", "Leave **1U** between devices.");
  await create(
    "Server room guide",
    [
      "Follow this after OM-5. Read [[Rack standards]] first, and see [[Missing page]].",
      "",
      "## Order of work",
      "",
      "1. Check the airflow",
      "2. Fit the rails",
      "",
      "- [x] Power tested",
      "- [ ] Labels printed",
      "",
      "| Rack | Firewall |",
      "| --- | --- |",
      "| A | `fw-01` |",
      "",
      "<script>window.broken = true</script>",
      "[bad link](javascript:window.broken=true) ![plan](https://example.com/plan.png)",
    ].join("\n"),
  );
  const prose = page.locator(".prose");
  await prose.getByRole("cell", { name: "fw-01" }).waitFor();
  assert.equal(await page.evaluate(() => window.broken), undefined);
  assert.equal(await prose.locator("img, script, [href^=javascript]").count(), 0);
  assert.equal(await prose.getByRole("link", { name: "Missing page" }).count(), 0);
  await picture("wiki");
  await prose.getByRole("link", { name: "OM-5" }).click();
  await panel.getByRole("link", { name: "Server room guide" }).waitFor();
  await page.keyboard.press("Escape");
  await prose.getByRole("link", { name: "Rack standards" }).click();
  await page.getByText("Leave 1U between devices.").waitFor();

  // Bring back the first, empty version of the page.
  await page.getByText("Versions (2)").click();
  await press("Version 1");
  await press("Bring this version back", dialog);
  await page.getByText("This page is empty.").waitFor();
  await page.getByText("Versions (3)").waitFor();
  await page.getByLabel("Search the wiki").fill("airflow");
  await page.waitForFunction(() => document.querySelectorAll(".wiki nav li").length === 1);

  // The recorded time shows against the estimate.
  await tab("Estimates");
  await page.getByRole("link", { name: /New server room/ }).click();
  await page.locator("td.overdue").getByText("7").waitFor();

  await tab("Settings");
  assert.equal(await page.getByLabel("Friday").inputValue(), "7");
  await picture("working-hours");
  await page.emulateMedia({ colorScheme: "dark" });
  await tab("Timeline");
  await bar("Design the rack layout").waitFor();
  await picture("timeline-dark");

  // Nothing should be wider than a phone's screen.
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize({ width: 390, height: 780 });
  for (const name of ["Timeline", "Estimates", "Wiki"]) {
    await tab(name);
    if (name === "Estimates") await page.getByRole("link", { name: /New server room/ }).click();
    await page.locator(".timeline, .lines, .wiki article").first().waitFor();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name} is too wide for a phone`);
    await picture(`phone-${name.toLowerCase()}`);
  }
});
