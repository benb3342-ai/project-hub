// Walks through formatted text, pictures and adding child items in a real browser.
//
// Usage: node tests/browser/writing.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { day, walkthrough } from "./shared.mjs";

await walkthrough("writing", 18086, async ({ page, address, picture }) => {
  const send = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  await send("POST", "/projects", { name: "Office Move", key: "OM" });
  const project = await send("GET", "/projects/OM");
  const create = (fields) => send("POST", `/projects/${project.id}/items`, fields);
  await create({ title: "New server room", type: "epic" });
  const story = await create({ title: "Fit out the rack", parent_id: 1 });
  const wiki = await send("POST", `/projects/${project.id}/pages`, { title: "Rack plan" });
  const sprint = await send("POST", `/projects/${project.id}/sprints`, { name: "Sprint 1", team_id: project.teams[0].id, start_date: day(0), end_date: day(11) });
  await send("PATCH", `/items/${story.id}`, { sprint_id: sprint.id ?? (await send("GET", "/projects/OM")).sprints[0].id });

  await page.goto(`${address}/p/OM/backlog?item=OM-2`);
  const panel = page.locator(".panel");
  const description = panel.getByLabel("Description", { exact: true });
  const edit = panel.getByRole("button", { name: "Edit description" });
  const save = panel.getByRole("button", { name: "Save", exact: true });

  /** Pastes or drops a small drawing, made by the browser, into a text box. */
  const give = (box, how, { type = "image/png", name = "image.png", text = "" } = {}) =>
    box.evaluate(
      async (element, { how, type, name, text }) => {
        const canvas = Object.assign(document.createElement("canvas"), { width: 420, height: 160 });
        const pen = canvas.getContext("2d");
        for (const [index, colour] of ["#2f6b5e", "#a86200", "#2f6fc4"].entries()) {
          pen.fillStyle = colour;
          pen.fillRect(20, 20 + index * 45, 380 - index * 70, 32);
        }
        const drawing = await new Promise((done) => canvas.toBlob(done, "image/png"));
        const data = new DataTransfer();
        data.items.add(new File([drawing], name, { type }));
        if (text) data.setData("text/plain", text);
        const event =
          how === "paste"
            ? new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true })
            : new DragEvent("drop", { dataTransfer: data, bubbles: true, cancelable: true });
        element.dispatchEvent(event);
        return event.defaultPrevented;
      },
      { how, type, name, text },
    );
  const loaded = (image) => image.evaluate((element) => element.decode().then(() => element.naturalWidth));

  // Formatting in a description, with links to work and pages.
  await edit.click();
  await description.fill("**Before** Tuesday, see OM-1 and [[Rack plan]].\nSecond line\n\n- [x] Order rails\n- [ ] Label cables\n\n| Unit | Holds |\n| --- | --- |\n| U12 | Firewall |\n\nA <b>tag</b>\n");
  assert.equal(await give(description, "paste"), true);
  await page.waitForFunction(() => document.querySelector(".panel textarea").value.includes("/picture)"));
  await picture("writing");

  // Closing the panel part-way through keeps what was written.
  await description.press("Escape");
  await panel.waitFor({ state: "detached" });
  await page.locator(".row", { hasText: "Fit out the rack" }).click();
  assert.match(await description.inputValue(), /Second line[^]*!\[Screenshot [\d. -]+\]\(\/api\/attachments\/\d+\/picture\)\n$/);
  await save.click();
  await edit.waitFor();
  const text = panel.locator(".prose").first();
  assert.equal(await text.locator("strong").innerText(), "Before");
  assert.equal(await text.locator("br").count(), 2);
  assert.equal(await text.locator("input[type=checkbox]").count(), 2);
  assert.equal(await text.getByRole("cell", { name: "Firewall" }).count(), 1);
  assert.ok((await text.innerText()).includes("<b>tag</b>"), "HTML is shown as it was typed");
  assert.equal(await text.getByRole("link", { name: "Rack plan" }).getAttribute("href"), `/p/OM/wiki/${wiki.id}`);
  assert.equal(await loaded(text.locator("img")), 420);
  assert.match(await text.locator("a:has(img)").getAttribute("href"), /^\/api\/attachments\/\d+\/picture$/);
  await panel.getByRole("heading", { name: "Description" }).evaluate((heading) => heading.scrollIntoView());
  await picture("formatted");

  // Cancelling leaves it alone.
  await edit.click();
  await description.fill("Never mind");
  await panel.getByRole("button", { name: "Cancel" }).click();
  await text.locator("strong").waitFor();

  // Someone else's change isn't silently replaced.
  await edit.click();
  await description.fill("Mine");
  await send("PATCH", `/items/${story.id}`, { description: "Theirs" });
  await panel.getByLabel("Points").fill("3");
  await panel.getByLabel("Points").blur();
  await panel.getByText("set the points to 3").waitFor();
  await save.click();
  await panel.getByText("Someone else changed this").waitFor();
  await panel.getByRole("button", { name: "Cancel" }).click();
  await text.getByText("Theirs").waitFor();

  // Children are added from their parent, and go in the same sprint.
  const contains = panel.getByRole("list", { name: "Contains" });
  const add = panel.getByLabel("Add to OM-2");
  for (const title of ["Mount the firewall", "Run the cables"]) {
    await add.fill(title);
    await add.press("Enter");
    await contains.getByText(title).waitFor();
  }
  const tasks = (await send("GET", `/projects/${project.id}/items`)).filter((item) => item.parent_id === story.id);
  assert.deepEqual(tasks.map((item) => [item.title, item.type, item.sprint_id !== null]), [["Mount the firewall", "task", true], ["Run the cables", "task", true]]);
  await contains.scrollIntoViewIfNeeded();
  await picture("children");
  await contains.getByText("Mount the firewall").click();
  await panel.getByText("OM-3", { exact: true }).waitFor();
  assert.equal(await panel.getByRole("heading", { name: "Contains" }).count(), 0, "a task can't hold anything");
  await page.goto(`${address}/p/OM/backlog?item=OM-1`);
  await panel.getByLabel("Add to OM-1").waitFor();
  assert.deepEqual(await panel.getByLabel("Type of new item").locator("option").allInnerTexts(), ["Feature", "Story", "Bug", "Task"]);

  // Pictures in comments. Sending waits for the upload.
  await page.goto(`${address}/p/OM/backlog?item=OM-2`);
  const comment = panel.getByLabel("New comment");
  const button = panel.getByRole("button", { name: "Comment", exact: true });
  await comment.fill("It looks like this:");
  let release;
  const held = new Promise((go) => (release = go));
  await page.route("**/attachments?name=*", async (route) => {
    await held;
    await route.continue();
  });
  assert.equal(await give(comment, "drop", { name: "rack [1].png" }), true);
  await panel.getByText("Adding picture…").waitFor();
  await button.click();
  assert.equal(await panel.locator(".comment").count(), 0);
  release();
  await panel.getByText("Adding picture…").waitFor({ state: "detached" });
  assert.match(await comment.inputValue(), /^It looks like this:\n!\[rack  1 \]\(\/api\/attachments\/\d+\/picture\)\n$/);
  await button.click();
  assert.equal(await loaded(panel.locator(".comment img")), 420);
  assert.equal(await comment.inputValue(), "");
  await panel.locator(".comment").scrollIntoViewIfNeeded();
  await picture("comment");

  // Text copied from Word or Excel stays text, and other kinds of file are explained.
  assert.equal(await give(comment, "paste", { text: "A1\tB1" }), false);
  await give(comment, "drop", { type: "application/pdf", name: "plan.pdf" });
  await panel.getByText("plan.pdf can't be shown here").waitFor();
  await panel.locator(".files li", { hasText: "rack [1].png" }).getByRole("button").click();
  await page.getByText("It is shown in the description or a comment").waitFor();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();

  // Pictures on other websites are never asked for.
  await send("POST", `/items/${story.id}/comments`, { body: "![logo](https://example.com/logo.png)" });
  await page.reload();
  await panel.getByText("[picture: logo]").waitFor();
});
