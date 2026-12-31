// Walks through column limits and adding work straight onto the board in a real browser.
//
// Usage: node tests/browser/board.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("board", 18089, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const me = (await send("GET", "/me")).id;
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const get = (number) => send("GET", `/items/by-key/OM-${number}`);
  const column = (name, on = page) => on.getByRole("list", { name, exact: true });
  const heading = (name) => page.locator(".column-names h2").filter({ hasText: name });
  const open = (name, on = page) => on.getByRole("button", { name: `Add work to ${name}`, exact: true }).click();
  const type = async (name, title, on = page) => {
    const box = on.getByLabel(`Title of new work in ${name}`, { exact: true });
    await box.fill(title);
    await box.press("Enter");
  };

  // Add several in a row to an empty board, without reaching for the mouse.
  await page.goto(`${address}/p/OM/board`);
  await page.getByText("This board is empty.").waitFor();
  await open("In progress");
  for (const title of ["Fit out the rack", "Mount the firewall"]) {
    await type("In progress", title);
    await column("In progress").getByText(title).waitFor();
  }
  await page.getByLabel("Type of new work").selectOption("bug");
  await type("In progress", "Badge printer jams");
  await column("In progress").getByText("Badge printer jams").waitFor();
  assert.deepEqual(await column("In progress").locator(".card .title").allTextContents(), ["Fit out the rack", "Mount the firewall", "Badge printer jams"]);
  assert.equal((await get(3)).type, "bug");
  assert.equal(await page.getByText("This board is empty.").count(), 0);

  // Enter with nothing typed adds nothing, and Escape puts the box away.
  await type("In progress", "  ");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Add work to In progress" }).waitFor();
  assert.equal((await send("GET", `/projects/${project.id}/items`)).length, 3);

  // A title that couldn't be saved comes back.
  await open("To do");
  await page.route("**/api/projects/*/items", (route) => (route.request().method() === "POST" ? route.fulfill({ status: 422, json: { error: "Not today." } }) : route.continue()));
  await type("To do", "Order door badges");
  await page.getByText("Not today.").waitFor();
  await page.waitForFunction(() => document.querySelector(".add-work input")?.value === "Order door badges");
  await page.unroute("**/api/projects/*/items");
  await type("To do", "Order door badges");
  await column("To do").getByText("Order door badges").waitFor();
  await page.keyboard.press("Escape");

  // Set a limit in Settings. Epics don't count towards it.
  const doing = project.states.find((state) => state.name === "In progress").id;
  const epic = await send("POST", `/projects/${project.id}/items`, { title: "New server room with raised floor, cooling and backup power", type: "epic", state_id: doing });
  await page.getByRole("link", { name: "Settings", exact: true }).click();
  const limit = page.getByLabel("Limit for In progress");
  const setLimit = async (value) => {
    await limit.fill(value);
    await Promise.all([page.waitForResponse((response) => response.request().method() === "PATCH" && response.ok()), limit.blur()]);
  };
  await limit.fill("-4");
  await limit.blur();
  assert.equal(await limit.inputValue(), "", "a limit that makes no sense is put back");
  await setLimit("3");
  await picture("column-limits");
  await page.getByRole("link", { name: "Board", exact: true }).click();
  await heading("In progress").getByText("Limit 3/3").waitFor();
  assert.equal(await page.locator(".over-limit").count(), 0);

  // One more goes over, which warns but doesn't stop it. Taking it away again clears the warning.
  await column("To do").getByText("Order door badges").dragTo(column("In progress"));
  await heading("In progress").getByText("Over limit 4/3").waitFor();
  assert.equal(await page.locator(".over-limit").count(), 1);
  await page.getByLabel("Search work items").fill("firewall");
  await page.waitForFunction(() => document.querySelectorAll(".card").length === 1);
  await heading("In progress").getByText("Over limit 4/3").waitFor();
  await page.getByRole("button", { name: "Clear" }).click();
  await open("In progress");
  await page.getByLabel("Title of new work in In progress").fill("Label the cables");
  const left = (locator) => locator.evaluate((element) => element.getBoundingClientRect().left);
  assert.equal(await left(heading("Done")), await left(column("Done")), "headings line up with their columns");
  await picture("over-limit");
  await page.keyboard.press("Escape");
  await column("In progress").getByText("Order door badges").dragTo(column("Done"));
  await heading("In progress").getByText("Limit 3/3").waitFor();

  // Work added in a lane belongs to that person or epic.
  await send("PATCH", `/items/${(await get(1)).id}`, { assignee_id: me, parent_id: epic.id });
  await page.reload();
  await page.getByRole("combobox", { name: "Group by" }).selectOption("person");
  const ada = page.getByRole("region", { name: "Ada Lovelace" });
  await open("To do", ada);
  await type("To do", "Test the backup power", ada);
  await column("To do", ada).getByText("Test the backup power").waitFor();
  await page.getByRole("combobox", { name: "Group by" }).selectOption("epic");
  const room = page.getByRole("region", { name: /New server room/ });
  await open("To do", room);
  await type("To do", "Book the electrician", room);
  await column("To do", room).getByText("Book the electrician").waitFor();
  assert.equal((await get(7)).parent_id, epic.id);
  await page.keyboard.press("Escape");
  await page.getByRole("combobox", { name: "Group by" }).selectOption("");

  // With a filter on, new work is set up to match it.
  const choose = async (filter, option) => {
    await page.locator(".filters").getByRole("button", { name: filter }).click();
    await page.getByRole("checkbox", { name: option, exact: true }).check();
    await page.keyboard.press("Escape");
  };
  await choose("Person", "Me");
  await choose("Priority", "High");
  await open("To do");
  await type("To do", "Move the phones");
  await column("To do").getByText("Move the phones").waitFor();
  const phones = await get(8);
  assert.deepEqual([phones.assignee_id, phones.priority], [me, "high"]);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Clear" }).click();

  // When it can't match, the board says where the work went.
  await page.getByLabel("Search work items").fill("firewall");
  await page.waitForFunction(() => document.querySelectorAll(".card").length === 1);
  await open("To do");
  await type("To do", "Water the plants");
  await page.getByText("OM-9 was added, but").waitFor();
  await page.getByRole("status").getByRole("link", { name: "OM-9" }).click();
  await page.locator(".panel").getByText("OM-9").first().waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".panel").waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Clear" }).click();
  assert.equal(await page.getByText("OM-9 was added, but").count(), 0);

  // On a sprint's board, new work joins the sprint, and the box says so.
  const sprint = await send("POST", `/projects/${project.id}/sprints`, { name: "Sprint 1", start_date: day(-3), end_date: day(9) });
  await send("PATCH", `/items/${(await get(2)).id}`, { sprint_id: sprint.id });
  await send("POST", `/sprints/${sprint.id}/start`);
  await page.reload();
  await open("In progress");
  await page.getByText("Goes into Sprint 1").waitFor();
  await type("In progress", "Patch the switches");
  await column("In progress").getByText("Patch the switches").waitFor();
  assert.equal((await get(10)).sprint_id, sprint.id);

  // Clicking elsewhere puts an empty box away.
  await page.getByRole("heading", { name: "Office Move" }).click();
  await page.getByRole("button", { name: "Add work to In progress" }).waitFor();

  // Viewers can see limits, but not add work.
  const { id: vera } = await send("POST", "/users", { name: "Vera Rubin", email: "vera@example.com", password: "correct horse battery" });
  await send("PUT", `/projects/${project.id}/members/${vera}`, { role: "viewer" });
  await send("POST", "/logout");
  await send("POST", "/login", { email: "vera@example.com", password: "correct horse battery" });
  await page.reload();
  await heading("In progress").getByText("Over limit 4/3").waitFor();
  assert.equal(await page.getByRole("button", { name: /Add work/ }).count(), 0);
});
