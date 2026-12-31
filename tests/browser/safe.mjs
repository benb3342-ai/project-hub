// Walks through SAFe planning in a real browser: two teams plan an interval, and score what they delivered.
//
// Usage: node tests/browser/safe.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("safe", 18084, async ({ page, address, picture }) => {
  const dialog = page.getByRole("dialog");
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const tab = (name) => page.getByRole("navigation", { name: "Project" }).getByRole("link", { name, exact: true }).click();
  const screen = (name) => page.getByRole("navigation", { name: "Planning" }).getByRole("link", { name, exact: true }).click();
  const closed = () => dialog.waitFor({ state: "detached" });

  await press("Create a project");
  await dialog.getByLabel("Name").fill("Office Move");
  await press("Create project", dialog);
  await closed();
  // Projects that don't use SAFe shouldn't have to know about it.
  await page.getByRole("link", { name: "Timeline", exact: true }).waitFor();
  assert.equal(await page.getByRole("link", { name: "Planning", exact: true }).count(), 0);

  await tab("Settings");
  const teamName = page.getByLabel("Team name");
  await teamName.first().fill("Facilities");
  await teamName.last().fill("Networks");
  await press("Add team");
  await page.getByLabel("Use SAFe planning in this project").click();

  // Score two features. The smaller job wins, though the bigger one is worth more.
  await tab("Planning");
  await screen("Features");
  const addFeature = async (title) => {
    const box = page.getByLabel(/^Add to features/);
    await box.fill(title);
    await box.press("Enter");
    await page.getByRole("link", { name: title }).first().waitFor();
  };
  await addFeature("Move the server room");
  await addFeature("Guest Wi-Fi");
  const score = async (title, scores) => {
    for (const [name, value] of Object.entries(scores)) {
      const box = page.getByLabel(`${name} of ${title}`);
      await box.selectOption(String(value));
      await page.waitForFunction(([element, wanted]) => element.value === wanted && !element.disabled, [await box.elementHandle(), String(value)]);
    }
  };
  await score("Move the server room", { "Business value": 13, "Time criticality": 8, "Risk reduction or opportunity": 5, "Job size": 20 });
  await score("Guest Wi-Fi", { "Business value": 5, "Time criticality": 3, "Risk reduction or opportunity": 1, "Job size": 2 });
  await page.getByText("4.5").waitFor();
  assert.match(await page.locator("tbody tr").first().innerText(), /Guest Wi-Fi/);

  // Create the interval, and find both teams with five sprints each.
  const monday = day((8 - new Date().getUTCDay()) % 7 || 7);
  await screen("Board");
  await press("New Planning Interval");
  await dialog.getByLabel("Starts").fill(monday);
  await press("Create Planning Interval", dialog);
  await closed();
  await page.getByRole("heading", { name: "PI 1 Innovation and Planning" }).waitFor();
  assert.equal(await page.locator(".planning-cell").count(), 10);
  await screen("Features");
  for (const title of ["Guest Wi-Fi", "Move the server room"]) {
    await page.getByLabel(`Planning Interval for ${title}`).selectOption("PI 1");
  }
  await picture("features");

  // Drag each feature to the team and sprint that should finish it.
  await screen("Board");
  const cell = (team, sprint) => page.getByRole("list", { name: `${team}, PI 1 Sprint ${sprint}`, exact: true }).locator("..");
  const note = (title) => page.locator(".note", { hasText: title });
  const place = async (title, team, sprint) => {
    await note(title).dragTo(cell(team, sprint));
    await cell(team, sprint).getByText(title).waitFor();
  };
  await place("Guest Wi-Fi", "Networks", 1);
  await place("Move the server room", "Facilities", 2);

  // The Wi-Fi needs a room that isn't ready until the sprint after, which the board points out.
  await note("Guest Wi-Fi").click();
  const panel = page.locator(".panel");
  await panel.getByLabel("Add work this waits for").selectOption({ label: "OM-1 Move the server room" });
  await panel.locator(".linked").getByText("Move the server room").waitFor();
  await page.keyboard.press("Escape");
  await panel.waitFor({ state: "detached" });
  await page.locator(".standing").getByText("Too late").waitFor();
  assert.equal(await page.locator(".planning-lines .late").count(), 1);
  await place("Guest Wi-Fi", "Networks", 3);
  await page.locator(".standing").getByText("In time").waitFor();

  // More work than the team can manage stands out.
  await cell("Networks", 1).getByRole("button", { name: /points/ }).click();
  await dialog.getByLabel("Capacity in points").fill("8");
  await press("Save", dialog);
  await closed();
  const project = await (await page.request.get(`${address}/api/projects/OM`)).json();
  const networks = project.teams.find((team) => team.name === "Networks");
  const sprintOne = project.sprints.find((sprint) => sprint.team_id === networks.id && sprint.iteration === 1);
  await page.request.post(`${address}/api/projects/${project.id}/items`, {
    data: { title: "Survey the building", points: 13, sprint_id: sprintOne.id },
  });
  await page.request.post(`${address}/api/projects/${project.id}/milestones`, { data: { name: "Lease starts", date: monday } });
  await page.reload();
  await page.getByRole("button", { name: "Networks, PI 1 Sprint 1: 13 of 8 points, over capacity" }).waitFor();
  await page.getByText("Lease starts").waitFor();
  assert.equal(await page.locator(".planning-lines .in-time").count(), 1);
  await picture("planning-board");

  // Agree objectives, then score what was delivered. The uncommitted one only adds to what was delivered.
  await screen("Objectives");
  const section = page.getByRole("region", { name: "Networks" });
  const addObjective = async (text, value, isCommitted) => {
    await press("Add objective", section);
    await dialog.getByLabel("Objective", { exact: true }).fill(text);
    await dialog.getByLabel("Value planned").selectOption(value);
    if (!isCommitted) await dialog.getByLabel("The team commits to this").uncheck();
    await press("Add objective", dialog);
    await closed();
  };
  await addObjective("Guests can get online in every room", "10", true);
  await addObjective("Printers work over Wi-Fi", "4", false);
  const deliver = async (text, value) => {
    await press(`Edit ${text}`);
    await dialog.getByLabel("Value delivered").selectOption(value);
    await press("Save", dialog);
    await closed();
  };
  await deliver("Guests can get online in every room", "7");
  await deliver("Printers work over Wi-Fi", "2");
  await page.locator(".figures").getByText("90%").waitFor();
  await picture("objectives");

  // Choosing a team narrows the backlog to its own sprints and work.
  await tab("Backlog");
  await page.getByRole("heading", { name: "PI 1 Sprint 1 (Facilities)" }).waitFor();
  await page.getByRole("button", { name: "Team", exact: true }).click();
  await page.getByRole("checkbox", { name: "Networks" }).check();
  await page.keyboard.press("Escape");
  await page.getByRole("heading", { name: "PI 1 Sprint 1 (Facilities)" }).waitFor({ state: "detached" });
  await page.getByText("Survey the building").waitFor();
  await picture("team-backlog");
});
