// Walks through the sprint report and the velocity chart in a real browser.
//
// Usage: node tests/browser/reports.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("reports", 18103, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const state = (category) => project.states.find((option) => option.category === category).id;
  const sprint = async (name, offset) =>
    (await send("POST", `/projects/${project.id}/sprints`, { name, start_date: day(offset), end_date: day(offset + 13) })).id;
  const add = (title, points, sprint_id, more = {}) => send("POST", `/projects/${project.id}/items`, { title, points, sprint_id, ...more });

  await page.goto(`${address}/p/OM/sprints/velocity`);
  await page.getByText("The velocity chart appears once a sprint is completed.").waitFor();

  // Three earlier sprints: 8 of 13 points, then 12 of 12, then 10 of 15.
  for (const [index, [finished, left]] of [[8, 5], [12, 0], [10, 5]].entries()) {
    const id = await sprint(`Sprint ${index + 1}`, 14 * (index - 4));
    const work = await add(`Work for sprint ${index + 1}`, finished, id);
    if (left) await add(`More for sprint ${index + 1}`, left, id);
    await send("POST", `/sprints/${id}/start`);
    await send("PATCH", `/items/${work.id}`, { state_id: state("done") });
    await send("POST", `/sprints/${id}/complete`, {});
  }

  // A sprint being planned says how much the team usually finishes.
  const fourth = await sprint("Sprint 4", -2);
  const rack = await add("Fit out the rack", 5, fourth);
  const cables = await add("Run network cables", 8, fourth);
  const labels = await add("Label the patch panel", 2, fourth);
  const phones = await add("Move the phones", 3, fourth);
  await page.goto(`${address}/p/OM/sprints`);
  await page.getByText("This sprint holds 18 points. On average, the last 3 sprints finished 10 points.").waitFor();
  await picture("planning-hint");

  // Run it, with some surprises.
  await page.getByRole("button", { name: "Start sprint" }).click();
  await page.getByRole("heading", { name: "Sprint report" }).waitFor();
  await send("PATCH", `/items/${rack.id}`, { state_id: state("done") });
  await send("PATCH", `/items/${cables.id}`, { points: 13 });
  await send("PATCH", `/items/${labels.id}`, { state_id: state("cancelled") });
  await send("PATCH", `/items/${phones.id}`, { sprint_id: null });
  await add("Replace the broken switch", 3, fourth, { type: "bug", state_id: state("done") });
  await page.reload();
  const total = async (name) => (await page.locator(".totals > div").filter({ has: page.getByText(name, { exact: true }) }).locator("dd").allInnerTexts()).join(", ");
  await page.getByRole("list", { name: "Still to finish" }).getByText("Run network cables").waitFor();
  assert.equal(await total("Planned at the start"), "4 items, 18 points");

  await page.getByRole("button", { name: "Complete sprint" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Complete sprint" }).click();
  await page.getByRole("dialog").waitFor({ state: "detached" });
  const list = (name) => page.getByRole("list", { name, exact: true });
  await list("Carried over").getByText("13 points (was 8)").waitFor();
  assert.equal(await list("Finished").getByRole("listitem").count(), 2);
  await list("Finished").getByRole("listitem").filter({ hasText: "broken switch" }).getByText("Added late").waitFor();
  await list("Cancelled").getByText("Label the patch panel").waitFor();
  await list("Taken out").getByText("Move the phones").waitFor();
  assert.equal(await total("Added late"), "1 item, 3 points");
  assert.equal(await total("Finished"), "2 items, 8 points");
  assert.equal(await total("Carried over"), "1 item, 13 points");
  await page.getByRole("heading", { name: "Sprint report" }).evaluate((heading) => heading.scrollIntoView());
  await picture("sprint-report");

  // The velocity chart now ends with this sprint. The average is of 12, 10 and 8.
  await page.getByRole("link", { name: "Velocity" }).click();
  await page.getByText("10 points a sprint").waitFor();
  assert.equal(await page.locator(".chart path.finished").count(), 4);
  await page.locator(".chart .band").last().hover();
  await page.locator(".tooltip").getByText("Planned: 18 points").waitFor();
  await picture("velocity");
  await page.getByText("Show the figures").click();
  assert.match(await page.locator("tbody tr").first().innerText(), /Sprint 4.*18\s+8/s);
  await page.emulateMedia({ colorScheme: "dark" });
  await picture("velocity-dark");
});
