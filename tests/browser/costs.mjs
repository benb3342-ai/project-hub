// Walks through an estimate with more than hours in it, in a real browser: other costs, contingency, margin and a range.
//
// Usage: node tests/browser/costs.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("costs", 18107, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const dialog = page.getByRole("dialog");
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const closed = () => dialog.waitFor({ state: "detached" });
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  await send("POST", "/skills", { name: "Network Engineer", hourly_rate: 5000 });
  const { id } = await send("POST", `/projects/${project.id}/estimates`, { name: "New server room" });
  await page.goto(`${address}/p/OM/estimates/${id}`);

  // A task with a range: 8 to 20 hours, and 12 likely.
  await press("Add task");
  await dialog.getByRole("textbox", { name: "Task" }).fill("Install firewalls");
  await dialog.getByLabel("Quantity").fill("4");
  await dialog.getByLabel("Hours each").fill("3");
  await dialog.getByLabel("Best case").fill("4");
  await dialog.getByLabel("Worst case").fill("5");
  await dialog.getByRole("combobox", { name: "Skill" }).selectOption({ label: "Network Engineer" });
  await press("Add task", dialog);
  await dialog.getByText("The likely hours must be between").waitFor();
  await dialog.getByLabel("Best case").fill("2");
  await press("Add task", dialog);
  await closed();
  await page.getByText("2 to 5", { exact: true }).waitFor();

  const addCost = async (fields) => {
    await press("Add other cost");
    await dialog.getByLabel("Kind").selectOption({ label: fields.Kind });
    for (const [label, value] of Object.entries(fields)) if (label !== "Kind") await dialog.getByRole(/Cost|Quantity/.test(label) ? "spinbutton" : "textbox", { name: label }).fill(value);
    await press("Add cost", dialog);
    await closed();
  };
  await addCost({ Kind: "Materials", "What it is": "Firewall", "Cost of each": "333.33", Quantity: "1", "Basis (optional)": "Supplier's quote, 4 January" });
  await addCost({ Kind: "Travel", "What it is": "Mileage to site", "Cost of each": "0.45", Quantity: "148.16", "Unit (optional)": "miles" });
  await press("Contingency and margin");
  await dialog.getByLabel("Contingency (%)").fill("10");
  await dialog.getByLabel("Margin (%)").fill("15");
  await press("Save", dialog);
  await closed();
  // £600 of work and £400 of other things, plus £100, plus 15% of £1,100.
  const sums = page.getByRole("region", { name: "How it adds up" });
  await sums.getByText("£1,265.00").waitFor();
  assert.match(await sums.innerText(), /Contingency, 10%\s+£100\.00\s+Margin, 15%\s+£165\.00/);
  // £400 or £1,000 of work instead.
  await page.getByText("£1,012.00 to £1,771.00").waitFor();
  await picture("estimate-costs");

  // The document hides the margin inside the prices until someone asks for it. They still add up.
  await page.getByRole("link", { name: "Print or PDF" }).click();
  const paper = page.getByRole("article", { name: "Estimate document" });
  await paper.getByText("£1,265.00").first().waitFor();
  const pounds = async (row) => Number((await paper.getByRole("row", { name: row }).locator("td").last().innerText()).replace(/[£,]/g, ""));
  assert.doesNotMatch(await paper.innerText(), /margin|contingency|worst|£1,000|£50\.00/i);
  const shares = (await pounds(/^Install firewalls/)) + (await pounds(/^Firewall/)) + (await pounds(/^Mileage/));
  assert.equal(Math.round(shares * 100), 126500);
  await picture("document-without-margin");
  await page.getByLabel("Contingency and margin").check();
  await page.getByLabel("Best and worst cases").check();
  await paper.getByText("Margin, 15%").waitFor();
  await paper.getByText("£1,012.00 to £1,771.00").waitFor();
  await picture("document-with-margin");

  await page.setViewportSize({ width: 390, height: 780 });
  await page.getByRole("link", { name: "Back to the estimate" }).click();
  await sums.waitFor();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "The estimate is too wide for a phone");

  // Change a cost, then delete it.
  await page.setViewportSize({ width: 1360, height: 820 });
  await press("Edit Firewall");
  await dialog.getByLabel("Quantity").fill("2");
  await press("Save", dialog);
  await closed();
  await page.getByText("£666.66").waitFor();
  await press("Edit Firewall");
  await press("Delete cost", dialog);
  await dialog.last().getByRole("button", { name: "Delete cost" }).click();
  await page.getByText("£666.66").waitFor({ state: "detached" });
});
