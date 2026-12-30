// Walks through a sprint in a real browser, the way a new team would.
//
// Usage: node tests/browser.mjs <path to project-hub> [folder for screenshots]
// Needs Playwright (npm install -g playwright). Set CHROME to use a particular browser.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT ?? "playwright");
const [program, pictures] = process.argv.slice(2);
const address = "http://127.0.0.1:18080";
const data = await mkdtemp(join(tmpdir(), "project-hub-browser-"));
const server = spawn(program, ["serve", "--data", data, "--listen", "127.0.0.1:18080"], { stdio: ["ignore", "pipe", "inherit"] });
await new Promise((ready) => server.stdout.once("data", ready));

const browser = await chromium.launch({ executablePath: process.env.CHROME });
const page = await browser.newPage({ viewport: { width: 1360, height: 820 } });
page.setDefaultTimeout(5000);
const faults = [];
page.on("pageerror", (error) => faults.push(String(error)));
page.on("console", (message) => {
  // Browsers log every refused request; the first check of who is signed in is one.
  if (message.type() === "error" && !message.text().includes("401")) faults.push(message.text());
});
page.on("request", (request) => {
  if (!request.url().startsWith(address)) faults.push(`asked for ${request.url()}`);
});

const picture = async (name) => pictures && page.screenshot({ path: join(pictures, `${name}.png`) });
const day = (offset) => new Date(Date.now() + offset * 86_400_000).toISOString().slice(0, 10);
const section = (name) => page.locator(".backlog-section").filter({ has: page.getByRole("heading", { name, exact: true }) });
const column = (name) => page.getByRole("list", { name, exact: true });

