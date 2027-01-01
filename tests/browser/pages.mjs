// Walks through commenting on wiki pages, starting them from templates, and putting them in order, in a real browser.
//
// Usage: node tests/browser/pages.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("pages", 18128, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  const dialog = page.getByRole("dialog");
  const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();
  const closed = () => page.waitForFunction(() => !document.querySelector("dialog"));
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const body = "Check the **power** first.\n\n- Use ten amps.\n- Never use ten amps twice.\n\n## Cooling\n\nKeep it cool.";
  const { id } = await send("POST", `/projects/${project.id}/pages`, { title: "Rack guide", body });
  await page.goto(`${address}/p/OM/wiki/${id}`);

  // Select words that the page says twice, and comment on the second.
  const prose = page.locator("article > div > .prose");
  const select = (words, place) =>
    prose.evaluate(
      (root, [words, place]) => {
        const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        for (let count = 0; walker.nextNode(); ) {
          const start = walker.currentNode.data.indexOf(words);
          if (start < 0 || count++ < place) continue;
          const range = document.createRange();
          range.setStart(walker.currentNode, start);
          range.setEnd(walker.currentNode, start + words.length);
          getSelection().removeAllRanges();
          return getSelection().addRange(range);
        }
      },
      [words, place],
    );
  await select("ten amps", 1);
  await page.locator(".selection-button").click();
  await dialog.getByText("ten amps").waitFor();
  await dialog.getByRole("textbox").fill("Is this still true?");
  await press("Comment", dialog);
  await closed();
  const comments = page.getByRole("region", { name: "Comments" });
  await comments.getByText("Is this still true?").waitFor();
  const marked = (name) => page.evaluate((name) => [...(CSS.highlights.get(name) ?? [])].map((range) => [range.toString(), range.startContainer.data]), name);
  assert.deepEqual(await marked("commented"), [["ten amps", "Never use ten amps twice."]]);

  // Words across two paragraphs, and then a comment on the whole page.
  await prose.evaluate((root) => {
    const range = document.createRange();
    range.setStart(root.querySelector("h2").firstChild, 0);
    range.setEnd([...root.querySelectorAll("p")].at(-1).firstChild, 7);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
  });
  await page.locator(".selection-button").click();
  await dialog.getByRole("textbox").fill("Say how cool.");
  await press("Comment", dialog);
  await closed();
  await comments.getByLabel("New comment").fill("Good page.");
  await press("Comment", comments);
  await comments.getByText("Good page.").waitFor();
  assert.equal(await comments.getByLabel("New comment").inputValue(), "");
  const thread = (words) => comments.locator(".thread").filter({ hasText: words });
  await press("Reply", thread("Is this still true?"));
  await thread("Is this still true?").getByLabel("Reply", { exact: true }).fill("Yes, I measured it.");
  await thread("Is this still true?").locator("form").getByRole("button", { name: "Reply" }).click();
  await thread("Is this still true?").locator(".replies").getByText("Yes, I measured it.").waitFor();
  await page.evaluate(() => getSelection().removeAllRanges());
  await picture("page-comments");

  // Pressing the words goes to the comment, and pressing the quote goes to the words.
  const spot = await page.evaluate(() => {
    const box = [...CSS.highlights.get("commented")][0].getBoundingClientRect();
    return [box.x + box.width / 2, box.y + box.height / 2];
  });
  await page.mouse.click(...spot);
  assert.match(await page.evaluate(() => document.activeElement.textContent), /Is this still true/);
  await thread("Say how cool.").locator(".quoted").click();
  assert.match((await marked("chosen-words"))[0][0], /Cooling\s*Keep it/);

  await press("Resolve", thread("Say how cool."));
  await comments.getByText("1 resolved comment").waitFor();
  assert.equal((await marked("commented")).length, 1);

  // Once the words have gone, the comment says so.
  const current = await send("GET", `/pages/${id}`);
  await send("PATCH", `/pages/${id}`, { title: "Rack guide", body: current.body.replaceAll("ten amps", "six amps"), parent_id: null, version: 1 });
  await page.reload();
  await thread("Is this still true?").getByText("the page no longer says this").waitFor();

  // Start a page from a template, and then make a template from it.
  await press("+ New page");
  await dialog.getByLabel("Title").fill("Kick-off");
  await dialog.getByLabel("Start with").selectOption({ label: "Meeting notes" });
  await press("Create page", dialog);
  await closed();
  await page.getByRole("heading", { name: "Agenda" }).waitFor();
  assert.match(await prose.innerText(), new RegExp(`Date: \\d+ \\w+ ${new Date().getFullYear()}`));
  await press("Save as template");
  await dialog.getByLabel("Template name").fill("Our meetings");
  await press("Save template", dialog);
  await closed();
  await press("+ New page");
  await dialog.getByLabel("Title").fill("Access");
  await dialog.getByLabel("Start with").selectOption({ label: "Our meetings" });
  await picture("new-page");
  await press("Create page", dialog);
  await closed();
  await page.getByRole("heading", { name: "Access" }).waitFor();

  // Drag pages about: before another, under another, and back out with the keyboard.
  const names = () => page.evaluate(() => [...document.querySelectorAll(".wiki nav a")].map((link) => "-".repeat(link.closest("ul").parentElement.closest("li") ? 1 : 0) + link.textContent));
  const link = (name) => page.getByRole("navigation", { name: "Wiki pages" }).getByRole("link", { name });
  const becomes = async (expected) => {
    await page.waitForFunction((expected) => [...document.querySelectorAll(".wiki nav a")].map((link) => link.textContent).join() === expected.map((name) => name.replace(/^-/, "")).join(), expected);
    assert.deepEqual(await names(), expected);
  };
  await becomes(["Rack guide", "Kick-off", "Access"]);
  const moved = () => page.waitForResponse((response) => /\/pages$/.test(response.url()));
  await Promise.all([moved(), link("Access").dragTo(link("Rack guide"), { targetPosition: { x: 20, y: 3 } })]);
  await becomes(["Access", "Rack guide", "Kick-off"]);
  await Promise.all([moved(), link("Kick-off").dragTo(link("Access"))]);
  await becomes(["Access", "-Kick-off", "Rack guide"]);
  await picture("page-order");
  await link("Kick-off").focus();
  await Promise.all([moved(), page.keyboard.press("Alt+ArrowLeft")]);
  await becomes(["Access", "Kick-off", "Rack guide"]);
  await page.waitForFunction(() => document.activeElement.textContent === "Kick-off");
  await Promise.all([moved(), page.keyboard.press("Alt+ArrowDown")]);
  await becomes(["Access", "Rack guide", "Kick-off"]);

  await page.goto(`${address}/p/OM/settings`);
  const templates = page.getByRole("region", { name: "Page templates" });
  await press("Edit Our meetings", templates);
  await dialog.getByLabel("Template name").fill("Team meetings");
  await press("Save template", dialog);
  await closed();
  await templates.getByText("Team meetings").waitFor();
});
