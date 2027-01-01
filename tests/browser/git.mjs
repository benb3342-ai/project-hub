// Links a repository in a real browser, and follows a pull request from open to merged.
//
// Usage: node tests/browser/git.mjs <path to project-hub> [folder for screenshots]

import assert from "node:assert/strict";
import { createServer } from "node:http";
import { walkthrough } from "./shared.mjs";

// A stand-in Forgejo server on this computer, with one repository.
const TOKEN = "read-only-token";
const person = { name: "Ada Lovelace", date: "2027-01-04T10:00:00Z" };
const commit = (sha, message) => ({ sha, commit: { message, author: person, committer: person } });
const pull = { number: 4, title: "Fit the rack rails", body: "", user: { login: "ada" }, draft: false };
const setPull = (state, merged_at) =>
  Object.assign(pull, { state, merged_at, updated_at: new Date().toISOString(), head: { label: "om-1-fit-rails", ref: "om-1-fit-rails", sha: "3f9c2d1a7b" } });
setPull("open", null);
const branches = ["main", "om-1-fit-rails"];

const gitServer = createServer(async (request, response) => {
  const path = new URL(request.url, "http://localhost").pathname.replace("/api/v1/repos/our-team/rack", "");
  const answers = {
    "": { full_name: "our-team/rack", default_branch: "main" },
    "/pulls": [pull],
    "/branches": branches.map((name) => ({ name, commit: { id: "3f9c2d1a7b" } })),
    "/commits/3f9c2d1a7b/status": { statuses: [{ context: "test", status: "failure" }, { context: "build", status: "success" }] },
    "/commits": [commit("3f9c2d1a7b", "OM-1 Add the rail measurements"), commit("a81b03cc52", "Tidy up")],
  };
  const isAllowed = request.headers.authorization === `token ${TOKEN}`;
  if (isAllowed && request.method === "POST" && path === "/branches") {
    const body = JSON.parse((await request.toArray()).join(""));
    branches.push(body.new_branch_name);
    return response.writeHead(201).end("{}");
  }
  response.writeHead(isAllowed && answers[path] ? 200 : 404).end(JSON.stringify(answers[path] ?? {}));
});
await new Promise((ready) => gitServer.listen(18301, "127.0.0.1", ready));

try {
  await walkthrough("git", 18083, async ({ page, address, picture }) => {
    const dialog = page.getByRole("dialog");
    const panel = page.locator(".panel");
    const press = (name, where = page) => where.getByRole("button", { name, exact: true }).click();

    // An administrator adds the Git server.
    await page.getByRole("link", { name: "Admin", exact: true }).click();
    await press("Add Git server");
    await dialog.getByLabel("Name").fill("Office Forgejo");
    await dialog.getByLabel("Address").fill("http://127.0.0.1:18301");
    await press("Add Git server", dialog);
    await dialog.waitFor({ state: "detached" });
    await page.getByText("Office Forgejo").scrollIntoViewIfNeeded();
    await picture("git-servers");

    await page.request.post(`${address}/api/projects`, { data: { name: "Office Move", key: "OM" } });
    await page.request.post(`${address}/api/projects/1/items`, { data: { title: "Fit the rack rails" } });

    // A project admin links a repository. The wrong token explains itself and keeps what was typed.
    await page.goto(`${address}/p/OM/settings`);
    await press("Link a repository");
    await dialog.getByLabel("Git server").selectOption({ label: "Office Forgejo" });
    await dialog.getByLabel("Repository").fill("http://127.0.0.1:18301/our-team/rack");
    await dialog.getByLabel("Access token").fill("wrong");
    await dialog.getByLabel("When a pull request is merged").selectOption({ label: "Move its work items to Done" });
    await press("Link repository", dialog);
    await dialog.getByText("our-team/rack wasn't found").waitFor();
    await dialog.getByLabel("Access token").fill(TOKEN);
    await picture("git-link-form");
    await press("Link repository", dialog);
    await dialog.waitFor({ state: "detached" });
    await page.getByText("Merged work moves to Done").waitFor();
    await page.getByText(/Checked/).waitFor();
    await picture("git-repositories");

    // The work item shows all three.
    await page.goto(`${address}/p/OM/board?item=OM-1`);
    await panel.getByRole("link", { name: "#4 Fit the rack rails" }).waitFor();
    await panel.getByRole("link", { name: "om-1-fit-rails" }).waitFor();
    const link = panel.getByRole("link", { name: "OM-1 Add the rail measurements" });
    assert.equal(await link.getAttribute("href"), "http://127.0.0.1:18301/our-team/rack/commit/3f9c2d1a7b");
    await link.scrollIntoViewIfNeeded();
    await picture("git-work-item");

    // It says how the checks went, and a new branch is one button away.
    await panel.getByText("Checks failed: test").waitFor();
    await press("Create a branch", panel);
    assert.equal(await dialog.getByLabel("Branch name").inputValue(), "OM-1-fit-the-rack-rails");
    await picture("git-new-branch");
    await press("Create branch", dialog);
    await panel.getByRole("link", { name: "OM-1-fit-the-rack-rails" }).scrollIntoViewIfNeeded();
    assert.equal(branches.at(-1), "OM-1-fit-the-rack-rails");
    await picture("git-branch-created");

    // Merging moves the work along, and the history says why.
    setPull("closed", new Date().toISOString());
    await page.goto(`${address}/p/OM/settings`);
    await press("Check now");
    await page.getByRole("button", { name: "Check now" }).waitFor();
    await page.goto(`${address}/p/OM/board?item=OM-1`);
    await panel.getByText("Merged", { exact: true }).waitFor();
    await panel.getByText("Pull request #4").waitFor();
    const item = await (await page.request.get(`${address}/api/items/by-key/OM-1`)).json();
    assert.equal(item.activity[0].new_value, "Done");
    await picture("git-merged");
  });
} finally {
  gitServer.close();
}
