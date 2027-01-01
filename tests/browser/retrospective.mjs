// Walks through looking back at a sprint in a real browser.
//
// Usage: node tests/browser/retrospective.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("retrospective", 18105, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  await page.goto(`${address}/p/OM/sprints/retrospective`);
  await page.getByText("The retrospective opens once a sprint starts.").waitFor();

  const sprint = async (name, offset) =>
    (await send("POST", `/projects/${project.id}/sprints`, { name, start_date: day(offset), end_date: day(offset + 13) })).id;
  const first = await sprint("Sprint 1", -14);
  await sprint("Sprint 2", 0);
  await send("POST", `/sprints/${first}/start`);
  await send("POST", `/sprints/${first}/complete`, {});
  await page.goto(`${address}/p/OM/sprints`);
  await page.getByRole("combobox", { name: "Sprint" }).selectOption({ label: "Sprint 1, completed" });
  await page.locator("section").getByRole("link", { name: "Retrospective" }).click();

  const column = (name) => page.getByRole("list", { name, exact: true });
  const add = async (name, text) => {
    await page.getByLabel(`Add to ${name}`).fill(text);
    await page.getByLabel(`Add to ${name}`).press("Enter");
    await column(name).getByText(text).waitFor();
  };
  await add("What went well", "The racks arrived two days early");
  await add("What went well", "Handover notes were clear");
  await add("What didn't go well", "We ran out of cable on the second day");
  await add("What didn't go well", "Order spare cable before each job");

  // The last one is really an action, so drag it across and make it into work.
  const card = (text) => page.locator(".retro li").filter({ hasText: text });
  await card("Order spare cable").dragTo(column("Actions"));
  await column("Actions").getByText("Order spare cable").waitFor();
  await card("Handover notes").dragTo(card("The racks arrived"), { targetPosition: { x: 20, y: 5 } });
  await page.waitForFunction(() => document.querySelector(".retro li")?.textContent?.includes("Handover"));
  await page.getByRole("button", { name: "Create work item" }).click();
  const dialog = page.getByRole("dialog");
  await picture("make-item");
  await dialog.getByLabel("Person").selectOption({ label: "Ada Lovelace" });
  await dialog.getByLabel("Sprint").selectOption({ label: "Sprint 2" });
  await dialog.getByRole("button", { name: "Create work item" }).click();
  await column("Actions").getByRole("link", { name: "OM-1, Backlog" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Create work item" }).count(), 0);

  await page.getByRole("button", { name: "Edit We ran out of cable" }).click();
  await page.getByLabel("Change this card").fill("We ran out of cable on the first day");
  await page.getByRole("button", { name: "Save" }).click();
  await column("What didn't go well").getByText("the first day").waitFor();
  await add("Actions", "Book the goods lift a week ahead");
  await picture("retrospective");
  await page.emulateMedia({ colorScheme: "dark" });
  await picture("retrospective-dark");

  // Everything is still there after a reload, and the work item knows where it came from.
  await page.reload();
  await page.locator(".retro").waitFor();
  assert.deepEqual(await page.locator(".retro ul").evaluateAll((lists) => lists.map((list) => list.children.length)), [2, 1, 2]);
  assert.match(await page.locator(".retro li").first().innerText(), /Handover/);
  await page.getByRole("link", { name: "OM-1, Backlog" }).click();
  await page.locator(".panel").getByText("From the retrospective for Sprint 1.").waitFor();
});
