// Walks through comparing versions of an estimate, and its budget against what it really cost, in a real browser.
//
// Usage: node tests/browser/budgets.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("budgets", 18126, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const dialog = page.getByRole("dialog");
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const closed = () => page.waitForFunction(() => !document.querySelector("dialog"));
  const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const { id: skill_id } = await send("POST", "/skills", { name: "Network Engineer", hourly_rate: 5000 });
  const { id } = await send("POST", `/projects/${project.id}/estimates`, { name: "New server room" });
  for (const [task, hours_each] of [["Install firewalls", 12], ["Run cables", 20], ["Write it up", 2]]) {
    await send("POST", `/estimates/${id}/lines`, { phase: "Fit", task, quantity: 1, hours_each, skill_id });
  }
  await send("POST", `/estimates/${id}/costs`, { kind: "material", name: "Firewall", quantity: 2, unit_cost: 40000 });

  // Save a version, then change a task, take one away and add another.
  await page.goto(`${address}/p/OM/estimates/${id}`);
  await page.getByRole("link", { name: "Versions" }).click();
  await page.getByLabel("Name for the version").fill("Sent to customer");
  await press("Save a version now");
  await page.getByText("Nothing changed between these two.").waitFor();
  await page.getByRole("link", { name: "Back to the estimate" }).click();
  await press("Edit Install firewalls");
  await dialog.getByLabel("Hours each").fill("16");
  await press("Save", dialog);
  await closed();
  await press("Edit Write it up");
  await press("Delete task", dialog);
  await dialog.last().getByRole("button", { name: "Delete task" }).click();
  await closed();
  await press("Add task");
  await dialog.getByRole("textbox", { name: "Task" }).fill("Test everything");
  await dialog.getByLabel("Hours each").fill("4");
  await dialog.getByRole("combobox", { name: "Skill" }).selectOption({ label: "Network Engineer" });
  await press("Add task", dialog);
  await closed();
  await press("Approve");
  await page.getByText("Approved by").waitFor();
  await page.getByRole("link", { name: "Versions" }).click();
  const changes = page.getByRole("region", { name: "What changed" });
  // £200 more, £100 less and £200 more.
  await changes.getByRole("row", { name: /^Install firewalls.*Hours each was 12, now 16.*\+£200\.00/ }).waitFor();
  await changes.getByRole("row", { name: /^Write it up.*Removed.*-£100\.00/ }).waitFor();
  await changes.getByRole("row", { name: /^Test everything.*Added.*\+£200\.00/ }).waitFor();
  assert.equal(await changes.getByRole("row", { name: /Run cables|^Firewall/ }).count(), 0);
  await changes.getByText("+£300.00 (+12%)").waitFor();
  await picture("versions");
  await changes.getByLabel(/^To/).selectOption({ label: "Version 1, Sent to customer" });
  await page.getByText("Nothing changed between these two.").waitFor();

  // Do some of the work, and look at the budget.
  await page.getByRole("link", { name: "Back to the estimate" }).click();
  await press("Create work items");
  await page.getByText("Created 3 tasks").waitFor();
  const { lines } = await send("GET", `/estimates/${id}`);
  await send("POST", `/items/${lines[0].item_id}/time`, { day: day(-2), hours: 18 });
  await send("POST", `/items/${lines[1].item_id}/time`, { day: day(-1), hours: 6 });
  const epic = (await send("GET", `/projects/${project.id}/items`)).find((item) => item.type === "epic");
  const added = await send("POST", `/projects/${project.id}/items`, { title: "Move the old rack", type: "task", parent_id: epic.id, hours: 3, skill_id });
  await send("POST", `/items/${added.id}/time`, { day: day(-1), hours: 1 });
  await page.getByRole("link", { name: "Budget" }).click();
  const figures = page.locator(".figures");
  // £2,800 planned. £900, £1,000, £200, £150 and £800 in the end.
  await figures.getByText("£3,050.00").waitFor();
  await figures.getByText("£250.00 over budget").waitFor();
  await page.getByLabel("Hours Run cables is likely to take in all").fill("10");
  await page.keyboard.press("Tab");
  await figures.getByText("£250.00 under budget").waitFor();

  await press("Record a payment");
  await dialog.getByLabel("What it was for").fill("Invoice 1042");
  await dialog.getByLabel("Amount").fill("850");
  await dialog.getByLabel("Which cost").selectOption({ label: "Firewall" });
  await press("Record payment", dialog);
  await closed();
  await press("Record a payment");
  await dialog.getByLabel("What it was for").fill("Skip hire");
  await dialog.getByLabel("Amount").fill("99.50");
  await press("Record payment", dialog);
  await closed();
  await figures.getByText("£2,699.50").waitFor();
  await picture("budget");
  await press("Delete payment", page.getByRole("listitem").filter({ hasText: "Skip hire" }));
  await press("Delete payment", dialog);
  await figures.getByText("£2,600.00").waitFor();
  await page.getByLabel("Nothing more to pay for Firewall").check();
  await page.setViewportSize({ width: 390, height: 780 });
  assert.ok(await fits(), "The budget is too wide for a phone");
  await page.getByRole("link", { name: "Back to the estimate" }).click();
  await page.getByRole("link", { name: "Versions" }).click();
  await changes.waitFor();
  assert.ok(await fits(), "The versions are too wide for a phone");
});
