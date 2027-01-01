// Walks through templates, repeating work and links between work items in a real browser.
//
// Usage: node tests/browser/repeating.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("repeating", 18100, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const { id } = await send("POST", "/projects", { name: "Office Move", key: "OM" });
  await send("POST", `/projects/${id}/types`, { name: "Site visit", base: "task", icon: "pin", colour: "teal" });
  await send("POST", `/projects/${id}/fields`, { name: "Site", kind: "choice", options: ["Leeds", "York"] });
  await send("POST", `/projects/${id}/labels`, { name: "On site", colour: "#2a9d8f" });
  const get = (number) => send("GET", `/items/by-key/OM-${number}`);
  const dialog = page.getByRole("dialog");
  const field = (name) => dialog.locator(".field", { has: page.locator(`span:text-is("${name}")`) }).locator("input, select");

  // Make a template, with the cursor in a text box when Enter saves it.
  await page.goto(`${address}/p/OM/settings`);
  await page.getByRole("button", { name: "New template" }).click();
  await dialog.getByLabel("Title starts with").fill("Visit");
  await field("Type").selectOption("Site visit");
  await field("Site").selectOption("York");
  await dialog.getByLabel("Assignee").selectOption("Ada Lovelace");
  await dialog.getByLabel("Hours").fill("3");
  await dialog.getByLabel("On site").check();
  await dialog.getByRole("textbox", { name: "Description" }).fill("## Before you go\n- [ ] Book parking\n- [ ] Tell reception\n\n## On site\n- [ ] Take photos of the rack");
  await dialog.getByLabel("Template name").fill("Survey visit");
  await picture("template");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Edit Survey visit" }).click();
  assert.equal(await field("Site").locator("option:checked").innerText(), "York");
  await dialog.getByRole("button", { name: "Cancel" }).click();

  // Use it on the board. The title starts as the template says, and the new work opens.
  const panel = page.locator(".panel");
  await page.goto(`${address}/p/OM/board`);
  await page.getByRole("button", { name: "Add work to To do" }).click();
  await page.getByLabel("Type of new work").selectOption("Survey visit");
  const title = page.getByLabel("Title of new work in To do");
  assert.equal(await title.inputValue(), "Visit ");
  await title.focus();
  await page.keyboard.press("End");
  await page.keyboard.type("the York office");
  await page.keyboard.press("Enter");
  await panel.getByText("Take photos of the rack").waitFor();
  await picture("from-template");
  const visit = await get(1);
  assert.deepEqual([visit.title, visit.hours, visit.label_ids.length, Object.keys(visit.field_values).length], ["Visit the York office", 3, 1, 1]);
  const states = (await send("GET", "/projects/OM")).states;
  assert.equal(states.find((state) => state.id === visit.state_id).name, "To do");

  // Turn a work item into a template. Ticked boxes start again.
  await send("PATCH", `/items/${visit.id}`, { description: "- [x] Done\n- [ ] Not done" });
  await page.goto(`${address}/p/OM/backlog?item=OM-1`);
  await panel.getByRole("button", { name: "More" }).click();
  await panel.getByRole("button", { name: "Save as a template" }).click();
  assert.equal(await dialog.getByRole("textbox", { name: "Description" }).inputValue(), "- [ ] Done\n- [ ] Not done");
  await dialog.getByLabel("Template name").fill("Quick visit");
  await dialog.getByRole("button", { name: "Save template" }).click();
  await dialog.waitFor({ state: "detached" });
  await page.keyboard.press("Escape");
  const section = page.locator(".backlog-section", { has: page.getByRole("heading", { name: "Backlog", exact: true }) });
  await section.getByLabel("Type of new item").selectOption("Quick visit");
  await section.getByLabel("Add to Backlog").fill("Visit Hull");
  await page.keyboard.press("Enter");
  await panel.getByText("OM-2").waitFor();

  // Patching on the same weekday every month, filled in from a template, starting today.
  await page.goto(`${address}/p/OM/settings`);
  await page.getByRole("button", { name: "New repeating work" }).click();
  await dialog.getByLabel("Fill in from a template").selectOption("Quick visit");
  await dialog.getByRole("checkbox", { name: "On site" }).and(page.locator(":checked")).waitFor();
  await dialog.getByLabel("Days, weeks or months").selectOption("weekday");
  await dialog.getByLabel("starting on").fill("2027-01-12");
  await dialog.getByText("Every month on the second Tuesday.").waitFor();
  await dialog.getByLabel("Days, weeks or months").selectOption("day");
  await dialog.getByLabel("starting on").fill(day(0));
  await dialog.getByLabel("Days until it is due").fill("3");
  await field("Title").fill("Patch the servers");
  await picture("repeat");
  await dialog.getByRole("button", { name: "Save" }).click();
  await page.getByRole("link", { name: "OM-3" }).click();
  await panel.getByText("Every day.").waitFor();
  await panel.getByText("Repeating work created this").waitFor();
  const patching = await get(3);
  assert.deepEqual([patching.title, patching.start_date, patching.due_date], ["Patch the servers", day(0), day(3)]);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Pause Patch the servers" }).click();
  await page.getByText("Every day. Paused.").waitFor();
  await page.getByRole("button", { name: "Resume Patch the servers" }).click();
  await page.getByText("Every day. Next on").waitFor();
  await page.getByRole("button", { name: "Edit Patch the servers" }).click();
  await dialog.getByLabel("Every").fill("2");
  await dialog.getByRole("button", { name: "Save" }).click();
  await page.getByText("Every 2 days. Next on").waitFor();
  await page.getByRole("heading", { name: "Templates", exact: true }).scrollIntoViewIfNeeded();
  await picture("settings");
  await page.goto(`${address}/inbox`);
  await page.getByRole("button", { name: "All", exact: true }).click();
  await page.getByText("Repeating work assigned this to you").waitFor();

  // Links read properly from both ends.
  await page.goto(`${address}/p/OM/board?item=OM-3`);
  const link = async (kind, other) => {
    await panel.getByLabel("Kind of link").selectOption(kind);
    await panel.getByLabel("Work to link to").selectOption({ label: other });
    await panel.getByRole("list", { name: kind, exact: true }).getByText(other.slice(5)).waitFor();
  };
  await link("Waits for", "OM-1 Visit the York office");
  await link("Caused by", "OM-1 Visit the York office");
  await link("Duplicates", "OM-2 Visit Hull");
  await link("Relates to", "OM-2 Visit Hull");
  await panel.getByText("said this duplicates OM-2 Visit Hull").waitFor();
  await panel.getByRole("heading", { name: "Links" }).scrollIntoViewIfNeeded();
  await picture("links");
  await panel.getByRole("list", { name: "Caused by" }).getByRole("link").click();
  await panel.getByRole("list", { name: "Caused", exact: true }).getByText("Patch the servers").waitFor();
  await panel.getByRole("button", { name: "Remove link: Holds up Patch the servers" }).click();
  await panel.getByRole("list", { name: "Holds up" }).waitFor({ state: "detached" });
  assert.deepEqual((await get(3)).waits_for, []);

  // It all fits on a phone.
  await page.setViewportSize({ width: 390, height: 820 });
  await page.goto(`${address}/p/OM/settings`);
  await page.getByRole("button", { name: "Edit Patch the servers" }).click();
  await dialog.getByLabel("Every").waitFor();
  await picture("narrow");
  const overflow = await dialog.evaluate((element) => element.scrollWidth - element.clientWidth);
  assert.ok(overflow <= 0, `The dialog is ${overflow} pixels too wide`);
});
