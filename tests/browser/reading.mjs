// Walks through the contents list of a wiki page, live lists of work, and what changed between versions, in a real browser.
//
// Usage: node tests/browser/reading.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("reading", 18129, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const dialog = page.getByRole("dialog");
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const closed = () => page.waitForFunction(() => !document.querySelector("dialog"));
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const doing = project.states.find((state) => state.category === "in_progress");
  const add = (title, fields) => send("POST", `/projects/${project.id}/items`, { title, type: "task", ...fields });
  const order = await add("Order the racks", { due_date: day(-3) });
  await add("Book the lift", { due_date: day(2) });
  await send("PATCH", `/items/${(await add("Label cables")).id}`, { state_id: doing.id });
  await send("POST", `/projects/${project.id}/views`, { name: "Cable work", is_shared: true, filters: { text: "cables", rules: [] } });

  // A long page gets a contents list. Headings that say the same still get a link each.
  const filler = "This is a paragraph about the move.\n\n".repeat(12);
  const body = `# Before\n\n${filler}## Costs\n\n${filler}# After\n\n${filler}## Costs\n\nDone by **May**.\n\nCall the landlord.\n`;
  const { id } = await send("POST", `/projects/${project.id}/pages`, { title: "Plan", body });
  await page.goto(`${address}/p/OM/wiki/${id}`);
  await page.getByText("Contents", { exact: true }).click();
  const contents = page.getByRole("list", { name: "Contents" });
  assert.deepEqual(await contents.getByRole("link").evaluateAll((links) => links.map((link) => link.getAttribute("href"))), [
    "#section-before", "#section-costs", "#section-after", "#section-costs-2",
  ]);
  await contents.getByRole("link", { name: "After" }).click();
  const top = (name) => page.evaluate((name) => document.getElementById(name).getBoundingClientRect().top, name);
  assert.ok(Math.abs(await top("section-after")) < 100);
  await page.reload();
  await page.getByRole("heading", { name: "After" }).waitFor();
  assert.ok((await top("section-after")) < 800, "the address should go to the heading once the page has loaded");
  // On a wide screen it is open, beside the page, and stays in view.
  await page.setViewportSize({ width: 1600, height: 820 });
  await page.reload();
  await page.getByRole("heading", { name: "After" }).waitFor();
  const box = await contents.boundingBox();
  assert.ok(box.x > 1250 && box.y >= 0 && box.y < 200, JSON.stringify(box));
  await picture("page-contents");
  await page.setViewportSize({ width: 1360, height: 820 });

  // What changed: a reworded line, one that went and one that is new.
  const next = body.replace("**May**", "**June**").replace("Call the landlord.\n", "Hire a van for the day.\n");
  await send("PATCH", `/pages/${id}`, { title: "Move plan", body: next, parent_id: null, version: 1 });
  await page.reload();
  await page.getByText("Versions (2)").click();
  await press("What changed in version 2");
  const changes = dialog.getByRole("region", { name: "Changes" });
  await changes.waitFor();
  assert.deepEqual(await changes.locator("del").allTextContents(), ["May", "Call the landlord."]);
  assert.deepEqual(await changes.locator("ins").allTextContents(), ["June", "Hire a van for the day."]);
  await changes.getByText(/… \d+ lines the same/).waitFor();
  await dialog.getByText("The title was").waitFor();
  await picture("page-changes");
  await dialog.getByLabel("To").selectOption({ index: 1 });
  await dialog.getByText("The words on the page are the same in both.").waitFor();
  await press("Close", dialog);
  await closed();

  // Add lists of work from the editor's toolbar.
  const second = await send("POST", `/projects/${project.id}/pages`, { title: "Status", body: "How it is going." });
  await page.goto(`${address}/p/OM/wiki/${second.id}`);
  const addList = async (choose) => {
    await press("List of work");
    await choose();
    await press("Add list", dialog);
    await closed();
    await page.keyboard.press("Control+End");
  };
  await press("Edit");
  const text = page.getByLabel("Page text");
  await text.click();
  await page.keyboard.press("Control+End");
  await addList(async () => {});
  await addList(async () => {
    await dialog.getByLabel("Show").selectOption({ label: "Work that matches…" });
    await dialog.getByLabel("Status").selectOption({ label: doing.name });
    await picture("add-work-list");
  });
  await addList(() => dialog.getByLabel("Show").selectOption({ label: "Cable work" }));
  assert.equal(
    (await text.inputValue()).trim(),
    `How it is going.\n\n\`\`\`work\nList: Overdue\n\`\`\`\n\n\`\`\`work\nStatus: ${doing.name}\n\`\`\`\n\n\`\`\`work\nView: Cable work\n\`\`\``,
  );
  await page.getByRole("region", { name: "Preview" }).getByText("Order the racks").first().waitFor();
  await picture("work-list-editor");
  await press("Save page");
  const lists = page.locator("article .work-list");
  await lists.nth(0).getByText("Order the racks").waitFor();
  await lists.nth(1).getByText("Label cables").waitFor();
  await lists.nth(2).getByText("Label cables").waitFor();
  await page.waitForFunction(() => document.querySelectorAll("article .work-list")[2].querySelectorAll("li").length === 1);
  await picture("work-lists");

  // It keeps up with the work, and opens it.
  await lists.nth(0).getByRole("link", { name: /Order the racks/ }).click();
  await page.waitForURL(new RegExp(`item=${order.key}`));
  await send("PATCH", `/items/${order.id}`, { due_date: day(5) });
  await page.goto(`${address}/p/OM/wiki/${second.id}`);
  await lists.nth(0).getByText("There is nothing here at the moment.").waitFor();

  // Written by hand: several choices, leaving out, a list with a filter, and mistakes.
  const block = (...lines) => `\`\`\`work\n${lines.join("\n")}\n\`\`\`\n`;
  const others = project.states.filter((state) => state.id !== doing.id).slice(0, 2).map((state) => state.name);
  await send("PATCH", `/pages/${second.id}`, {
    title: "Status",
    parent_id: null,
    version: 2,
    body: [block(`status: ${others.join(", ")}`), block(`Status: not ${doing.name}`, "Person: unassigned"), block("List: Due in the next 7 days", "Priority: Urgent"), block("Status: Nearly"), block("Colour: Red")].join("\n"),
  });
  await page.reload();
  await lists.nth(4).getByText('This list of work has a line that isn\'t understood: "Colour: Red".').waitFor();
  await lists.nth(3).getByText(/^Status can't be "Nearly" in this project\. It can be: /).waitFor();
  assert.deepEqual(await Promise.all([0, 1, 2].map((index) => lists.nth(index).getByRole("listitem").count())), [2, 2, 0]);
  await lists.nth(1).getByRole("link", { name: "Open in the table" }).click();
  await page.waitForURL(/\/table$/);
  await page.getByText("Book the lift").waitFor();
  assert.equal(await page.getByText("Label cables").count(), 0);

  // It all fits on a phone.
  await page.setViewportSize({ width: 390, height: 800 });
  for (const path of [id, second.id]) {
    await page.goto(`${address}/p/OM/wiki/${path}`);
    await page.locator("article .prose").waitFor();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "the page should not scroll sideways");
  }
});
