// Starts Project Hub with empty data, opens it in a real browser, and tidies up afterwards.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT ?? "playwright");

/** A day in the form 2027-01-31, counted from today. */
export const day = (offset) => new Date(Date.now() + offset * 86_400_000).toISOString().slice(0, 10);

/**
 * Runs a walkthrough. `steps` is given the page, its address, a function that saves a picture, and the data folder.
 * It fails if the browser reports an error, or asks any other computer for anything.
 */
export async function walkthrough(name, port, steps) {
  const [program, pictures] = process.argv.slice(2);
  const address = `http://127.0.0.1:${port}`;
  const data = await mkdtemp(join(tmpdir(), "project-hub-browser-"));
  const server = spawn(program, ["serve", "--data", data, "--listen", `127.0.0.1:${port}`], { stdio: ["ignore", "pipe", "inherit"] });
  await new Promise((ready) => server.stdout.once("data", ready));

  const browser = await chromium.launch({ executablePath: process.env.CHROME });
  const page = await browser.newPage({ viewport: { width: 1360, height: 820 }, locale: "en-GB" });
  page.setDefaultTimeout(5000);
  const faults = [];
  page.on("pageerror", (error) => faults.push(String(error)));
  page.on("console", (message) => {
    // Browsers log every refused request, such as the first check of who is signed in, or a form with a mistake in it.
    if (message.type() === "error" && !/status of (401|409|422)/.test(message.text())) faults.push(message.text());
  });
  page.on("request", (request) => {
    if (!request.url().startsWith(address)) faults.push(`asked for ${request.url()}`);
  });
  waitForSaves(page);
  const picture = async (title) => pictures && page.screenshot({ path: join(pictures, `${title}.png`) });

  try {
    await page.goto(address);
    await page.getByLabel("Your name").fill("Ada Lovelace");
    await page.getByLabel("Email address").fill("ada@example.com");
    await page.getByLabel("Password").fill("correct horse battery");
    await page.getByRole("button", { name: "Create account" }).click();
    await steps({ page, address, picture, data });
    assert.deepEqual(faults, []);
    console.log(`The ${name} walkthrough passed.`);
  } catch (problem) {
    await picture(`failure-${name}`);
    console.error("Browser messages:", faults);
    throw problem;
  } finally {
    await browser.close();
    server.kill();
    await rm(data, { recursive: true, force: true });
  }
}

/**
 * The page shows many changes before the server has saved them. This makes the requests that a walkthrough
 * sends for itself wait for the page's own, so that they always see what was saved.
 */
function waitForSaves(page) {
  const saving = new Set();
  page.on("request", (request) => request.method() !== "GET" && saving.add(request));
  page.on("requestfinished", (request) => saving.delete(request));
  page.on("requestfailed", (request) => saving.delete(request));
  const fetch = page.request.fetch.bind(page.request);
  page.request.fetch = async (...request) => {
    const latest = Date.now() + 5000;
    while (saving.size > 0 && Date.now() < latest) await new Promise((done) => setTimeout(done, 10));
    return fetch(...request);
  };
}
