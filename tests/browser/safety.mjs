// Walks through printing an estimate, backups and the bin, in a real browser.
//
// Usage: node tests/browser/safety.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { walkthrough } from "./shared.mjs";

await walkthrough("safety", 18093, async ({ page, address, picture }) => {
  const send = async (method, path, data, session = page.request) => {
    const response = await session.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  for (const [name, role] of [["Mel", "member"], ["Vic", "viewer"]]) {
    const { id } = await send("POST", "/users", { name, email: `${name.toLowerCase()}@example.com`, password: "correct horse battery" });
    await send("PUT", `/projects/${project.id}/members/${id}`, { role });
  }

  // An estimate long enough to need a second page.
  const network = await send("POST", "/skills", { name: "Network Engineer", hourly_rate: 5550 });
  const electrician = await send("POST", "/skills", { name: "Electrician", day_rate: 42000 });
  const estimate = await send("POST", `/projects/${project.id}/estimates`, {
    name: "New server room",
    assumptions: "The room is empty and has power.\nWork is done on weekdays.",
  });
  const line = (fields) => send("POST", `/estimates/${estimate.id}/lines`, { quantity: 1, ...fields });
  await line({ phase: "Network", task: "Install a firewall into a rack", basis: "Two hours on the last three sites", quantity: 2, hours_each: 2, skill_id: network.id });
  for (let number = 1; number <= 24; number++) await line({ phase: "Network", task: `Connect cabinet ${number}`, hours_each: 1, skill_id: network.id });
  await line({ phase: "Power", task: "Fit sockets", hours_each: 7.4, skill_id: electrician.id });
  await page.goto(`${address}/p/OM/estimates/${estimate.id}`);
  await page.getByRole("link", { name: "Print or PDF" }).click();
  const paper = page.getByRole("article", { name: "Estimate document" });
  await paper.getByText("Draft, not yet approved").waitFor();
  await page.getByLabel("Prepared for (optional)").fill("Northern Foods");
  // 28 hours at £55.50, and one average day at £420.
  await paper.getByText("£1,974.00").first().waitFor();
  await paper.getByText("£55.50 an hour").first().waitFor();
  assert.equal(await page.title(), "New server room estimate");
  await picture("estimate-document");

  // Printing leaves out everything but the document.
  await page.evaluate(() => (window.print = () => console.log("printing")));
  const printing = page.waitForEvent("console", (message) => message.text() === "printing");
  await page.getByRole("button", { name: "Print or save as PDF" }).click();
  await printing;
  await page.emulateMedia({ media: "print" });
  assert.equal(await page.getByRole("navigation", { name: "Main" }).isVisible(), false);
  assert.equal(await page.getByLabel("Prepared by").isVisible(), false);
  assert.ok(await paper.getByText("Northern Foods").isVisible());
  const pdf = await page.pdf({ format: "A4", preferCSSPageSize: true });
  if (process.argv[3]) await writeFile(join(process.argv[3], "estimate.pdf"), pdf);
  // It runs onto more pages rather than being cut off. How many depends on the computer's fonts.
  assert.ok(pdf.toString("latin1").match(/\/Type\s*\/Page\b/g).length > 1);
  await page.emulateMedia({ media: null });

  // The reader sees only what was chosen, and the choice is remembered.
  await page.getByLabel("Rates", { exact: true }).uncheck();
  await page.getByText("a reader can still work out your rates").waitFor();
  await page.getByLabel("Skills and hours").uncheck();
  await page.getByLabel("Cost of each task").uncheck();
  await page.getByLabel("Totals for each skill").uncheck();
  await page.reload();
  await paper.getByText("£1,974.00").first().waitFor();
  assert.doesNotMatch(await paper.innerText(), /55\.50|a day|Network Engineer|hours each/i);

  // Delete an estimate, a page, a comment and a work item, then bring them back from the bin.
  await page.getByRole("link", { name: "Back to the estimate" }).click();
  const confirm = (label) => page.getByRole("dialog").getByRole("button", { name: label, exact: true }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByText("It goes to the bin for 30 days").waitFor();
  await confirm("Delete");
  await page.getByText("There are no estimates yet").waitFor();
  const wiki = await send("POST", `/projects/${project.id}/pages`, { title: "Rack plan", body: "Two racks" });
  await page.goto(`${address}/p/OM/wiki/${wiki.id}`);
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await confirm("Delete");
  await page.getByText("Two racks").waitFor({ state: "detached" });
  const item = await send("POST", `/projects/${project.id}/items`, { title: "Order racks", type: "story" });
  await send("POST", `/items/${item.id}/comments`, { body: "Ordered on Monday" });
  const other = await send("POST", `/projects/${project.id}/items`, { title: "Book the lift", type: "task" });
  await page.goto(`${address}/p/OM/board?item=OM-1`);
  await page.getByRole("button", { name: "Delete comment" }).click();
  await confirm("Delete comment");
  await page.getByText("Ordered on Monday").waitFor({ state: "detached" });
  await send("DELETE", `/items/${other.id}`);

  await page.getByRole("button", { name: "Close" }).click();
  await page.getByRole("link", { name: "Settings" }).click();
  await page.getByRole("link", { name: "Bin", exact: true }).click();
  const row = (text) => page.getByRole("listitem").filter({ hasText: text });
  await row("Ordered on Monday").getByText("Comment on OM-1, deleted by Ada Lovelace").waitFor();
  for (const title of ["New server room", "Rack plan", "Book the lift"]) await row(title).waitFor();
  await picture("bin");
  await row("Rack plan").getByRole("button", { name: "Restore" }).click();
  await page.getByText("Restored Rack plan.").waitFor();
  await row("Ordered on Monday").getByRole("button", { name: "Restore" }).click();
  await page.getByText("Restored the comment on OM-1.").waitFor();
  await row("Book the lift").getByRole("button", { name: "Delete for good" }).click();
  await confirm("Delete for good");
  await row("Book the lift").waitFor({ state: "detached" });
  await page.goto(`${address}/p/OM/wiki/${wiki.id}`);
  await page.getByText("Two racks").waitFor();
  await page.goto(`${address}/p/OM/board?item=OM-1`);
  await page.getByText("Ordered on Monday").waitFor();

  // Backups.
  await page.getByRole("link", { name: "Admin" }).click();
  await page.getByText("There are none yet.").waitFor();
  await page.getByLabel("How many to keep").fill("3");
  await page.getByLabel("Time", { exact: false }).first().fill("01:15");
  await page.getByRole("button", { name: "Save backup settings" }).click();
  await page.getByText("Saved.").waitFor();
  await page.getByRole("button", { name: "Back up now" }).click();
  await page.getByText("The backup is ready.").waitFor();
  const backups = page.getByRole("list", { name: "Backups on this server" });
  const [file] = await Promise.all([page.waitForEvent("download"), backups.getByRole("link").click()]);
  assert.match(file.suggestedFilename(), /^project-hub-\d{4}-\d\d-\d\d-\d{6}\.tar$/);
  await page.getByRole("heading", { name: "Backups", exact: true }).scrollIntoViewIfNeeded();
  await picture("backups");
  await page.reload();
  assert.equal(await page.getByLabel("How many to keep").inputValue(), "3");
  await page.getByLabel("Back up every night").uncheck();
  await page.getByRole("button", { name: "Save backup settings" }).click();
  await page.getByText("Saved.").waitFor();
  assert.equal((await send("GET", "/admin/backups")).time, null);

  // Members see only their own comments in the bin. Viewers see neither the bin nor estimates.
  for (const [name, canSee] of [["mel", true], ["vic", false]]) {
    const context = await page.context().browser().newContext();
    await send("POST", "/login", { email: `${name}@example.com`, password: "correct horse battery" }, context.request);
    const theirs = await context.newPage();
    await theirs.goto(`${address}/p/OM/settings/bin`);
    await theirs.getByText(canSee ? "The bin is empty." : "Only project admins can change most").waitFor();
    if (!canSee) {
      await theirs.goto(`${address}/p/OM/estimates/${estimate.id}/print`);
      await theirs.getByRole("heading", { name: "Office Move" }).waitFor();
      assert.equal(await theirs.getByRole("article").count(), 0);
    }
    await context.close();
  }
});
