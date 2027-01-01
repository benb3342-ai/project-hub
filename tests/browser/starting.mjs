// Walks through starting projects from templates, and asking a project for work, in a real browser.
//
// Usage: node tests/browser/starting.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("starting", 18132, async ({ page, address, picture }) => {
  // Start a project from a ready-made template.
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await page.getByRole("button", { name: "+ New project" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Name").fill("Leeds Office");
  await dialog.getByLabel("Start from").selectOption("Installation on site");
  await dialog.getByText("Comes with 13 work items and 3 pages.").waitFor();
  await dialog.getByLabel("The project starts on").fill("2027-03-01");
  await picture("new-project");
  await dialog.getByRole("button", { name: "Create project" }).click();
  await page.locator(".card", { hasText: "Survey the site" }).waitFor();
  await picture("from-a-template");

  // Save it as a template of our own, and start another from that.
  await page.goto(`${address}/p/LO/settings`);
  await page.getByRole("button", { name: "Save as a template" }).click();
  await dialog.getByLabel("Template name").fill("Our usual office");
  await dialog.getByLabel("Keep the work items").check();
  await dialog.getByRole("button", { name: "Save template" }).click();
  await page.getByText("Our usual office is ready.").waitFor();
  await page.getByRole("button", { name: "+ New project" }).click();
  await dialog.getByLabel("Name").fill("York Office");
  await dialog.getByLabel("Start from").selectOption("Our usual office");
  await dialog.getByText("Saved by Ada Lovelace.").waitFor();
  await dialog.getByRole("button", { name: "Create project" }).click();
  await page.locator(".card", { hasText: "Survey the site" }).waitFor();

  // Open a request form to anyone who has its address.
  await page.goto(`${address}/p/LO/requests/form`);
  await page.getByLabel("Who can use the form").selectOption("Anyone with the address");
  await page.getByLabel("Introduction (optional)").fill("We look after the network in the Leeds office.");
  await page.getByRole("button", { name: "Add a question" }).click();
  await page.getByLabel("Question 1", { exact: true }).fill("Which floor?");
  await page.getByLabel("Must be answered").check();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  const form = await page.getByLabel("Send people this address").inputValue();
  await picture("request-form-set-up");

  // Someone without an account uses it.
  const visitor = await (await page.context().browser().newContext({ viewport: { width: 1000, height: 900 }, locale: "en-GB" })).newPage();
  visitor.setDefaultTimeout(5000);
  await visitor.goto(form);
  await visitor.getByText("We look after the network").waitFor();
  await visitor.getByLabel("Your name").fill("Sam Carter");
  await visitor.getByLabel("How to reach you").fill("sam@example.com");
  await visitor.getByLabel("What do you need?").fill("More sockets by the window");
  await visitor.getByLabel("Details (optional)").fill("Four would do.\nThe desks arrive in June.");
  await visitor.getByLabel("Which floor?").fill("Second");
  await visitor.getByLabel("Needed by").fill("2027-06-01");
  if (process.argv[3]) await visitor.screenshot({ path: `${process.argv[3]}/request-form.png` });
  await visitor.getByRole("button", { name: "Send request" }).click();
  await visitor.getByText("Waiting for someone to look at it").waitFor();

  // It waits in the queue, until someone accepts it.
  await page.goto(address);
  await page.getByText("1 request is waiting for an answer in Leeds Office.").waitFor();
  await page.getByRole("link", { name: "1 request" }).click();
  await page.getByText("1 request waiting").waitFor();
  await picture("request-queue");
  await page.getByRole("button", { name: "Accept More sockets" }).click();
  await dialog.getByLabel("Add it as").first().selectOption("Task");
  await dialog.getByLabel("Column").selectOption("Under way");
  await dialog.getByRole("button", { name: "Accept" }).click();
  await page.getByText("Nothing is waiting").waitFor();
  await page.getByRole("link", { name: "LO-14" }).click();
  await page.getByText("Asked for by Sam Carter").waitFor();
  await visitor.reload();
  await visitor.getByText("Being worked on").waitFor();

  // Another is declined, with a reason.
  await visitor.goto(form);
  await visitor.getByLabel("Your name").fill("Sam Carter");
  await visitor.getByLabel("How to reach you").fill("sam@example.com");
  await visitor.getByLabel("What do you need?").fill("A swimming pool");
  await visitor.getByLabel("Which floor?").fill("Roof");
  await visitor.getByRole("button", { name: "Send request" }).click();
  await visitor.getByText("Waiting for someone").waitFor();
  await page.goto(`${address}/p/LO/requests`);
  await page.getByRole("button", { name: "Decline A swimming pool" }).click();
  await dialog.getByLabel("Why (optional)").fill("The roof isn't strong enough.");
  await dialog.getByRole("button", { name: "Decline" }).click();
  await page.getByText("declined it, saying “The roof isn't strong enough.”").waitFor();
  await visitor.reload();
  await visitor.getByText("The roof isn't strong enough.").waitFor();
  assert.equal(await visitor.locator(".standing").textContent(), "Declined");

  // Closing the form stops its address working.
  await page.goto(`${address}/p/LO/requests/form`);
  await page.getByLabel("Who can use the form").selectOption("Nobody: the form is closed");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.getByLabel("Send people this address").waitFor({ state: "detached" });
  await visitor.goto(form);
  await visitor.getByText("This form is closed").waitFor();
  await visitor.context().close();
});
