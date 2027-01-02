// Walks through the command menu, keyboard shortcuts and moving cards without a mouse in a real browser.
//
// Usage: node tests/browser/keyboard.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("keyboard", 18136, async ({ page, address, picture }) => {
  const send = (path, data) => page.request.post(`${address}/api${path}`, { data }).then((answer) => answer.json());
  const get = (path) => page.request.get(`${address}/api${path}`).then((answer) => answer.json());
  const press = async (...keys) => {
    for (const key of keys) await page.keyboard.press(key);
  };
  await send("/projects", { name: "Leeds Office", key: "LO" });
  const project = await get("/projects/LO");
  for (const title of ["Fit the rack", "Order switches", "Label cables"]) await send(`/projects/${project.id}/items`, { title });
  await page.reload();

  // The menu finds things to do as well as things to read.
  await page.getByRole("link", { name: "LO Leeds Office" }).waitFor();
  await press("Control+k");
  const menu = page.getByRole("dialog", { name: "Search everything" });
  await picture("command-menu");
  await menu.getByLabel("Search every project").fill("open leeds");
  await menu.getByRole("option", { name: "Open Leeds Office" }).waitFor();
  await press("Enter");
  await page.waitForURL("**/p/LO/board");
  await page.getByRole("link", { name: "Fit the rack" }).waitFor();

  // Single keys do the most common things, but not while someone is typing.
  await press("g", "l");
  await page.waitForURL("**/p/LO/backlog");
  await page.getByLabel("Search work items").fill("gc?");
  assert.equal(await page.getByLabel("Search work items").inputValue(), "gc?");
  assert.equal(await page.getByRole("dialog").count(), 0);
  await page.getByLabel("Search work items").fill("");
  await page.getByLabel("Search work items").blur();
  await press("?");
  const list = page.getByRole("dialog", { name: "Keyboard shortcuts" });
  await list.getByText("Pick it up, and put it down").waitFor();
  await picture("keyboard-shortcuts");
  await list.getByLabel("Use the keys that work on their own").uncheck();
  await list.getByRole("button", { name: "Close" }).click();
  await press("g", "b", "?");
  assert.match(page.url(), /backlog$/);
  assert.equal(await page.getByRole("dialog").count(), 0);
  await page.evaluate(() => localStorage.setItem("single keys", "on"));
  await press("g", "b");
  await page.waitForURL("**/p/LO/board");

  // Add work, then change it, without touching the mouse.
  await press("c");
  await page.keyboard.type("Test the firewall");
  await press("Enter");
  const panel = page.getByRole("complementary");
  await panel.getByText("LO-4").waitFor();
  await page.evaluate(() => document.activeElement?.blur());
  await press("a");
  await page.waitForFunction(() => document.querySelector(".panel select:has(option:checked)") && [...document.querySelectorAll(".panel option:checked")].some((option) => option.textContent === "Ada Lovelace"));
  await press("Control+k");
  await menu.getByLabel("Search every project").fill("move in progress");
  await menu.getByRole("option", { name: "Move to In progress" }).waitFor();
  await picture("command-for-item");
  await press("Enter");
  const column = (name) => page.getByRole("list", { name, exact: true });
  await column("In progress").getByText("Test the firewall").waitFor();
  await press("Escape");
  await panel.waitFor({ state: "detached" });

  // Pick up a card and carry it to another column.
  const titles = (name) => column(name).locator(".card .title").allTextContents();
  const words = page.getByRole("status").filter({ hasText: /Mov|Left/ });
  await column("Backlog").getByRole("link", { name: "Fit the rack" }).focus();
  await press("ArrowDown", "Space", "ArrowRight");
  await words.getByText("To do, 1 of 1").waitFor();
  await press("ArrowRight", "ArrowDown");
  await words.getByText("In progress, 2 of 2").waitFor();
  await picture("moving-with-keyboard");
  await press("Escape");
  await words.getByText("Left LO-2 Order switches where it was.").waitFor();
  assert.deepEqual(await titles("Backlog"), ["Fit the rack", "Order switches", "Label cables"]);
  await press("Space", "ArrowRight", "ArrowRight", "Space");
  await words.getByText("Moved LO-2 Order switches to In progress, 1 of 2.").waitFor();
  assert.deepEqual(await titles("In progress"), ["Order switches", "Test the firewall"]);
  const item = await get("/items/by-key/LO-2");
  assert.equal(item.state_id, project.states.find((state) => state.name === "In progress").id);
  // The card keeps the focus, so it can be opened or moved again.
  await page.waitForFunction(() => document.activeElement?.matches(".card") && document.activeElement.textContent.includes("Order switches"));
  await press("Space", "ArrowDown", "Enter");
  await page.waitForFunction(() => document.querySelectorAll('[aria-label="In progress"] .card .title')[1]?.textContent === "Order switches");
  await press("Enter");
  await panel.getByText("LO-2", { exact: true }).waitFor();
  await press("Escape");

  // The backlog works the same way, and keeps epics out of a list of stories.
  await send(`/projects/${project.id}/items`, { title: "Whole office", type: "epic" });
  await press("g", "l");
  await page.getByRole("link", { name: "Fit the rack" }).focus();
  await press("Space", "ArrowDown", "Space");
  await words.getByText(/^Moved LO-1 .* 2 of/).waitFor();
  const rows = await page.getByRole("list", { name: "Backlog" }).locator(".row .title").allTextContents();
  assert.equal(rows.indexOf("Fit the rack"), 1, rows.join());
  await page.getByRole("link", { name: "Whole office" }).focus();
  await press("Space", "ArrowDown", "ArrowUp", "ArrowUp", "ArrowUp");
  const before = await get(`/projects/${project.id}/items`);
  await press("Space");
  assert.deepEqual(await get(`/projects/${project.id}/items`), before);
});
