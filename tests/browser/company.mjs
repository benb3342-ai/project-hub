// Walks through setting up email and company accounts in a real browser.
//
// Usage: node tests/browser/company.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { createServer } from "node:net";
import { walkthrough } from "./shared.mjs";

/** A small stand-in for a mail server, which keeps what it is sent. */
const emails = [];
const post = createServer((socket) => {
  /** The email so far, while one is arriving. */
  let email = null;
  socket.write("220 stand-in\r\n");
  socket.on("data", (data) => {
    if (email === null) {
      const isEmail = data.toString().startsWith("DATA");
      if (isEmail) email = "";
      socket.write(isEmail ? "354 go on\r\n" : "250 fine\r\n");
      return;
    }
    email += data;
    if (!email.endsWith("\r\n.\r\n")) return;
    emails.push(email);
    email = null;
    socket.write("250 thank you\r\n");
  });
  socket.on("error", () => {});
});
await new Promise((resolve) => post.listen(0, "127.0.0.1", resolve));

await walkthrough("company", 18135, async ({ page, address, picture }) => {
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const section = (name) => page.locator("section", { has: page.getByRole("heading", { name, exact: true }) });
  const openAdmin = () => page.getByRole("link", { name: "Admin", exact: true }).click();

  // Nobody can choose what to get by email until an administrator sets it up.
  await page.getByRole("link", { name: "Ada Lovelace" }).click();
  await page.getByRole("heading", { name: "Change your password" }).waitFor();
  assert.equal(await page.getByRole("heading", { name: "Emails" }).count(), 0);
  await openAdmin();
  const email = section("Email");
  await email.getByLabel("Send emails").check();
  await email.getByLabel("Mail server", { exact: true }).fill("127.0.0.1");
  await email.getByLabel("Port", { exact: true }).fill(String(post.address().port));
  await email.getByLabel("Connection", { exact: false }).selectOption("none");
  await email.getByLabel("Send from").fill("project-hub@example.com");
  assert.equal(await email.getByLabel("Address of Project Hub").inputValue(), address);
  await press("Save email settings", email);
  await press("Send yourself a test", email);
  await email.getByText("Sent to ada@example.com").waitFor();
  assert.match(emails.join(""), /Emails from Project Hub are working/);
  await email.scrollIntoViewIfNeeded();
  await picture("email-settings");

  await page.reload();
  await page.getByRole("link", { name: "Ada Lovelace" }).click();
  const choice = page.getByLabel("What to send to ada@example.com");
  assert.equal(await choice.inputValue(), "mine");
  await choice.selectOption("all");
  await page.reload();
  await choice.waitFor();
  assert.equal(await choice.inputValue(), "all");
  await picture("email-choice");

  // Settings that don't work can't be saved, so nobody is locked out by a mistake.
  await openAdmin();
  const company = section("Company accounts");
  await company.getByLabel("Let people sign in with their company account").check();
  await company.getByLabel("Address of the directory").fill("ldap://127.0.0.1:1");
  await company.getByLabel("Where people are in it").fill("dc=example,dc=com");
  await press("Save company accounts", company);
  await company.getByText("Project Hub couldn't reach the directory.").waitFor();
  await company.scrollIntoViewIfNeeded();
  await picture("company-accounts");
  await page.reload();
  await company.getByLabel("Let people sign in with their company account").waitFor();
  assert.equal(await company.getByLabel("Let people sign in with their company account").isChecked(), false);
});
post.close();
