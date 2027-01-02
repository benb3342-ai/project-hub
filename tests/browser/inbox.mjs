// Walks through following, mentions and the inbox in a real browser, with two people working together.
//
// Usage: node tests/browser/inbox.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("inbox", 18085, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const password = "correct horse battery";
  for (const name of ["Mel Smith", "Melanie Jones"]) {
    const { id } = await send("POST", "/users", { name, email: `${name.split(" ")[0].toLowerCase()}@example.com`, password });
    await send("PUT", `/projects/${project.id}/members/${id}`, { role: "member" });
  }
  const mel = (await send("GET", "/projects/OM")).members.find((member) => member.name === "Mel Smith");
  await send("POST", `/projects/${project.id}/items`, { title: "Order the desks" });
  await send("POST", `/projects/${project.id}/items`, { title: "Book the movers", type: "task", assignee_id: mel.id, due_date: day(5) });

  // Ada mentions Mel, choosing from the names suggested after an @.
  await page.goto(`${address}/p/OM/board?item=OM-1`);
  const panel = page.locator(".panel");
  const comment = panel.getByLabel("New comment");
  await comment.pressSequentially("Which colour, @mel");
  const names = page.getByRole("listbox", { name: "People" }).getByRole("option");
  await names.nth(1).waitFor();
  await names.nth(1).scrollIntoViewIfNeeded();
  await picture("mention");
  await comment.press("ArrowDown");
  await comment.press("Escape");
  assert.equal(await names.count(), 0);
  assert.ok(await panel.isVisible(), "Escape closes the suggestions, not the work item");
  await comment.press("Backspace");
  await comment.press("Enter");
  assert.equal(await comment.inputValue(), "Which colour, @Mel Smith ");
  await comment.pressSequentially("or @jon");
  await names.getByText("Melanie Jones").click();
  await comment.pressSequentially("?");
  assert.equal(await comment.inputValue(), "Which colour, @Mel Smith or @Melanie Jones ?");
  await panel.getByRole("button", { name: "Comment", exact: true }).click();
  await panel.locator(".comment .mention", { hasText: "@Mel Smith" }).waitFor();
  await panel.getByText("Followed by Ada Lovelace, Mel Smith and Melanie Jones").waitFor();

  // A name in the description can be picked with the mouse.
  await panel.getByRole("button", { name: "Edit description" }).click();
  const description = panel.getByLabel("Description", { exact: true });
  await description.pressSequentially("Agreed with @smi");
  await names.getByText("Mel Smith").click();
  const saved = page.waitForResponse((response) => response.request().method() === "PATCH");
  await panel.getByRole("button", { name: "Save", exact: true }).click();
  assert.equal((await (await saved).json()).description, "Agreed with @Mel Smith ");

  // Mel finds it in the inbox, along with the work they were given.
  const context = await page.context().browser().newContext({ viewport: { width: 1360, height: 820 }, locale: "en-GB" });
  const other = await context.newPage();
  other.setDefaultTimeout(5000);
  await other.goto(address);
  await other.getByLabel("Email address").fill("mel@example.com");
  await other.getByLabel("Password").fill(password);
  await other.getByRole("button", { name: "Sign in" }).click();
  await other.getByLabel("2 unread", { exact: true }).waitFor();
  assert.equal(await other.title(), "(2) Project Hub");
  await other.getByRole("link", { name: /^Inbox/ }).click();
  const rows = other.locator(".inbox > li");
  await rows.nth(1).waitFor();
  assert.match(await rows.nth(0).innerText(), /Order the desks[^]*mentioned you[^]*Which colour/);
  assert.match(await rows.nth(1).innerText(), /Book the movers[^]*assigned this to you/);
  await page.bringToFront();
  if (process.argv[3]) await other.screenshot({ path: `${process.argv[3]}/inbox.png` });

  // Opening something marks it as read.
  await other.getByRole("link", { name: "Order the desks" }).click();
  await other.getByLabel("1 unread", { exact: true }).waitFor();
  const follow = other.locator(".panel").getByRole("button", { name: /^Follow/ });
  assert.equal(await follow.innerText(), "Following");
  await follow.click();
  await other.locator(".panel").getByRole("button", { name: "Follow", exact: true }).waitFor();
  await other.getByRole("link", { name: /^Inbox/ }).click();
  await other.getByRole("button", { name: "Mark all as read" }).click();
  await other.getByText("You're up to date.").waitFor();
  await other.getByRole("button", { name: "All", exact: true }).click();
  await rows.nth(1).waitFor();

  // Following a wiki page brings its edits, and mentions stand out in it.
  const wiki = await send("POST", `/projects/${project.id}/pages`, { title: "Moving day", body: "Start at 8." });
  await other.goto(`${address}/p/OM/wiki/${wiki.id}`);
  await other.getByRole("button", { name: "Follow", exact: true }).click();
  await other.getByRole("button", { name: "Following", exact: true }).waitFor();
  await page.goto(`${address}/p/OM/wiki/${wiki.id}`);
  await page.getByRole("button", { name: "Edit", exact: true }).click();
  const body = page.getByLabel("Page text");
  await body.press("ControlOrMeta+End");
  await body.pressSequentially("\n\n**Keys** are with @Mel S");
  await names.first().waitFor();
  await picture("wiki-mention");
  await body.press("Enter");
  await page.getByRole("button", { name: "Save page" }).click();
  // The preview shows the mention too, so look for it on the page itself, which comes once it is saved.
  await page.locator("article .prose .mention", { hasText: "@Mel Smith" }).waitFor();
  await other.goto(`${address}/inbox`);
  await rows.first().getByText("mentioned you").waitFor();
  assert.match(await rows.first().innerText(), /OM wiki/);
  await rows.first().getByRole("button", { name: /^Mark Moving day/ }).click();
  await other.getByText("You're up to date.").waitFor();
  await context.close();
});
