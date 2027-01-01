// Uses checklists, copies work and moves it to another project, the way a person would.
//
//   node tests/browser/reorganising.mjs target/release/project-hub [folder for pictures]

import assert from "node:assert/strict";
import { walkthrough } from "./shared.mjs";

await walkthrough("reorganising", 18101, async ({ page, address, picture }) => {
  const call = async (method, path, data) => {
    const response = await page.request.fetch(`${address}/api${path}`, { method, data });
    assert.ok(response.ok(), `${method} ${path}: ${await response.text()}`);
    return response.json();
  };
  await page.getByRole("heading", { name: "Home" }).waitFor();
  const office = (await call("POST", "/projects", { name: "Office move", key: "MOVE" })).id;
  await call("POST", "/projects", { name: "Support", key: "SUP" });
  const label = (await call("POST", `/projects/${office}/labels`, { name: "Network", colour: "#3366cc" })).id;
  await call("POST", `/projects/${office}/fields`, { name: "Room", kind: "text" });
  const field = (await call("GET", "/projects/MOVE")).fields[0].id;
  const story = await call("POST", `/projects/${office}/items`, {
    title: "Install the firewall",
    label_ids: [label],
    points: 3,
    field_values: { [field]: "Server room" },
    description: "Goes in the top of the rack. See MOVE-2.",
  });
  await call("POST", `/projects/${office}/items`, { title: "Run the cables", type: "task", parent_id: story.id });
  await call("POST", `/items/${story.id}/comments`, { body: "It arrives on Tuesday." });

  // Write both lists: one line at a time, and several pasted together.
  await page.goto(`${address}/p/MOVE/board?item=MOVE-1`);
  const panel = page.getByRole("complementary", { name: "MOVE-1 Install the firewall" });
  await panel.getByRole("button", { name: "+ Add acceptance criteria" }).click();
  const criteria = panel.getByRole("region", { name: "Acceptance criteria" });
  for (const line of ["Only the office can reach the admin page", "The old firewall is switched off"]) {
    await page.keyboard.type(line);
    await page.keyboard.press("Enter");
    await criteria.getByText(line).waitFor();
  }
  await panel.getByRole("button", { name: "+ Add a checklist" }).click();
  await panel.getByLabel("Add to checklist").evaluate((input) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text", "- [ ] Fit it to the rack\n- Load the settings\n\nTest the phones\nLabel the cables");
    input.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
  });
  const checklist = panel.getByRole("region", { name: "Checklist" });
  await checklist.getByText("0 of 4").waitFor();

  // Tick, change, reorder and delete.
  await checklist.getByLabel("Fit it to the rack", { exact: true }).click();
  await checklist.getByText("1 of 4").waitFor();
  await checklist.getByText("Load the settings").hover();
  await checklist.getByRole("button", { name: "Edit Load the settings" }).click();
  await page.keyboard.press("Escape");
  await checklist.getByText("Load the settings").hover();
  await checklist.getByRole("button", { name: "Edit Load the settings" }).click();
  await page.getByLabel("Change this line").fill("Load the saved settings");
  await page.keyboard.press("Enter");
  await checklist.getByText("Load the saved settings").waitFor();
  await checklist.getByText("Label the cables").hover();
  await checklist.getByRole("button", { name: "Move Label the cables up" }).click();
  await checklist.locator("li").nth(2).getByText("Label the cables").waitFor();
  await checklist.getByText("Test the phones").hover();
  await checklist.getByRole("button", { name: "Delete Test the phones" }).click();
  await checklist.getByText("1 of 3").waitFor();
  await criteria.getByLabel("The old firewall is switched off", { exact: true }).click();
  await criteria.getByText("1 of 2").waitFor();
  await page.getByRole("link", { name: /MOVE-1/ }).getByLabel("2 of 5 ticked off").waitFor();
  await panel.getByText("ticked off “The old firewall is switched off”").waitFor();
  await checklist.scrollIntoViewIfNeeded();
  await picture("checklists");

  // Copy it with the task inside.
  await panel.getByRole("button", { name: "More" }).click();
  await panel.getByRole("button", { name: "Copy", exact: true }).click();
  const copying = page.getByRole("dialog", { name: "Copy MOVE-1" });
  assert.equal(await copying.getByLabel("Title of the copy").inputValue(), "Install the firewall (copy)");
  await copying.getByLabel("Title of the copy").fill("Install the spare firewall");
  await picture("copy");
  await copying.getByRole("button", { name: "Copy" }).click();
  const copy = page.getByRole("complementary", { name: "MOVE-3 Install the spare firewall" });
  await copy.getByText("0 of 3").waitFor();
  await copy.getByRole("list", { name: "Contains" }).getByText("Run the cables").waitFor();
  await copy.getByText("copied this from MOVE-1 Install the firewall").waitFor();

  // Move the first one to Support, seeing beforehand what won't fit there.
  await page.goto(`${address}/p/MOVE/backlog?item=MOVE-1`);
  await panel.getByRole("button", { name: "More" }).click();
  await panel.getByRole("button", { name: "Move to another project" }).click();
  const moving = page.getByRole("dialog", { name: "Move MOVE-1 to another project" });
  await moving.getByLabel("Project").selectOption({ label: "SUP Support" });
  await moving.getByText("The label Network is left behind, as Support doesn't have it.").waitFor();
  await moving.getByText("Room (Server room) is left behind, as Support has nowhere for it.").waitFor();
  await picture("move");
  await moving.getByRole("button", { name: "Move" }).click();
  await page.waitForURL(`${address}/p/SUP/board?item=SUP-1`);
  const moved = page.getByRole("complementary", { name: "SUP-1 Install the firewall" });
  await moved.getByText("It arrives on Tuesday.").waitFor();
  await moved.getByText("moved this from MOVE-1 to SUP-1").waitFor();
  await moved.getByRole("list", { name: "Contains" }).getByText("SUP-2").waitFor();
  await picture("moved");

  // Old links go to the right place, from an address or from the text.
  await moved.getByRole("link", { name: "MOVE-2" }).click();
  await page.waitForURL(`${address}/p/SUP/board?item=SUP-2`);
  await page.goto(`${address}/p/MOVE/board?item=MOVE-1`);
  await page.waitForURL(`${address}/p/SUP/board?item=SUP-1`);
  await moved.waitFor();
  assert.equal((await call("POST", `/items/${story.id}/transfer`, { project_id: office, is_check: true })).key, "MOVE-1");
});
