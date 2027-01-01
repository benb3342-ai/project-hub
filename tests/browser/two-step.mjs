// Walks through signing in with a code from a phone app, in a real browser.
//
// Usage: node tests/browser/two-step.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHmac } from "node:crypto";
import { walkthrough } from "./shared.mjs";

/** What the app on a phone would show. */
function codeFor(secret, offset = 0) {
  const bits = [...secret].map((letter) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(letter).toString(2).padStart(5, "0")).join("");
  const key = Buffer.from(bits.match(/.{8}/g).map((byte) => parseInt(byte, 2)));
  const step = Buffer.alloc(8);
  step.writeBigInt64BE(BigInt(Math.floor(Date.now() / 30_000) + offset));
  const hash = createHmac("sha1", key).update(step).digest();
  const start = hash[19] & 15;
  return String((hash.readUInt32BE(start) & 0x7fffffff) % 1_000_000).padStart(6, "0");
}

await walkthrough("two-step", 18130, async ({ page, address, picture, data }) => {
  const dialog = page.getByRole("dialog");
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const password = "correct horse battery";
  const signOut = async () => {
    await press("Sign out");
    await page.getByRole("heading", { name: "Sign in to Project Hub" }).waitFor();
  };
  const signIn = async () => {
    await page.getByLabel("Email address").fill("ada@example.com");
    await page.getByLabel("Password").fill(password);
    await press("Sign in");
  };
  const home = () => page.getByRole("heading", { name: "Home" }).waitFor();
  await home();

  await page.goto(`${address}/account`);
  await press("Turn on");
  await dialog.getByLabel("Your password").fill(password);
  await press("Next", dialog);
  const scan = dialog.getByAltText("Code to scan with your phone");
  await scan.waitFor();
  assert.ok((await scan.evaluate((image) => image.decode().then(() => image.naturalWidth))) > 100);
  await dialog.getByText("Can't scan it?").click();
  const secret = (await dialog.locator("code").innerText()).replaceAll(" ", "");
  await picture("two-step-setup");
  await dialog.getByLabel("Code from the app").fill(codeFor(secret, -1));
  await press("Turn on", dialog);
  await dialog.getByText("Keep these recovery codes").waitFor();
  const codes = await dialog.getByRole("listitem").allInnerTexts();
  assert.equal(codes.length, 10);
  await picture("recovery-codes");
  await press("I have kept them", dialog);
  await page.getByText("On. Signing in takes your password and a code").waitFor();

  await signOut();
  await signIn();
  await page.locator("input[name=code]").fill("123");
  await press("Sign in");
  await page.getByText("That code isn't right.").waitFor();
  await picture("type-your-code");
  await page.locator("input[name=code]").fill(codeFor(secret));
  await press("Sign in");
  await press("Sign out");
  await signIn();
  await page.locator("input[name=code]").fill(codes[3]);
  await press("Sign in");
  await signOut();

  // Someone who runs the server can let themselves back in.
  execFileSync(process.argv[2], ["two-step-off", "ada@example.com", "--data", data]);
  await signIn();
  await page.getByRole("button", { name: "Sign out" }).waitFor();
});
