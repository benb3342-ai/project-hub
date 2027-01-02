// Walks through sharing a work item, replying to comments and reacting to them in a real browser.
//
// Usage: node tests/browser/pairing.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("pairing", 18138, async ({ page, address, picture }) => {
  const send = async (method, path, data) => (await page.request.fetch(`${address}/api${path}`, { method, data })).json();
  await send("POST", "/projects", { name: "Leeds Office", key: "LO" });
  const project = await send("GET", "/projects/LO");
  const password = "correct horse battery";
  for (const name of ["Grace Hopper", "Alan Turing"]) {
    const { id } = await send("POST", "/users", { name, email: `${name.split(" ")[0].toLowerCase()}@example.com`, password });
    await send("PUT", `/projects/${project.id}/members/${id}`, { role: "member" });
  }
  const me = await send("GET", "/me");
  const item = await send("POST", `/projects/${project.id}/items`, { title: "Lift the rack into place", assignee_id: me.id });
  await send("POST", `/projects/${project.id}/items`, { title: "Order switches" });
  const grace = await (await page.context().browser().newContext()).newPage();
  await grace.request.post(`${address}/api/login`, { data: { email: "grace@example.com", password } });
  await grace.request.post(`${address}/api/items/${item.id}/comments`, { data: { body: "Is the goods lift big enough? It was 90 cm last time." } });
  await send("POST", `/items/${item.id}/comments`, { body: "The van is booked for Tuesday." });

  // Ask two people to help.
  await page.goto(`${address}/p/LO/board?item=LO-1`);
  const panel = page.getByRole("complementary");
  const helpers = panel.getByRole("group", { name: "Helpers" });
  await helpers.getByText("Nobody else").waitFor();
  await helpers.getByRole("button", { name: "Change" }).click();
  await helpers.getByLabel("Grace Hopper").check();
  await helpers.locator(".helper", { hasText: "Grace Hopper" }).waitFor();
  await helpers.getByLabel("Alan Turing").check();
  await helpers.locator(".helper", { hasText: "Alan Turing" }).waitFor();
  await page.keyboard.press("Escape");

  // Answer the first comment without losing the thread, and react to the other.
  const comment = (text) => panel.locator("article", { hasText: text });
  await comment("goods lift").getByRole("button", { name: "Reply" }).click();
  await panel.getByLabel("Reply", { exact: true }).fill("Yes, I measured it: **110 cm**.");
  await panel.getByRole("group", { name: "Replies to Grace Hopper" }).getByRole("button", { name: "Reply" }).click();
  const replies = panel.getByRole("group", { name: "Replies to Grace Hopper" });
  await replies.getByText("110 cm").waitFor();
  assert.equal(await replies.getByRole("button", { name: "Reply" }).count(), 0);
  await comment("goods lift").first().getByRole("button", { name: "React" }).click();
  await comment("goods lift").first().getByRole("button", { name: "Thumbs up" }).click();
  await comment("goods lift").first().getByRole("button", { name: "👍 Ada Lovelace" }).waitFor();
  await grace.goto(`${address}/p/LO/board?item=LO-1`);
  const theirs = grace.locator("article", { hasText: "110 cm" });
  await theirs.getByRole("button", { name: "React" }).click();
  await theirs.getByRole("button", { name: "Celebrate" }).click();
  await theirs.getByRole("button", { name: "🎉 Grace Hopper" }).waitFor();
  await page.reload();
  await replies.getByRole("button", { name: "🎉 Grace Hopper" }).waitFor();
  await comment("goods lift").first().scrollIntoViewIfNeeded();
  await picture("replies-and-reactions");
  await helpers.scrollIntoViewIfNeeded();
  await picture("helpers");

  // Pressing a reaction again takes it away.
  await comment("goods lift").first().getByRole("button", { name: "👍 Ada Lovelace" }).click();
  await comment("goods lift").first().getByRole("button", { name: "👍 Ada Lovelace" }).waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Close" }).click();

  // The board shows everyone, and a helper finds the work as their own.
  const card = page.locator(".card", { hasText: "Lift the rack" });
  await card.getByRole("img", { name: "Alan Turing" }).waitFor();
  assert.equal(await card.locator(".avatar").count(), 3);
  await picture("helpers-on-board");
  await page.getByRole("button", { name: "Person" }).click();
  await page.getByRole("checkbox", { name: "Grace Hopper" }).check();
  await page.waitForFunction(() => document.querySelectorAll(".card").length === 1);
  await grace.goto(address);
  await grace.getByRole("link", { name: "Lift the rack" }).first().getByText("Helping").waitFor();
  await grace.context().close();
});
