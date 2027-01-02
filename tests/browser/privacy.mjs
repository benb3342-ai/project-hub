// Walks through votes, private work and typed searches in a real browser.
//
// Usage: node tests/browser/privacy.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("privacy", 18139, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  await send("POST", "/projects", { name: "Leeds Office", key: "LO" });
  const project = await send("GET", "/projects/LO");
  const password = "correct horse battery";
  const ids = {};
  for (const name of ["Grace Hopper", "Alan Turing"]) {
    const { id } = await send("POST", "/users", { name, email: `${name.split(" ")[0].toLowerCase()}@example.com`, password });
    ids[name] = id;
    await send("PUT", `/projects/${project.id}/members/${id}`, { role: "member" });
  }
  const label = await send("POST", `/projects/${project.id}/labels`, { name: "Health and safety", colour: "#2f6fc4" });
  const [, todo, doing, done] = project.states;
  const day = (away) => {
    const date = new Date();
    date.setDate(date.getDate() + away);
    return [date.getFullYear(), String(date.getMonth() + 1).padStart(2, "0"), String(date.getDate()).padStart(2, "0")].join("-");
  };
  const add = (title, rest = {}) => send("POST", `/projects/${project.id}/items`, { title, ...rest });
  const me = await send("GET", "/me");
  await add("Order the racks", { assignee_id: me.id, due_date: day(1), priority: "high", points: 5 });
  await add("Book the lift", { assignee_id: ids["Grace Hopper"], due_date: day(20), priority: "urgent", points: 2 });
  await add("Replace the alarm", { label_ids: [label.id], state_id: doing.id, priority: "low" });
  await add("Clear the old office", { state_id: done.id, due_date: day(-5), assignee_id: me.id });
  await add("Agree new working hours", { assignee_id: ids["Grace Hopper"], state_id: todo.id });

  // Vote.
  const panel = page.getByRole("complementary");
  await page.goto(`${address}/p/LO/board?item=LO-2`);
  await panel.getByRole("button", { name: "▲ Vote" }).click();
  await panel.getByRole("button", { name: "▲ Voted (1)" }).waitFor();
  await page.locator(".card", { hasText: "Book the lift" }).getByText("▲ 1").waitFor();

  // Keep something private, then share it with one person.
  const alan = await (await page.context().browser().newContext()).newPage();
  await alan.request.post(`${address}/api/login`, { data: { email: "alan@example.com", password } });
  await alan.goto(`${address}/p/LO/board`);
  await alan.locator(".card", { hasText: "Agree new working hours" }).waitFor();
  await page.goto(`${address}/p/LO/board?item=LO-5`);
  const who = panel.getByRole("group", { name: "Who can see this" });
  await who.getByText("Everyone in the project").waitFor();
  await who.getByRole("button", { name: "Change" }).click();
  await who.getByLabel("Keep this private").check();
  await who.getByText("Also share it with").waitFor();
  await who.scrollIntoViewIfNeeded();
  await picture("private-work");
  await alan.reload();
  await alan.locator(".card", { hasText: "Order the racks" }).waitFor();
  assert.equal(await alan.getByText("Agree new working hours").count(), 0);
  await who.getByLabel("Alan Turing").check();
  await who.getByText("Private, shared with Alan Turing").waitFor();
  await alan.reload();
  await alan.locator(".card", { hasText: "Agree new working hours" }).getByLabel("Private").waitFor();

  // Type a search, with help from the suggestions.
  await page.goto(`${address}/p/LO/table`);
  await page.getByRole("button", { name: "More filters" }).click();
  await page.getByRole("button", { name: "Type a search…" }).click();
  const box = page.getByRole("textbox", { name: "Typed search" });
  const next = page.getByRole("group", { name: "What could come next" });
  await box.fill("per");
  await next.getByRole("button", { name: "Person" }).click();
  await next.getByRole("button", { name: "=", exact: true }).click();
  await next.getByRole("button", { name: "Me", exact: true }).click();
  await next.getByRole("button", { name: "and" }).click();
  await box.pressSequentially("due < ");
  await next.getByRole("button", { name: "+7d" }).click();
  assert.equal((await box.inputValue()).trim(), "Person = Me and due < +7d");
  await page.getByText("2 found").waitFor();
  await picture("typed-search");

  const keys = async () => (await page.locator("td .key").allTextContents()).map((key) => key.trim()).sort().join(" ");
  const shows = async (search, expected) => {
    await box.fill(search);
    assert.equal(await page.locator(".typed-search .problem").count(), 0, `${search}: ${await page.locator("#typed-search-says").textContent()}`);
    assert.equal(await keys(), expected, search);
  };
  await shows("priority >= high", "LO-1 LO-2");
  await shows("priority > high or priority = low", "LO-2 LO-3");
  await shows("person = grace and not (priority = urgent)", "LO-5");
  await shows('label = "Health and safety"', "LO-3");
  await shows("status in (In progress, done)", "LO-3 LO-4");
  await shows("status not in (In progress, done) and points is not empty", "LO-1 LO-2");
  await shows("title ~ OFFICE or key = lo-1", "LO-1 LO-4");
  await shows("points > 2", "LO-1");
  await shows("votes >= 1", "LO-2");
  await shows("is private", "LO-5");
  await shows("is not finished and is not private and due is not empty", "LO-1 LO-2");
  await shows("is overdue", "");
  await shows(`due = ${day(1)}`, "LO-1");
  await shows("due = tomorrow", "LO-1");
  await shows("due < today", "LO-4");
  await shows("due != tomorrow", "LO-2 LO-3 LO-4 LO-5");
  await shows("person is empty", "LO-3");
  await shows("created = today and updated > -2w", "LO-1 LO-2 LO-3 LO-4 LO-5");

  // A mistake is explained, and hides nothing.
  for (const [search, words] of [
    ["colour = red", 'nothing called "colour"'],
    ["status = Waiting", 'no "Waiting" under Status'],
    ["due < soonish", '"soonish" isn\'t a date'],
    ["status > done", "can't be compared with >"],
    ["(points > 2", 'a "(" without'],
    ["points > 2 due < today", "and"],
    ["points >", "Say what Points should be"],
  ]) {
    await box.fill(search);
    const said = await page.locator(".typed-search .problem").textContent();
    assert.ok(said.includes(words), `${search}: ${said}`);
    assert.equal(await keys(), "LO-1 LO-2 LO-3 LO-4 LO-5", search);
  }

  // It can be kept as a view, and used in a wiki page.
  await box.fill("priority >= high");
  await page.getByRole("button", { name: "Views" }).click();
  await page.getByRole("button", { name: "Save as a new view" }).click();
  await page.getByLabel("Name").fill("Pressing");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.getByRole("button", { name: "View: Pressing" }).waitFor();
  await page.getByRole("button", { name: "Clear" }).click();
  await page.getByRole("button", { name: "Views" }).click();
  await page.getByRole("button", { name: "Pressing", exact: true }).click();
  assert.equal(await box.inputValue(), "priority >= high");
  assert.equal(await keys(), "LO-1 LO-2");
  const wiki = await send("POST", `/projects/${project.id}/pages`, { title: "Status", body: "```work\nSearch: votes >= 1\n```" });
  await page.goto(`${address}/p/LO/wiki/${wiki.id}`);
  await page.locator(".work-list").getByText("Book the lift").waitFor();
  assert.equal(await page.locator(".work-list").getByText("Order the racks").count(), 0);
});
