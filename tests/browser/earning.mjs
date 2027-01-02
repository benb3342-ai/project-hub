// Walks through rates that change, the timer, approving time and earned value in a real browser.
//
// Usage: node tests/browser/earning.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

const PASSWORD = "correct horse battery";

await walkthrough("earning", 18143, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  await send("POST", "/projects", { name: "Leeds Office", key: "LO" });
  const project = await send("GET", "/projects/LO");
  await send("PATCH", `/projects/${project.id}`, { working_hours: [7.5, 7.5, 7.5, 7.5, 7.5, 7.5, 7.5] });
  const grace = await send("POST", "/users", { name: "Grace Hopper", email: "grace@example.com", password: PASSWORD });
  await send("PUT", `/projects/${project.id}/members/${grace.id}`, { role: "member" });

  // A skill with a rate for overtime, and a rise to come.
  await page.goto(`${address}/admin`);
  await page.getByRole("button", { name: "Add skill" }).click();
  let dialog = page.getByRole("dialog");
  await dialog.getByLabel("Skill name").fill("Network Engineer");
  await dialog.getByLabel("Hourly rate").fill("50");
  await dialog.getByLabel("Overtime, an hour").fill("75");
  await dialog.getByRole("button", { name: "Add skill" }).click();
  await page.getByText("£50.00 an hour, £75.00 an hour of overtime").waitFor();
  await page.getByRole("button", { name: "Edit Network Engineer" }).click();
  const rates = page.getByRole("region", { name: "Rates by date" });
  await rates.getByLabel("New rates from").fill(day(60));
  await rates.getByLabel("Hourly rate").fill("55");
  await rates.getByRole("button", { name: "Add new rates" }).click();
  await rates.getByText("£55.00 an hour").waitFor();
  await picture("rates-by-date");
  await page.keyboard.press("Escape");
  await page.getByText("changing soon").waitFor();

  // Ada approves Grace's time.
  await page.getByRole("listitem").filter({ hasText: "grace@example.com" }).getByRole("button", { name: "Edit" }).click();
  dialog = page.getByRole("dialog");
  await dialog.getByLabel("Who approves their time").selectOption("Ada Lovelace");
  await dialog.getByRole("button", { name: "Save" }).click();
  await dialog.waitFor({ state: "detached" });

  // An approved estimate, whose work is under way.
  const skill = (await send("GET", "/skills"))[0].id;
  const estimate = (await send("POST", `/projects/${project.id}/estimates`, { name: "Server room" })).id;
  for (const [task, hours] of [["Survey the room", 15], ["Fit the racks", 30], ["Connect the switches", 20], ["Write the handover", 10]]) {
    await send("POST", `/estimates/${estimate}/lines`, { task, quantity: 1, hours_each: hours, skill_id: skill });
  }
  await send("POST", `/estimates/${estimate}/approve`);
  await send("POST", `/estimates/${estimate}/create-items`);
  const items = (await send("GET", `/estimates/${estimate}`)).lines.map((line) => line.item_id);
  const state = (category) => project.states.find((option) => option.category === category).id;
  for (const [index, start, due] of [[0, -20, -14], [1, -13, -3], [2, -2, 6], [3, 7, 12]]) {
    await send("PATCH", `/items/${items[index]}`, { start_date: day(start), due_date: day(due) });
  }
  await send("PATCH", `/items/${items[0]}`, { state_id: state("done") });
  await send("PATCH", `/items/${items[1]}`, { state_id: state("in_progress") });
  for (const [index, on, hours] of [[0, -18, 8], [0, -16, 8], [1, -11, 8], [1, -8, 8], [1, -5, 8]]) {
    await send("POST", `/items/${items[index]}/time`, { day: day(on), hours, note: "" });
  }

  // Time some work, from starting the clock to recording it.
  const racks = (await send("GET", `/projects/${project.id}/items`)).find((item) => item.id === items[1]);
  await page.goto(`${address}/p/LO/board?item=${racks.key}`);
  await page.getByRole("button", { name: "Start timer" }).click();
  const timer = page.getByRole("region", { name: "Timer" });
  await timer.getByRole("link", { name: racks.key }).waitFor();
  await picture("timer");
  await page.goto(`${address}/time`);
  await timer.getByRole("button", { name: "Stop" }).click();
  dialog = page.getByRole("dialog");
  await dialog.getByLabel("Hours").fill("1.5");
  await dialog.getByLabel("Overtime").check();
  await dialog.getByRole("button", { name: "Record time" }).click();
  await timer.waitFor({ state: "detached" });
  await page.getByRole("cell", { name: "1.5" }).first().waitFor();

  // How the estimate is going, against its plan.
  await page.goto(`${address}/p/LO/estimates/${estimate}/budget`);
  await page.getByRole("link", { name: "Earned value" }).click();
  await page.getByRole("heading", { name: "Earned value for Server room" }).waitFor();
  const figure = (name) => page.getByRole("row").filter({ hasText: new RegExp(`\\b${name}\\b`) }).getByRole("cell").nth(1).innerText();
  assert.equal(await figure("BAC"), "£3,750.00");
  // 40 hours at £50, and 1.5 of overtime at £75.
  assert.equal(await figure("AC"), "£2,112.50");
  const earned = await figure("EV");
  await picture("earned-value");
  await page.getByLabel("Count unfinished work by").selectOption("finished");
  await page.getByRole("row").filter({ hasText: /\bEV\b/ }).getByText("£750.00").first().waitFor();
  assert.notEqual(earned, "£750.00");

  // Grace fills in a week and sends it. Ada sends it back once, and then approves it.
  const other = await page.context().browser().newContext({ locale: "en-GB", viewport: { width: 1360, height: 820 } });
  const hers = await other.newPage();
  hers.setDefaultTimeout(5000);
  await hers.goto(address);
  await hers.getByLabel("Email address").fill("grace@example.com");
  await hers.getByLabel("Password").fill(PASSWORD);
  await hers.getByRole("button", { name: "Sign in" }).click();
  await hers.getByRole("link", { name: "Time", exact: true }).click();
  await hers.getByText("Ada Lovelace approves your time").waitFor();
  await hers.getByLabel("Add work to the timesheet").fill("racks");
  await hers.getByRole("listitem").getByRole("button", { name: /Fit the racks/ }).click();
  const box = hers.getByLabel(new RegExp(`^${racks.key}, Mon`));
  await box.fill("7:30");
  await box.press("Tab");
  await hers.getByLabel("Total for the week").getByText("7.5").waitFor();
  await hers.getByRole("button", { name: "Send for approval" }).click();
  await hers.getByText("waiting for Ada Lovelace").waitFor();
  assert.equal(await box.isDisabled(), true);

  await page.goto(`${address}/time/approval`);
  await page.getByRole("button", { name: /^Grace Hopper, / }).click();
  dialog = page.getByRole("dialog");
  await dialog.getByText("Fit the racks").waitFor();
  await picture("approve-time");
  await dialog.getByRole("button", { name: "Send back" }).click();
  await dialog.getByLabel("What needs to change").fill("Tuesday is missing");
  await dialog.getByRole("button", { name: "Send back" }).click();
  await dialog.waitFor({ state: "detached" });
  await hers.reload();
  await hers.getByText("sent this week back: Tuesday is missing").waitFor();
  await hers.getByRole("button", { name: "Send it again" }).click();
  await hers.getByText("waiting for Ada Lovelace").waitFor();
  await page.reload();
  await page.getByRole("list", { name: "Waiting for approval" }).getByRole("button").click();
  await page.getByRole("dialog").getByRole("button", { name: "Approve" }).click();
  await page.getByText("Approved by Ada Lovelace").waitFor();
  await hers.reload();
  await hers.getByText("approved this week").waitFor();
  await other.close();

  await page.setViewportSize({ width: 390, height: 780 });
  const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  assert.ok(await fits(), "Approving time is too wide for a phone");
  await page.goto(`${address}/p/LO/estimates/${estimate}/budget`);
  await page.getByRole("link", { name: "Earned value" }).click();
  await page.getByRole("heading", { name: /^Earned value for/ }).waitFor();
  assert.ok(await fits(), "Earned value is too wide for a phone");
  await picture("earned-value-phone");
});
