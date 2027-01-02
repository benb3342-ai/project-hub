// Walks through the roadmap, the risk register and the ROAM board in a real browser.
//
// Usage: node tests/browser/roadmap.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("roadmap", 18145, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  await send("POST", "/projects", { name: "Website", key: "WEB" });
  await send("POST", "/projects", { name: "Leeds Office", key: "LO" });
  const web = await send("GET", "/projects/WEB");
  const leeds = await send("GET", "/projects/LO");
  const done = web.states.find((state) => state.name === "Done").id;
  const add = (project, title, fields) => send("POST", `/projects/${project.id}/items`, { title, ...fields });
  const booking = await add(web, "Online booking", { type: "epic" });
  await add(web, "Choose a time", { type: "story", parent_id: booking.id, state_id: done, start_date: day(-20), due_date: day(10) });
  await add(web, "Pay by card", { type: "story", parent_id: booking.id, due_date: day(70) });
  await add(leeds, "Fit out the second floor", { type: "epic", start_date: day(30), due_date: day(150) });
  await add(leeds, "Move the servers", { type: "epic" });
  const dialog = page.getByRole("dialog");
  const closed = () => dialog.waitFor({ state: "detached" });

  // An initiative with an epic from each project.
  await page.goto(address);
  await page.getByRole("link", { name: "Roadmap", exact: true }).click();
  await page.getByRole("button", { name: "Add initiative" }).click();
  await dialog.getByLabel("Name").fill("Open in Leeds");
  await dialog.getByRole("button", { name: "Add initiative" }).click();
  await closed();
  await page.getByLabel("Initiative for Online booking").selectOption("Open in Leeds");
  await page.getByText("1 of 2 done").waitFor();
  await page.getByLabel("Initiative for Fit out the second floor").selectOption("Open in Leeds");
  const initiative = page.getByRole("region", { name: "Open in Leeds" });
  await initiative.getByText("1 of 3 done").waitFor();
  assert.equal(await initiative.getByRole("listitem").count(), 2);
  await page.getByRole("region", { name: /^Epics in Leeds Office without/ }).getByText("No dates yet").waitFor();
  await picture("roadmap");
  await page.getByRole("button", { name: "Edit Open in Leeds" }).click();
  await dialog.getByLabel("Ends").fill(day(200));
  await dialog.getByRole("button", { name: "Save" }).click();
  await closed();
  await initiative.getByRole("button", { name: "Epics in Open in Leeds" }).click();
  assert.equal(await initiative.getByRole("listitem").count(), 0);

  // The risk register.
  await page.goto(`${address}/p/LO/risks`);
  for (const [title, likely, impact] of [["The switches arrive late", "4", "4"], ["Nobody can work on a Sunday", "2", "2"]]) {
    await page.getByRole("button", { name: "Add risk" }).click();
    await dialog.getByLabel("What might go wrong").fill(title);
    await dialog.getByLabel("How likely").selectOption(likely);
    await dialog.getByLabel("How much it would hurt").selectOption(impact);
    await dialog.getByLabel("Owner").selectOption("Ada Lovelace");
    await dialog.getByRole("button", { name: "Add risk" }).click();
    await closed();
  }
  await page.getByRole("button", { name: "1 likely with major impact" }).click();
  assert.equal(await page.getByRole("row").filter({ hasText: "Sunday" }).count(), 0);
  await page.getByRole("button", { name: "1 likely with major impact" }).click();
  await page.getByRole("link", { name: "The switches arrive late" }).click();
  await dialog.getByLabel("Response").selectOption("reduce");
  await dialog.getByLabel("Plan").fill("Order them in January, and borrow two if they are late");
  await dialog.getByLabel("Look at it again on").fill(day(14));
  await dialog.getByLabel("Link work to this risk").selectOption({ label: "LO-2 Move the servers" });
  await dialog.getByRole("link", { name: "LO-2" }).waitFor();
  await picture("risk");
  await dialog.getByRole("button", { name: "Save" }).click();
  await closed();
  await page.getByRole("cell", { name: "Reduce" }).waitFor();
  await picture("risks");
  await page.goto(`${address}/p/LO/board?item=LO-2`);
  await page.getByRole("complementary").getByRole("link", { name: "The switches arrive late" }).waitFor();

  // The same risks on a ROAM board, for teams that plan together.
  await send("PATCH", `/projects/${leeds.id}`, { is_safe_on: true });
  await send("POST", `/projects/${leeds.id}/intervals`, { name: "PI 1", start_date: day(3), sprint_count: 3, sprint_weeks: 2 });
  await page.goto(`${address}/p/LO/planning/risks`);
  await page.getByLabel("Bring in a risk from the register").selectOption({ label: "The switches arrive late" });
  const column = (name) => page.getByRole("list", { name, exact: true });
  await column("To discuss").getByText("The switches arrive late").waitFor();
  await page.getByLabel("New risk").fill("No room to test in");
  await page.getByRole("button", { name: "Add risk" }).click();
  await column("To discuss").getByText("No room to test in").waitFor();
  await column("To discuss").getByText("The switches arrive late").dragTo(column("Mitigated"));
  await column("Mitigated").getByText("The switches arrive late").waitFor();
  await page.getByLabel("Where No room to test in stands").selectOption("Resolved");
  await column("Resolved").getByText("No room to test in").waitFor();
  await picture("roam");
  const risks = await send("GET", `/projects/${leeds.id}/risks`);
  assert.deepEqual(risks.map((risk) => [risk.title, risk.status, risk.roam]), [
    ["The switches arrive late", "open", "mitigated"],
    ["Nobody can work on a Sunday", "open", null],
    ["No room to test in", "closed", "resolved"],
  ]);

  await page.setViewportSize({ width: 390, height: 780 });
  const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  assert.ok(await fits(), "The ROAM board is too wide for a phone");
  await page.goto(`${address}/p/LO/risks`);
  await page.getByRole("link", { name: "The switches arrive late" }).waitFor();
  assert.ok(await fits(), "The risks are too wide for a phone");
  await picture("risks-phone");
  await page.goto(`${address}/roadmap`);
  await initiative.waitFor();
  assert.ok(await fits(), "The roadmap is too wide for a phone");
  await picture("roadmap-phone");
});
