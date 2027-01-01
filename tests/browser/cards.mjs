// Walks through choosing what cards show, their colours and age, definitions of done, and folding, in a real browser.
//
// Usage: node tests/browser/cards.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("cards", 18096, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const me = (await send("GET", "/me")).id;
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const state = (name) => project.states.find((option) => option.name === name).id;
  const label = (await send("POST", `/projects/${project.id}/labels`, { name: "Network", colour: "#3a7bd5" })).id;
  await send("POST", `/projects/${project.id}/fields`, { name: "Site", kind: "text", options: [] });
  const site = (await send("GET", "/projects/OM")).fields[0].id;
  const add = (title, column, more = {}) => send("POST", `/projects/${project.id}/items`, { title, state_id: state(column), ...more });
  const epic = await add("New server room", "In progress", { type: "epic" });
  const rack = await add("Fit out the rack", "In progress", { assignee_id: me, points: 3, parent_id: epic.id, due_date: day(5) });
  const firewall = await add("Mount and configure the firewall in the top half of the rack", "To do", {
    assignee_id: me,
    priority: "urgent",
    label_ids: [label],
    field_values: { [site]: "Leeds" },
  });
  await send("PUT", `/items/${firewall.id}/waits-for/${rack.id}`);
  await add("Order door badges", "To do", { due_date: day(-2) });
  await add("Move the phones", "To do", { priority: "urgent", assignee_id: me });
  await add("Book the electrician", "To do");
  await add("Measure the room", "Done", { due_date: day(-9), priority: "urgent" });

  const column = (name, on = page) => on.getByRole("list", { name, exact: true });
  const card = (title) => page.locator(".card", { hasText: title });
  const edge = (title) => card(title).evaluate((element) => [element.classList.contains("coloured"), getComputedStyle(element).borderLeftColor]);
  const concerns = (title) => card(title).locator(".concerns > span").allTextContents();

  // Cards that need attention say why, and take the colour of the first reason. Finished ones never do.
  await page.goto(`${address}/p/OM/board`);
  await card("firewall").waitFor();
  assert.deepEqual(await concerns("firewall"), ["Blocked", "Urgent"]);
  assert.deepEqual(await concerns("door badges"), ["Overdue"]);
  assert.deepEqual(await concerns("phones"), ["Urgent"]);
  for (const plain of ["electrician", "Measure", "Fit out"]) assert.equal((await edge(plain))[0], false, plain);
  const colours = new Set(await Promise.all(["firewall", "door badges", "phones"].map(async (title) => (await edge(title))[1])));
  assert.equal(colours.size, 3, "each reason has its own colour");

  // Finishing the work it waits for unblocks it.
  await card("Fit out").dragTo(column("Done"));
  await page.waitForFunction(() => ![...document.querySelectorAll(".concerns")].some((line) => line.textContent.includes("Blocked")));
  await card("Fit out").dragTo(column("In progress"));
  await card("firewall").getByText("Blocked").waitFor();

  // Choose colours, and write a definition of done, in Settings.
  await page.getByRole("link", { name: "Settings", exact: true }).click();
  const saved = (action) => Promise.all([page.waitForResponse((response) => response.request().method() === "PATCH" && response.ok()), action()]);
  await saved(() => page.getByRole("combobox", { name: "Urgent", exact: true }).selectOption("No colour"));
  await saved(() => page.getByRole("combobox", { name: "Blocked", exact: true }).selectOption("Pink"));
  const line = page.locator(".settings-list li").filter({ has: page.getByLabel("Limit for In progress") });
  await line.getByText("Definition of done").click();
  const definition = page.getByLabel("Definition of done for In progress");
  await definition.fill("Tested by someone else\n\n Cables labelled ");
  await saved(() => definition.blur());
  await line.getByText("Definition of done (2)").waitFor();
  await picture("settings");
  await page.getByRole("link", { name: "Board", exact: true }).click();
  await card("firewall").waitFor();
  assert.deepEqual(await concerns("firewall"), ["Blocked"]);
  assert.equal((await edge("phones"))[0], false);
  assert.ok(!colours.has((await edge("firewall"))[1]), "the new colour is used");

  // The heading, the work item and dragging a card all remind people of it.
  await page.getByRole("button", { name: "Done when" }).click();
  await page.locator(".popover-panel").getByText("Cables labelled").waitFor();
  await picture("definition-of-done");
  await page.keyboard.press("Escape");
  await card("Fit out").click();
  await page.locator(".panel .definition").getByText("Before this leaves In progress").waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".panel").waitFor({ state: "detached" });
  const reminder = page.locator(".leaving");
  const hold = async (title) => {
    await card(title).hover();
    await page.mouse.down();
    const box = await column("Done").boundingBox();
    await page.mouse.move(box.x + 60, box.y + 120, { steps: 4 });
  };
  await hold("Fit out");
  await reminder.getByText("Before OM-2 leaves In progress").waitFor();
  await picture("reminder");
  await page.mouse.up();
  await reminder.waitFor({ state: "detached" });
  await column("Done").getByText("Fit out").waitFor();
  await card("Fit out").dragTo(column("In progress"));
  await column("In progress").getByText("Fit out").waitFor();
  await hold("electrician");
  assert.equal(await reminder.count(), 0, "To do asks for nothing");
  await page.mouse.up();
  await column("Done").getByText("electrician").waitFor();

  // Choose what cards show. It is still chosen after a reload.
  const choose = async (...names) => {
    await page.getByRole("button", { name: "Cards" }).click();
    for (const name of names) await page.locator(".popover-panel").getByRole("checkbox", { name, exact: true }).click();
    await page.keyboard.press("Escape");
  };
  assert.equal(await page.locator(".facts").count(), 0);
  const height = async () => (await card("firewall").boundingBox()).height;
  await choose("Number", "Assignee", "Site", "Parent");
  await page.reload();
  await card("firewall").getByText("Site: Leeds").waitFor();
  await card("Fit out").getByText("Parent: New server room").waitFor();
  assert.equal(await page.locator(".card .key, .card .avatar").count(), 0);
  const roomy = await height();
  await choose("Compact");
  assert.ok((await height()) < roomy * 0.75, "compact cards are shorter");
  await card("firewall").getByRole("img", { name: "Network" }).waitFor();
  await page.getByRole("button", { name: "Cards" }).click();
  await page.getByRole("button", { name: "Back to normal" }).click();
  await page.keyboard.press("Escape");
  await card("firewall").getByText("OM-3").waitFor();
  assert.equal(await page.locator(".facts, .compact").count(), 0);

  // Fold columns away. They stay lined up, still take cards, and are still folded after a reload.
  const left = async (locator) => Math.round((await locator.boundingBox()).x);
  await page.getByRole("button", { name: "Fold Backlog" }).click();
  await page.getByRole("button", { name: "Fold Done" }).click();
  await page.reload();
  await page.getByRole("button", { name: "Unfold Done" }).waitFor();
  assert.equal((await column("Done").boundingBox()).width, 44);
  assert.equal(await column("Done").locator(".card").count(), 0);
  assert.equal(await left(page.getByRole("heading", { name: /^To do/ })), await left(column("To do")), "headings line up with their columns");
  await card("phones").dragTo(column("Done"));
  await page.getByRole("button", { name: "Unfold Done" }).getByText("3").waitFor();
  assert.equal((await send("GET", "/items/by-key/OM-5")).state_id, state("Done"));

  // Fold rows away, one at a time or all together.
  await page.getByRole("combobox", { name: "Group by" }).selectOption("person");
  const ada = page.getByRole("region", { name: "Ada Lovelace" });
  await ada.getByRole("button", { name: /Ada Lovelace/ }).click();
  assert.equal(await ada.locator(".card").count(), 0);
  await card("door badges").waitFor();
  await choose("Compact");
  await picture("folded");
  await page.getByRole("button", { name: "Fold all rows" }).click();
  assert.equal(await page.locator(".card").count(), 0);
  await page.getByRole("button", { name: "Unfold all rows" }).click();
  await ada.locator(".card", { hasText: "firewall" }).waitFor();
  await choose("Compact");
  await page.getByRole("combobox", { name: "Group by" }).selectOption("");
  await page.getByRole("button", { name: "Unfold Done" }).click();
  await column("Done").getByText("phones").waitFor();
  await column("Backlog").click();
  await page.getByRole("button", { name: "Fold Backlog" }).waitFor();

  // Cards show how long they've been in their column, and start again when they move.
  await card("door badges").getByText("0 days").waitFor();
  await page.clock.setFixedTime(new Date(Date.now() + 86_400_000));
  await page.reload();
  await card("door badges").getByText("1 day", { exact: true }).waitFor();
  await page.clock.setFixedTime(new Date(Date.now() + 6 * 86_400_000));
  await page.reload();
  await card("door badges").getByText("6 days").waitFor();
  assert.equal(await card("phones").locator(".age").count(), 0, "finished work doesn't age");
  await picture("cards");

  // Viewers can choose how their own board looks, but get no drag reminders or settings.
  const { id: vera } = await send("POST", "/users", { name: "Vera Rubin", email: "vera@example.com", password: "correct horse battery" });
  await send("PUT", `/projects/${project.id}/members/${vera}`, { role: "viewer" });
  await send("POST", "/logout");
  await send("POST", "/login", { email: "vera@example.com", password: "correct horse battery" });
  await page.reload();
  await page.getByRole("button", { name: "Done when" }).waitFor();
  await choose("Compact");
  await page.locator(".card.compact").first().waitFor();
});
