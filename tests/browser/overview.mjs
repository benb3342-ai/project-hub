// Walks through a project's overview, and putting projects away, in a real browser.
//
// Usage: node tests/browser/overview.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("overview", 18133, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const day = (days) => new Date(Date.now() + days * 86400000).toISOString().slice(0, 10);
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const dialog = page.getByRole("dialog");

  await send("POST", "/projects", { name: "Leeds Office", key: "LO" });
  const project = await send("GET", "/projects/LO");
  const stateOf = (category) => project.states.find((state) => state.category === category).id;
  await send("PATCH", `/projects/${project.id}`, { description: "Move the **Leeds** network into the new building before the lease ends." });
  for (const [name, email, role] of [["Grace Hopper", "grace@example.com", "member"], ["Sam Smith", "sam@example.com", "viewer"]]) {
    const person = await send("POST", "/users", { name, email, password: "long enough password" });
    await send("PUT", `/projects/${project.id}/members/${person.id}`, { role });
  }
  const add = async (title, type, category, rest = {}) => {
    const item = await send("POST", `/projects/${project.id}/items`, { title, type, ...rest });
    if (category) await send("PATCH", `/items/${item.id}`, { state_id: stateOf(category) });
    return item.id;
  };
  const rack = await add("Fit out the server room", "epic", "in_progress");
  await add("Fit the racks", "task", "done", { parent_id: rack, start_date: day(-20), due_date: day(-10) });
  await add("Run the cables", "task", "in_progress", { parent_id: rack, due_date: day(-1) });
  const cut = await add("Cut over", "epic");
  await add("Move the switches", "task", null, { parent_id: cut, due_date: day(30) });
  await add("Order labels", "task", "done");
  await send("POST", `/projects/${project.id}/milestones`, { name: "Handover", date: day(40) });

  // The overview adds it all up.
  await page.goto(`${address}/p/LO/overview`);
  await page.getByRole("img", { name: "All work: 2 of 4 done, and 1 in progress" }).waitFor();
  await page.locator(".totals div", { hasText: "Overdue" }).getByText("1", { exact: true }).waitFor();
  await page.getByRole("img", { name: "Fit out the server room: 1 of 2 done, and 1 in progress" }).waitFor();
  const dates = await page.locator(".overview-dates li").allInnerTexts();
  assert.equal(dates.length, 3, dates.join());
  assert.match(dates[2], /Handover/);
  await page.locator(".overview-people li", { hasText: "Sam Smith" }).getByText("Viewer").waitFor();

  // Keep a link there.
  await press("Add a link");
  await dialog.getByLabel("Address").fill("https://example.com/drawings");
  await dialog.getByLabel("Name (optional)").fill("Floor drawings");
  await press("Save link", dialog);
  assert.equal(await page.getByRole("link", { name: "Floor drawings" }).getAttribute("href"), "https://example.com/drawings");
  await dialog.waitFor({ state: "detached" });
  await picture("overview");

  // Archive it. It can still be read, but not changed.
  await page.getByRole("link", { name: "Settings", exact: true }).click();
  await press("Archive this project");
  await page.getByText("This project is archived.").waitFor();
  assert.equal(await page.locator(".sidebar").getByRole("link", { name: /Leeds Office/ }).count(), 0);
  await page.goto(`${address}/p/LO/board`);
  await page.locator(".card", { hasText: "Run the cables" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "+ New work item" }).count(), 0);
  await picture("archived-project");

  // Find it among the archived projects, and bring it back.
  await page.getByRole("link", { name: "Archived projects" }).click();
  await press("Bring back Leeds Office");
  await page.getByText("Nothing is archived.").waitFor();
  await page.locator(".sidebar").getByRole("link", { name: /Leeds Office/ }).waitFor();

  // Deleting one asks for its key, and it can be restored.
  await page.goto(`${address}/p/LO/settings`);
  await press("Delete this project");
  await dialog.getByLabel("Type LO to confirm").fill("XX");
  await press("Delete this project", dialog);
  await dialog.getByText("Type LO").last().waitFor();
  await dialog.getByLabel("Type LO to confirm").fill("LO");
  await picture("delete-project");
  await press("Delete this project", dialog);
  await page.getByText("Deleted by Ada Lovelace").waitFor();
  assert.equal(await page.locator(".sidebar").getByRole("link", { name: /Leeds Office/ }).count(), 0);
  await picture("deleted-projects");
  await press("Restore Leeds Office");
  await page.locator(".sidebar").getByRole("link", { name: /Leeds Office/ }).click();
  await page.locator(".card", { hasText: "Run the cables" }).waitFor();
});
