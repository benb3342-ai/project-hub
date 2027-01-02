// Walks through sign-ins, access tokens and the audit log in a real browser.
//
// Usage: node tests/browser/access.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("access", 18134, async ({ page, address, picture }) => {
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const dialog = page.getByRole("dialog");
  await page.request.post(`${address}/api/projects`, { data: { name: "Leeds Office", key: "LO" } });

  // Sign in somewhere else too, then end that from here.
  const phone = await (await page.context().browser().newContext({ userAgent: "Mozilla/5.0 (iPhone) AppleWebKit/605 Version/18.1 Safari/604.1" })).newPage();
  const signIn = (password) => phone.request.post(`${address}/api/login`, { data: { email: "ada@example.com", password } });
  assert.equal((await signIn("wrong password")).status(), 401);
  assert.ok((await signIn("correct horse battery")).ok());
  await page.getByRole("link", { name: "Ada Lovelace" }).click();
  const places = page.getByRole("list", { name: "Where you're signed in" });
  await places.getByText("Safari on iPhone").waitFor();
  await places.getByText("This one").waitFor();

  // Make a token. It is shown once, and works.
  await press("New access token");
  await dialog.getByLabel("Name").fill("Nightly report");
  await dialog.getByLabel("Your password").fill("correct horse battery");
  await picture("new-token");
  await press("Make the token", dialog);
  const token = await dialog.getByLabel("Access token").inputValue();
  const projects = await fetch(`${address}/api/projects`, { headers: { Authorization: `Bearer ${token}` } });
  assert.equal((await projects.json())[0].key, "LO");
  await picture("token-made");
  await press("Done", dialog);
  await page.getByText("Nightly report").waitFor();
  await picture("sign-ins-and-tokens");
  await press("Sign out Safari on iPhone", places);
  await places.getByText("Safari on iPhone").waitFor({ state: "detached" });
  assert.equal((await phone.request.get(`${address}/api/me`)).status(), 401);

  // The guide shows this server's own address.
  await page.getByRole("link", { name: "How to use them" }).click();
  await page.getByRole("heading", { name: "Using Project Hub from your own scripts" }).waitFor();
  await page.getByText(`curl ${address}/api/projects -H`).waitFor();
  await picture("api-guide");

  // The audit log has all of it.
  await page.getByRole("link", { name: "Admin", exact: true }).click();
  await page.getByRole("link", { name: "Open the audit log" }).click();
  const log = page.getByRole("list", { name: "Audit log" });
  await log.getByText("failed to sign in as ada@example.com").waitFor();
  await log.getByText('made an access token, "Nightly report", that can only read').waitFor();
  await picture("audit-log");
  await page.getByLabel("Show").selectOption("Projects");
  await log.getByText("signed out").first().waitFor({ state: "detached" });
  assert.equal(await log.getByRole("listitem").count(), 1);
});
