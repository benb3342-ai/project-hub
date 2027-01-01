// Walks through a project's own types of work and its own fields in a real browser.
//
// Usage: node tests/browser/customise.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("customise", 18099, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const me = (await send("GET", "/me")).id;
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const get = (number) => send("GET", `/items/by-key/OM-${number}`);
  /** Waits until something the server says is as it should be. */
  const until = async (ask, wanted) => {
    let found;
    for (let tries = 0; tries < 60; tries++) {
      found = await ask();
      if (JSON.stringify(found) === JSON.stringify(wanted)) return;
      await page.waitForTimeout(50);
    }
    assert.deepEqual(found, wanted);
  };

  // Types of work: pick an icon and colour, name it and choose its level.
  await page.goto(`${address}/p/OM/settings`);
  const types = page.locator("section", { has: page.getByRole("heading", { name: "Types of work" }) });
  const addType = async (name, icon, colour, level) => {
    await types.getByRole("button", { name: "Icon for the new type" }).click();
    await page.getByRole("button", { name: icon, exact: true }).click();
    await page.getByRole("button", { name: colour, exact: true }).click();
    await page.keyboard.press("Escape");
    await page.getByLabel("New type name").fill(name);
    await page.getByLabel("Level of the new type").selectOption(level);
    await page.getByRole("button", { name: "Add type" }).click();
    await types.getByRole("button", { name: `Icon for ${name}` }).waitFor();
  };
  await addType("Risk", "Warning", "red", "Like a story");
  await addType("Change", "Arrows both ways", "purple", "Like a story");
  await addType("Site visit", "Map pin", "teal", "Small, like a task");

  // Fields of every kind.
  const fields = page.locator("section", { has: page.getByRole("heading", { name: "Your own fields" }) });
  const addField = async (name, kind, choices) => {
    await page.getByLabel("New field name").fill(name);
    await page.getByLabel("What the new field holds").selectOption(kind);
    if (choices) await page.getByRole("textbox", { name: /^Choices/ }).fill(choices);
    await page.getByRole("button", { name: "Add field" }).click();
    await fields.getByRole("button", { name: `Move ${name} up` }).waitFor();
  };
  await addField("Customer", "Text");
  await addField("Site", "List of choices", "Leeds\nYork\n\nHull");
  await addField("Asset number", "Number");
  await addField("Survey date", "Date");
  await addField("Signed off", "Tick box");
  await addField("Likelihood", "List of choices", "Low\nMedium\nHigh");
  await fields.getByRole("listitem").filter({ has: page.getByRole("button", { name: "Move Likelihood up" }) }).getByRole("button", { name: "On all work" }).click();
  await page.getByRole("group", { name: "Show Likelihood on" }).getByRole("checkbox", { name: "Risk" }).click();
  await fields.getByRole("button", { name: "On Risk" }).waitFor();
  await page.keyboard.press("Escape");
  await fields.getByRole("button", { name: "3 choices" }).first().click();
  await page.getByLabel("New choices for Site").fill("Bath");
  await page.getByRole("button", { name: "Add choices" }).click();
  await fields.getByRole("button", { name: "4 choices" }).waitFor();
  await picture("choices");
  await page.keyboard.press("Escape");
  await types.scrollIntoViewIfNeeded();
  await picture("settings");
  await page.setViewportSize({ width: 420, height: 820 });
  await types.getByRole("button", { name: "Icon for Site visit" }).click();
  await picture("settings-narrow");
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 1360, height: 820 });
  const project = await send("GET", "/projects/OM");
  const field = (name) => String(project.fields.find((other) => other.name === name).id);
  const option = (name, choice) => project.fields.find((other) => other.name === name).options.find((other) => other.name === choice).id;

  // Adding one on the board, and filling in its fields.
  await page.goto(`${address}/p/OM/board`);
  await page.getByRole("button", { name: "Add work to To do" }).click();
  await page.getByLabel("Type of new work").selectOption("Risk");
  await page.getByLabel("Title of new work in To do").fill("Lift can't take the racks");
  await page.keyboard.press("Enter");
  await page.locator(".card").getByRole("img", { name: "Risk" }).waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".card").click();
  const panel = page.getByRole("complementary", { name: /OM-1/ });
  const property = (name) => panel.locator(".property", { has: page.locator(`span:text-is("${name}")`) }).locator("input, select");
  await property("Customer").fill("Acme Ltd");
  await property("Asset number").fill("-12.5");
  await property("Survey date").fill(day(4));
  await property("Signed off").click();
  await property("Site").selectOption("York");
  await property("Likelihood").selectOption("High");
  const filled = {
    [field("Customer")]: "Acme Ltd",
    [field("Site")]: option("Site", "York"),
    [field("Asset number")]: -12.5,
    [field("Survey date")]: day(4),
    [field("Signed off")]: 1,
    [field("Likelihood")]: option("Likelihood", "High"),
  };
  await until(async () => (await get(1)).field_values, filled);
  await panel.getByText("set the Site to York").waitFor();
  await picture("work-item");

  // Likelihood is for risks, but still shows on other work that has something in it.
  await property("Type").selectOption("Bug");
  await panel.getByText("changed the type from Risk to bug").waitFor();
  await property("Likelihood").selectOption("None");
  await property("Likelihood").waitFor({ state: "detached" });
  await property("Type").selectOption("Change");
  await until(async () => (await get(1)).work_type_id, project.types.find((type) => type.name === "Change").id);

  // The table: a column for each field, edited in place and sorted.
  const risk = project.types.find((type) => type.name === "Risk").id;
  const visit = project.types.find((type) => type.name === "Site visit").id;
  const add = (title, more) => send("POST", `/projects/${project.id}/items`, { title, ...more });
  const [customer, site, asset] = ["Customer", "Site", "Asset number"].map(field);
  await add("Measure the lift", { work_type_id: visit, assignee_id: me, field_values: { [customer]: "Acme Ltd", [site]: option("Site", "Leeds"), [asset]: 40 } });
  await add("Cable run is too long", { work_type_id: risk, field_values: { [customer]: "Brightside", [asset]: 7 } });
  await add("Order door badges", { type: "task" });
  await page.goto(`${address}/p/OM/table`);
  await page.getByRole("button", { name: "Columns" }).click();
  for (const name of ["Customer", "Site", "Asset number", "Signed off"]) await page.getByLabel(name, { exact: true }).check();
  await page.keyboard.press("Escape");
  const cell = (number, column) => page.getByRole("button", { name: `${column} of OM-${number}:` });
  const change = async (number, column, value) => {
    await cell(number, column).click();
    const control = page.getByLabel("New value");
    if (await control.evaluate((element) => element.tagName === "SELECT")) await control.selectOption(value);
    else {
      await control.fill(value);
      await page.keyboard.press("Enter");
    }
  };
  await change(4, "Customer", "Brightside");
  await change(4, "Asset number", "-3");
  await change(4, "Site", "Bath");
  await change(4, "Signed off", "Yes");
  await change(4, "Type", "Site visit");
  const bath = (await send("GET", "/projects/OM")).fields[1].options[3].id;
  await until(async () => (await get(4)).field_values, {
    [customer]: "Brightside",
    [site]: bath,
    [asset]: -3,
    [field("Signed off")]: 1,
  });
  await until(async () => (await get(4)).work_type_id, visit);
  const order = (...numbers) => until(() => page.locator("tbody .key").allInnerTexts(), numbers.map((number) => `OM-${number}`));
  await page.getByRole("columnheader", { name: "Asset number" }).getByRole("button").click();
  await order(1, 4, 3, 2);
  await picture("table");

  // Filtering by a field and by a type, and saving it as a view. New work on the board matches the filters.
  const filter = async (name, ...values) => {
    await page.getByRole("button", { name: "More filters" }).click();
    await page.locator(".filters .menu").getByRole("button", { name, exact: true }).click();
    for (const value of values) await page.getByRole("group", { name, exact: true }).getByLabel(value, { exact: true }).check();
    await page.keyboard.press("Escape");
  };
  await filter("Customer", "Brightside");
  await order(4, 3);
  await page.locator(".filters").getByRole("button", { name: "Type" }).click();
  await page.getByRole("group", { name: "Type", exact: true }).getByLabel("Risk", { exact: true }).check();
  await page.keyboard.press("Escape");
  await order(3);
  await page.getByRole("button", { name: "Views" }).click();
  await page.getByRole("button", { name: "Save as a new view" }).click();
  await page.getByLabel("Name").fill("Brightside risks");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.getByRole("button", { name: "View: Brightside risks" }).waitFor();
  await page.getByRole("link", { name: "Board", exact: true }).click();
  await page.getByRole("button", { name: "Add work to To do" }).click();
  await page.getByLabel("Title of new work in To do").fill("Key holder on leave");
  await page.keyboard.press("Enter");
  await page.locator(".card", { hasText: "Key holder on leave" }).waitFor();
  const made = await get(5);
  assert.deepEqual([made.work_type_id, made.field_values], [risk, { [customer]: "Brightside" }]);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await page.locator(".card", { hasText: "Measure the lift" }).waitFor();
  await picture("board");

  // Changing several at once.
  await page.getByRole("link", { name: "Table" }).click();
  await page.getByLabel("Tick OM-3").check();
  await page.getByLabel("Tick OM-5").check();
  await page.getByRole("button", { name: "Change them" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.locator("select[name=type]").selectOption("Change");
  await dialog.locator(`select[name="field:${site}"]`).selectOption("Hull");
  await dialog.locator(`select[name="field:${customer}"]`).selectOption("Change it to");
  await dialog.getByLabel("New Customer").fill("Brightside Group");
  await picture("change-several");
  await dialog.getByRole("button", { name: "Change 2" }).click();
  await dialog.waitFor({ state: "detached" });
  for (const number of [3, 5]) {
    const { field_values, work_type_id } = await get(number);
    assert.deepEqual([field_values[customer], field_values[site]], ["Brightside Group", option("Site", "Hull")]);
    assert.notEqual(work_type_id, risk);
  }

  // Search, home and the inbox know the project's own types and what is in its fields.
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Search every project" }).fill("brightside");
  await page.getByRole("option").getByRole("img", { name: "Site visit" }).waitFor();
  await page.getByRole("option").getByText("Customer: Brightside").first().waitFor();
  await page.keyboard.press("Escape");
  await page.goto(address);
  await page.locator(".row").getByRole("img", { name: "Site visit" }).waitFor();

  // Importing matches a column to a field by its name.
  await page.goto(`${address}/p/OM/table`);
  await page.getByRole("button", { name: "Import" }).click();
  const text = "Title,Type,Customer,Site\nCheck the loading bay,site visit,Acme Ltd,Leeds Office\n";
  await page.getByLabel("CSV file").setInputFiles({ name: "work.csv", mimeType: "text/csv", buffer: Buffer.from(text) });
  await page.getByLabel("Site Leeds Office becomes").selectOption("Leeds");
  await page.getByLabel("What will be added").getByRole("img", { name: "Site visit" }).waitFor();
  await page.getByRole("button", { name: "Import 1 work item" }).click();
  await page.getByText("Imported 1 work item").waitFor();
  const imported = await get(6);
  assert.deepEqual([imported.work_type_id, imported.field_values], [visit, { [customer]: "Acme Ltd", [site]: option("Site", "Leeds") }]);
  await page.getByRole("button", { name: "Done" }).click();

  // Deleting a field takes it off the table, and out of the saved view and the filters in use.
  await page.getByRole("button", { name: "Views" }).click();
  await page.getByRole("button", { name: "Brightside risks", exact: true }).click();
  await page.getByRole("link", { name: "Settings" }).click();
  const row = (list, button) => list.getByRole("listitem").filter({ has: page.getByRole("button", { name: button }) });
  await row(fields, "Move Customer up").getByRole("button", { name: "Delete" }).click();
  await page.getByRole("dialog").getByText("filled in on 6 work items").waitFor();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await row(fields, "Move Customer up").waitFor({ state: "detached" });
  await row(types, "Icon for Site visit").getByRole("button", { name: "Delete" }).click();
  await page.getByText("The 3 work items with it become tasks.").waitFor();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await row(types, "Icon for Site visit").waitFor({ state: "detached" });
  await page.getByRole("link", { name: "Table" }).click();
  await page.getByRole("button", { name: "View: Brightside risks" }).waitFor();
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await page.getByRole("columnheader", { name: "Site" }).waitFor();
  assert.equal(await page.getByRole("columnheader", { name: "Customer" }).count(), 0);
  assert.equal((await get(2)).type, "task");
});
