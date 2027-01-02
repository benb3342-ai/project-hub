// Walks through planning poker, automatic sprints and the forecast in a real browser.
//
// Usage: node tests/browser/estimating.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("estimating", 18140, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  await send("POST", "/projects", { name: "Leeds Office", key: "LO" });
  const project = await send("GET", "/projects/LO");
  const team = project.teams[0];
  const password = "correct horse battery";
  const ids = [(await send("GET", "/me")).id];
  for (const name of ["Grace Hopper", "Alan Turing"]) {
    const { id } = await send("POST", "/users", { name, email: `${name.split(" ")[0].toLowerCase()}@example.com`, password });
    await send("PUT", `/projects/${project.id}/members/${id}`, { role: "member" });
    ids.push(id);
  }
  await send("PATCH", `/teams/${team.id}`, { member_ids: ids });
  const done = project.states.find((state) => state.category === "done").id;
  const add = (title, rest = {}) => send("POST", `/projects/${project.id}/items`, { title, ...rest });

  // Three sprints that finished 10, 6 and 8 points.
  for (const [index, points] of [10, 6, 8].entries()) {
    const start = -44 + index * 14;
    const { id } = await send("POST", `/projects/${project.id}/sprints`, { name: `Sprint ${index + 1}`, start_date: day(start), end_date: day(start + 13) });
    await add(`Finished in sprint ${index + 1}`, { sprint_id: id, points });
    await send("POST", `/sprints/${id}/start`);
    const all = await send("GET", `/projects/${project.id}/items`);
    await send("PATCH", `/items/${all.find((item) => item.sprint_id === id).id}`, { state_id: done });
    await send("POST", `/sprints/${id}/complete`, { move_to: null });
  }

  // Sprints that run themselves: the next one follows the last, so it is already under way.
  await page.goto(`${address}/p/LO/sprints`);
  await page.getByRole("button", { name: "Automatic sprints: off" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Start and finish sprints automatically").check();
  await dialog.getByLabel("Each new sprint lasts").selectOption({ label: "2 weeks" });
  await picture("automatic-sprints");
  await dialog.getByRole("button", { name: "Save" }).click();
  await page.getByRole("button", { name: "Automatic sprints: every 2 weeks" }).waitFor();
  await page.getByRole("heading", { name: "Sprint 4" }).waitFor();
  const { sprints } = await send("GET", "/projects/LO");
  assert.deepEqual(sprints.map((sprint) => `${sprint.name} ${sprint.status}`).slice(3), ["Sprint 4 active", "Sprint 5 planned"]);
  assert.equal(sprints[4].start_date, day(12));

  // Estimate together.
  const epic = await add("New server room", { type: "epic" });
  await add("Order the racks", { sprint_id: sprints[3].id, points: 5, parent_id: epic.id });
  await add("Fit the racks", { parent_id: epic.id });
  await add("Connect the racks", { parent_id: epic.id });
  const browser = page.context().browser();
  const others = [];
  for (const name of ["grace", "alan"]) {
    const other = await (await browser.newContext({ locale: "en-GB" })).newPage();
    other.setDefaultTimeout(5000);
    await other.request.post(`${address}/api/login`, { data: { email: `${name}@example.com`, password } });
    await other.goto(`${address}/p/LO/sprints/poker`);
    others.push(other);
  }
  const [grace, alan] = others;
  await page.reload();
  await page.getByRole("link", { name: "Planning poker" }).click();
  await page.getByRole("button", { name: /^Start with LO-/ }).click();
  await grace.getByText("Fit the racks").first().waitFor();
  await grace.getByRole("group", { name: "Your card" }).getByRole("button", { name: "8", exact: true }).click();
  const cards = page.getByRole("list", { name: "Everyone's cards" });
  await cards.getByRole("listitem").filter({ hasText: "Grace Hopper" }).getByText("has chosen").waitFor();
  await cards.getByRole("listitem").filter({ hasText: "Alan Turing" }).getByText("is thinking").waitFor();
  assert.ok(!(await cards.textContent()).includes("8"), "a card should stay secret");
  await page.getByRole("group", { name: "Your card" }).getByRole("button", { name: "5", exact: true }).click();
  await page.locator('.poker-hand [aria-pressed="true"]').waitFor();
  await picture("planning-poker-secret");
  await alan.getByRole("group", { name: "Your card" }).getByRole("button", { name: "Not sure" }).click();
  await cards.getByText("is thinking").waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Show the cards" }).click();
  await grace.getByText("Ada Lovelace said 5 and Grace Hopper said 8. Ask them why").waitFor();
  await picture("planning-poker-shown");
  await grace.getByRole("button", { name: "Estimate it again" }).click();
  await page.getByText("is thinking").first().waitFor();
  await page.getByRole("group", { name: "Your card" }).getByRole("button", { name: "8", exact: true }).click();
  await page.getByRole("button", { name: "Show the cards" }).click();
  await page.getByText("Everyone who chose said 8.").waitFor();
  await page.getByRole("button", { name: "Agree on 8" }).click();
  await grace.locator(".poker-item", { hasText: "Connect the racks" }).waitFor();
  const all = await send("GET", `/projects/${project.id}/items`);
  assert.equal(all.find((item) => item.title === "Fit the racks").points, 8);

  // The forecast: 8 points a sprint on average. 5 are in this sprint, then 8, then about 6 for the one with no points.
  for (const title of ["Move the phones", "Label the cables", "Paint the walls"]) await add(title, { points: 5 });
  await page.reload();
  await page.getByRole("link", { name: "Forecast" }).click();
  const lands = (sprint, title) => page.getByRole("region", { name: sprint, exact: true }).getByText(title).waitFor();
  await lands("Sprint 4", "Order the racks");
  await lands("Sprint 5", "Fit the racks");
  await lands("Sprint 6", "Connect the racks");
  await lands("Sprint 7", "Move the phones");
  await page.getByText("1 item has no points").waitFor();
  await page.getByRole("row", { name: /New server room 3 Sprint 6 by .* Sprint 7 by/ }).waitFor();
  await picture("forecast");
  await page.getByLabel("Points finished in a sprint").fill("30");
  await lands("Sprint 5", "Paint the walls");
  await page.getByRole("button", { name: "Use the average, 8" }).click();
  await lands("Sprint 7", "Move the phones");
});
