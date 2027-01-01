// Walks through rules that change work by themselves, and limits on moving it between columns, in a real browser.
//
// Usage: node tests/browser/rules.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("rules", 18131, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const grace = (await send("POST", "/users", { name: "Grace Hopper", email: "grace@example.com", password: "correct horse battery" })).id;
  await send("PUT", `/projects/${project.id}/members/${grace}`, { role: "member" });
  const add = (title, more = {}) => send("POST", `/projects/${project.id}/items`, { title, ...more });
  const story = await add("Fit out the rack");
  const inside = { type: "task", parent_id: story.id };
  await add("Mount the firewall", inside);
  await add("Label the cables", inside);

  // One rule is ready made, and another is made from nothing.
  await page.goto(`${address}/p/OM/settings`);
  const dialog = page.getByRole("dialog");
  await page.getByRole("button", { name: "+ Finish work when everything inside it is finished" }).click();
  await picture("rule");
  await dialog.getByRole("button", { name: "Save rule" }).click();
  await page.getByText("When everything inside any work is finished, move it to Done. Not used yet.").waitFor();
  await page.getByRole("button", { name: "New rule" }).click();
  await dialog.getByLabel("Name").fill("Give new bugs to Grace");
  await dialog.getByLabel("For").selectOption("Bug");
  await dialog.getByLabel("When").selectOption("it is added");
  await dialog.getByLabel("Assign it to").selectOption("Grace Hopper");
  await dialog.getByLabel("Set its priority to").selectOption("High");
  await dialog.getByRole("button", { name: "Save rule" }).click();
  await page.getByText("When a Bug is added, assign it to Grace Hopper and set its priority to High.").waitFor();

  // Done can only be reached from In progress, by Grace, with someone assigned.
  const done = page.locator(".settings-list li").filter({ has: page.getByLabel("Limit for Done") });
  const saved = (action) => Promise.all([page.waitForResponse((response) => response.request().method() === "PATCH" && response.ok()), action()]);
  await done.getByText("Moving work here").click();
  await saved(() => done.getByLabel("Where work can come from to Done", { exact: true }).selectOption("only these columns"));
  for (const name of ["Backlog", "To do", "Cancelled"]) {
    await saved(() => done.getByRole("group", { name: "Columns that work" }).getByLabel(name).click());
  }
  await saved(() => done.getByLabel("Who can move work to Done", { exact: true }).selectOption("project admins and these people"));
  await saved(() => done.getByRole("group", { name: "People who can" }).getByLabel("Grace Hopper").click());
  await saved(() => done.getByRole("group", { name: "What to fill in" }).getByLabel("Assignee").click());
  await done.getByText("Moving work here (3 limits)").waitFor();
  await picture("limits");

  // The panel greys out columns that work can't go to, and says what is missing.
  await page.goto(`${address}/p/OM/board?item=OM-2`);
  const panel = page.getByRole("complementary");
  const status = panel.getByLabel("Status");
  await status.locator("option", { hasText: "Done" }).and(page.locator(":disabled")).waitFor({ state: "attached" });
  await saved(() => status.selectOption("In progress"));
  await status.selectOption("Done");
  await page.getByText("Before this can move to Done, it needs someone assigned to it.").first().waitFor();
  await picture("held-back");
  await saved(() => panel.getByLabel("Assignee").selectOption("Ada Lovelace"));
  await saved(() => status.selectOption("Done"));
  await panel.getByRole("button", { name: "Close" }).click();

  // Finishing the last task finishes the story, although the column would have held a person back.
  const column = (name) => page.getByRole("list", { name, exact: true });
  const card = (title) => page.locator(".card", { hasText: title });
  const last = (await send("GET", `/projects/${project.id}/items`)).find((item) => item.title === "Label the cables");
  const cancelled = project.states.find((state) => state.name === "Cancelled").id;
  await send("PATCH", `/items/${last.id}`, { state_id: cancelled });
  await page.reload();
  await column("Done").getByText("Fit out the rack").waitFor();
  await card("Fit out the rack").click();
  await panel.getByText("The rule “Finish work when everything inside it is finished”").waitFor();
  await picture("by-a-rule");
});