try {
  // Set up the first account.
  await page.goto(address);
  await page.getByLabel("Your name").fill("Ada Lovelace");
  await page.getByLabel("Email address").fill("ada@example.com");
  await page.getByLabel("Password").fill("correct horse battery");
  await page.getByRole("button", { name: "Create account" }).click();

  // Create a project and check the key is suggested.
  await page.getByRole("button", { name: "Create a project" }).click();
  await page.getByLabel("Name").fill("Office Move");
  assert.equal(await page.getByLabel("Key").inputValue(), "OM");
  await page.getByRole("button", { name: "Create project" }).click();

  // Fill the backlog.
  const add = async (list, title, type) => {
    const form = section(list).locator(".quick-add");
    if (type) await form.getByRole("combobox").selectOption(type);
    await form.getByRole("textbox").fill(title);
    await form.getByRole("textbox").press("Enter");
    await section(list).getByText(title, { exact: true }).waitFor();
  };
  await add("Epics and features", "New server room", "epic");
  for (const title of ["Survey the room", "Install firewall in rack", "Run network cables", "Label the patch panel"]) await add("Backlog", title);
  await add("Backlog", "Door access panel fails", "bug");

  // Plan a sprint by dragging.
  await page.getByRole("button", { name: "New sprint" }).click();
  await page.getByLabel("Goal").fill("Server room ready for equipment");
  await page.getByLabel("Starts").fill(day(0));
  await page.getByLabel("Ends").fill(day(11));
  await page.getByRole("button", { name: "Create sprint" }).click();
  const sprint = section("Sprint 1");
  for (const title of ["Survey the room", "Install firewall in rack", "Run network cables"]) {
    await section("Backlog").getByText(title).dragTo(sprint.locator(".rows"));
    await sprint.getByText(title).waitFor();
  }
  // Dropping on the top half of the first row puts a card above it.
  await sprint.getByText("Run network cables").dragTo(sprint.locator("[data-item]").first(), { targetPosition: { x: 200, y: 4 } });
  await page.waitForFunction(() => document.querySelector(".backlog-section .title")?.textContent === "Run network cables");

  // An epic can't be dragged into a sprint.
  await section("Epics and features").getByText("New server room").dragTo(sprint.locator(".rows"));
  assert.equal(await sprint.getByText("New server room").count(), 0);

  // Fill in the details of one item.
  await sprint.getByText("Install firewall in rack").click();
  const panel = page.locator(".panel");
  const saved = () => page.waitForResponse((response) => response.request().method() === "PATCH" && response.ok());
  const choose = (label, option) => Promise.all([saved(), panel.getByRole("combobox", { name: label, exact: true }).selectOption({ label: option })]);
  const type = (label, text) =>
    Promise.all([saved(), panel.getByLabel(label, { exact: true }).fill(text).then(() => panel.getByLabel(label, { exact: true }).blur())]);
  await choose("Assignee", "Ada Lovelace");
  await choose("Priority", "High");
  await choose("Parent", "OM-1 New server room");
  await type("Points", "3");
  await type("Hours", "2");
  await type("Description", "Mount it in U12.\nCheck the airflow first.");
  await panel.getByLabel("New comment").fill("The rack arrives on Tuesday.");
  await panel.getByRole("button", { name: "Comment", exact: true }).click();
  await panel.locator(".comment").getByText("The rack arrives on Tuesday.").waitFor();
  await panel.locator("input[type=file]").setInputFiles({ name: "rack plan.txt", mimeType: "text/plain", buffer: Buffer.from("U12") });
  await panel.getByRole("link", { name: "rack plan.txt" }).waitFor();
  await panel.getByText("set the points to 3").waitFor();
  await picture("work-item");
  await page.keyboard.press("Escape");
  await panel.waitFor({ state: "detached" });

  // Give the others some points, then run the sprint.
  for (const [title, points] of [["Survey the room", "2"], ["Run network cables", "5"]]) {
    await sprint.getByText(title).click();
    await type("Points", points);
    await page.keyboard.press("Escape");
    await panel.waitFor({ state: "detached" });
  }
  await picture("backlog");
  await sprint.getByRole("button", { name: "Start sprint" }).click();
  await sprint.getByRole("button", { name: "Complete sprint" }).waitFor();

  // Move cards across the board.
  await page.getByRole("link", { name: "Board", exact: true }).click();
  await column("Backlog").getByText("Survey the room").dragTo(column("Done"));
  await column("Done").getByText("Survey the room").waitFor();
  await column("Backlog").getByText("Install firewall in rack").dragTo(column("In progress"));
  await column("In progress").getByText("Install firewall in rack").waitFor();
  assert.equal(await page.getByText("Door access panel fails").count(), 0, "the board starts on the running sprint");
  await picture("board");
  await page.getByRole("combobox", { name: "Group by" }).selectOption("epic");
  await page.getByRole("region", { name: "New server room" }).getByText("Install firewall in rack").waitFor();
  await page.getByRole("combobox", { name: "Group by" }).selectOption("");
  await page.getByLabel("Search work items").fill("airflow");
  await page.waitForFunction(() => document.querySelectorAll(".card").length === 1);
  await page.getByRole("button", { name: "Clear" }).click();

  // The burndown shows 10 points less the 2 finished.
  await page.getByRole("link", { name: "Sprints", exact: true }).click();
  await page.getByText("8 points left").waitFor();
  await page.locator(".chart svg").hover({ position: { x: 200, y: 100 } });
  await page.locator(".tooltip").waitFor();
  await picture("sprint");

  // Finish the sprint; the unfinished work returns to the backlog.
  await page.getByRole("button", { name: "Complete sprint" }).click();
  await page.getByText("Move 2 unfinished items to").waitFor();
  await page.getByRole("dialog").getByRole("button", { name: "Complete sprint" }).click();
  await page.getByRole("dialog").waitFor({ state: "detached" });
  await page.getByRole("link", { name: "Backlog", exact: true }).click();
  await section("Backlog").getByText("Run network cables").waitFor();

  // Settings, admin and home.
  await page.getByRole("link", { name: "Settings", exact: true }).click();
  await page.getByPlaceholder("Label name").fill("Hardware");
  await page.getByRole("button", { name: "Add label" }).click();
  await page.getByRole("textbox", { name: "Label name" }).first().waitFor();
  await page.getByPlaceholder("Column name").fill("Review");
  await page.getByRole("button", { name: "Add column" }).click();
  await page.waitForFunction(() => [...document.querySelectorAll("input")].some((input) => input.value === "Review" && !input.name));
  await picture("settings");
  await page.getByRole("link", { name: "Admin", exact: true }).click();
  await page.getByPlaceholder("Skill name").fill("Network Engineer");
  await page.getByRole("button", { name: "Add skill" }).click();
  await page.locator(".settings-list").getByText("Network Engineer").waitFor();
  await page.getByRole("button", { name: "Add person" }).click();
  await page.getByLabel("Name", { exact: true }).fill("Grace Hopper");
  await page.getByLabel("Email address").fill("grace@example.com");
  await page.getByLabel("First password").fill("correct horse battery");
  await page.getByRole("dialog").getByRole("button", { name: "Add person" }).click();
  await page.getByText("grace@example.com").waitFor();
  await picture("admin");
  await page.getByRole("link", { name: "Home", exact: true }).click();
  await page.getByRole("heading", { name: "Recent activity" }).waitFor();
  await picture("home");

  // Dark mode and a phone-sized window.
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto(`${address}/p/OM/board`);
  await page.getByRole("combobox", { name: "Show" }).waitFor();
  await picture("board-dark");
  await page.setViewportSize({ width: 390, height: 780 });
  await picture("phone");

  // Signing out shows the sign-in page.
  await page.getByRole("button", { name: "Sign out" }).click();
  await page.getByRole("heading", { name: "Sign in to Project Hub" }).waitFor();

  assert.deepEqual(faults, []);
  console.log("The browser walkthrough passed.");
} catch (problem) {
  await picture("failure");
  console.error("Browser messages:", faults);
  throw problem;
} finally {
  await browser.close();
  server.kill();
  await rm(data, { recursive: true, force: true });
}
