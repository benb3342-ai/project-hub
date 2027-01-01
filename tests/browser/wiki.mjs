// Walks through the wiki editor, and pictures and files in pages, in a real browser.
//
// Usage: node tests/browser/wiki.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("wiki", 18090, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  await send("POST", `/projects/${project.id}/items`, { title: "Fit out the rack" });
  await send("POST", `/projects/${project.id}/pages`, { title: "Rack standards" });
  const { id } = await send("POST", `/projects/${project.id}/pages`, { title: "Server room guide" });
  const wiki = `${address}/p/OM/wiki/${id}`;
  await page.goto(wiki);

  const press = (name, inside = page) => inside.getByRole("button", { name, exact: true }).click();
  const box = page.getByLabel("Page text");
  const preview = page.getByRole("region", { name: "Preview" });
  const text = () => box.inputValue();
  /** Fills the box and selects from the first [ to the ], which are taken out. */
  const start = async (marked) => {
    const [from, to] = [marked.indexOf("["), marked.indexOf("]") - 1];
    await box.fill(marked.replace("[", "").replace("]", ""));
    await box.evaluate((element, range) => element.setSelectionRange(...range), [from, to]);
  };

  // Each button does its job, and the ones that switch on switch off again.
  await press("Edit");
  for (const [name, before, after, undone = before.replace(/[[\]]/g, "")] of [
    ["Bold (Ctrl+B)", "Leave [1U ]free", "Leave **1U** free"],
    ["Italic (Ctrl+I)", "Leave **[1U]** free", "Leave ***1U*** free"],
    ["Bold (Ctrl+B)", "[- one\n\n- two]", "- **one**\n\n- **two**"],
    ["Code", "Run [ls] now", "Run `ls` now"],
    ["Heading", "Intro\nOr[]der\nEnd", "Intro\n# Order\nEnd"],
    ["Subheading", "# Or[]der", "## Order", "Order"],
    ["• List", "Intro\n[one\ntwo\n]End", "Intro\n\n- one\n- two\n\nEnd", "Intro\n\none\ntwo\n\nEnd"],
    ["1. List", "[- one\n- two]", "1. one\n2. two", "one\ntwo"],
    ["☑ Checklist", "[]", "- [ ] ", ""],
    ["Quote", "[one\n- two]", "> one\n> - two"],
  ]) {
    await start(before);
    await press(name);
    assert.equal(await text(), after, name);
    await press(name);
    assert.equal(await text(), undone, `${name} again`);
  }
  await start("Run [a\nb]");
  await press("Code");
  assert.equal(await text(), "Run \n\n```\na\nb\n```\n\n");

  // Enter carries lists and tables on, and ends them when there is nothing more to add.
  await box.fill("");
  await press("1. List");
  await box.pressSequentially("Check the airflow\nFit the rails\n\nDone");
  assert.equal(await text(), "1. Check the airflow\n2. Fit the rails\nDone");
  await box.fill("- [x] Power");
  await box.press("End");
  await box.press("Enter");
  assert.equal(await text(), "- [x] Power\n- [ ] ");
  await box.fill("");
  await press("Table");
  await box.pressSequentially("Unit");
  assert.equal(await text(), "| Unit | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n\n");
  await box.fill("| Unit | Holds |\n| --- | --- |\n| U12 | Firewall |");
  await box.press("End");
  await box.pressSequentially("\nU13");
  assert.equal(await text(), "| Unit | Holds |\n| --- | --- |\n| U12 | Firewall |\n| U13 |  |");

  // Undo takes back what a button did, as well as typing.
  await start("Leave [1U] free");
  await box.press("ControlOrMeta+b");
  assert.equal(await text(), "Leave **1U** free");
  await box.press("ControlOrMeta+z");
  assert.equal(await text(), "Leave 1U free");

  // Links to websites and pages.
  const dialog = page.getByRole("dialog");
  await start("See [the guide] first");
  await press("Link");
  await dialog.getByLabel("Address", { exact: true }).fill("example.com/a (b)");
  await dialog.getByLabel("Address", { exact: true }).press("Enter");
  await dialog.waitFor({ state: "detached" });
  assert.equal(await text(), "See [the guide](https://example.com/a%20%28b%29) first");
  await box.press("ControlOrMeta+End");
  await page.getByLabel("Link to a page").selectOption("Rack standards");
  assert.match(await text(), /first\[\[Rack standards\]\]$/);

  // Pictures and files, pasted, dropped or chosen. Files that can't be shown become links.
  await box.fill("Order of work for OM-1, see [[Rack standards]].\nKeep it cool.\n\n1. Check the airflow\n2. Fit the rails\n\n- [x] Power tested\n- [ ] Labels printed\n\n");
  await box.evaluate(async (element) => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 420, height: 160 });
    const pen = canvas.getContext("2d");
    for (const [index, colour] of ["#2f6b5e", "#a86200", "#2f6fc4"].entries()) {
      pen.fillStyle = colour;
      pen.fillRect(20, 20 + index * 45, 380 - index * 70, 32);
    }
    const clipboardData = new DataTransfer();
    clipboardData.items.add(new File([await new Promise((done) => canvas.toBlob(done))], "image.png", { type: "image/png" }));
    element.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
  });
  const shown = preview.locator("img");
  await shown.waitFor();
  assert.equal(await shown.evaluate((image) => image.decode().then(() => image.naturalWidth)), 420);
  await page.getByLabel("Add pictures or files").setInputFiles({ name: "rack [v2].pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-") });
  await preview.getByRole("link", { name: "rack v2 .pdf" }).waitFor();
  assert.equal(await preview.locator("p").first().locator("br").count(), 1, "a new line stays a new line");
  await picture("editor");

  // Pressing a link in the preview doesn't leave the page being written.
  const [opened] = await Promise.all([page.waitForEvent("popup"), preview.getByRole("link", { name: "Rack standards" }).click()]);
  assert.match(opened.url(), /\/p\/OM\/wiki\/\d+$/);
  await opened.close();
  assert.equal(page.url(), wiki);

  // Going to another screen and back keeps what was written.
  const written = await text();
  await page.getByRole("navigation").getByRole("link", { name: "Board", exact: true }).first().click();
  await page.locator(".board").waitFor();
  await page.goBack();
  assert.equal(await text(), written);

  // The preview follows the text down a long page.
  await box.fill(`${written}\n\n${"Another line.\n\n".repeat(80)}The end.`);
  await preview.getByText("The end.").waitFor();
  await box.evaluate((element) => element.scrollTo(0, element.scrollHeight));
  await page.waitForFunction(() => {
    const reading = document.querySelector(".page-preview");
    return reading.scrollTop > 500 && reading.scrollTop + reading.clientHeight > reading.scrollHeight - 5;
  });
  await box.fill(written);

  // On a phone there is one at a time, and the editor fits the screen.
  await page.setViewportSize({ width: 390, height: 844 });
  await box.waitFor();
  assert.equal(await preview.isVisible(), false);
  await picture("editor-phone");
  await press("Preview");
  await shown.waitFor();
  assert.equal(await box.isVisible(), false);
  assert.equal(await page.evaluate(() => document.querySelector(".page-editor").getBoundingClientRect().right <= innerWidth), true);
  await picture("preview-phone");
  await page.setViewportSize({ width: 1360, height: 820 });

  await press("Save page");
  // The preview looks much like the saved page, so wait for the editor to go.
  await box.waitFor({ state: "detached" });
  const prose = page.locator(".prose");
  await prose.locator("img").waitFor();
  const files = page.locator(".files li");
  assert.equal(await files.count(), 2);
  await picture("page-with-files");
  const [download] = await Promise.all([page.waitForEvent("download"), files.nth(1).getByRole("link").click()]);
  assert.equal(download.suggestedFilename(), "rack [v2].pdf");

  // Deleting a file says where it is used.
  await press("Delete file", files.first());
  await dialog.getByText("It is used on this page").waitFor();
  await press("Delete file", dialog);
  await dialog.waitFor({ state: "detached" });
  assert.equal(await files.count(), 1);

  // Someone else's change isn't silently replaced.
  await press("Edit");
  await box.fill("Mine");
  const current = await send("GET", `/pages/${id}`);
  await send("PATCH", `/pages/${id}`, { title: current.title, body: "Theirs", parent_id: null, version: current.version });
  await page.getByRole("navigation").getByRole("link", { name: "Board", exact: true }).first().click();
  await page.locator(".board").waitFor();
  await page.goBack();
  // Their change shows, and nothing is thrown away without asking.
  await page.getByText("Ada Lovelace changed this page after you started writing.").waitFor();
  await press("See what they changed");
  await dialog.locator("ins").getByText("Theirs").waitFor();
  await picture("changed-meanwhile");
  await press("Close", dialog);
  await dialog.waitFor({ state: "detached" });
  await press("Cancel");
  await press("Keep writing", dialog);
  assert.equal(await text(), "Mine");
  await press("Cancel");
  await press("Throw away", dialog);
  await prose.getByText("Theirs").waitFor();

  // What is being written survives closing the browser.
  await press("Edit");
  await box.fill("Theirs, and half a");
  await page.getByText("Your draft is saved.").waitFor();
  await page.reload();
  await page.getByText(/You started changing this page on/).waitFor();
  assert.equal(await prose.innerText(), "Theirs");
  await picture("unfinished-draft");
  await press("Carry on writing");
  assert.equal(await text(), "Theirs, and half a");
  await box.fill("Theirs, and a whole sentence");
  await press("Save page");
  await prose.getByText("Theirs, and a whole sentence").waitFor();
  await page.waitForTimeout(1500);
  assert.equal((await send("GET", `/pages/${id}`)).draft, null);

  // Saving over a change that arrives part-way through takes a second press.
  await press("Edit");
  await box.fill("Mine after all");
  const latest = await send("GET", `/pages/${id}`);
  await send("PATCH", `/pages/${id}`, { title: latest.title, body: "Theirs again", parent_id: null, version: latest.version });
  await press("Save page");
  await press("Save mine in place of theirs");
  await prose.getByText("Mine after all").waitFor();
  assert.equal((await send("GET", `/pages/${id}/versions/${latest.version + 1}`)).body, "Theirs again");
});
