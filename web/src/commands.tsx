// Things people can do from the keyboard: a menu of them, single keys for the most common, and a list of those keys.

import { useEffect, useRef, useState } from "react";
import { useMovingWords } from "./pick-up";
import { SearchDialog } from "./search";
import { Dialog } from "./ui";

export interface Command {
  name: string;
  /** What it's listed under. */
  group: string;
  /** The key that does it, or two to press one after the other, such as "g b". */
  keys?: string;
  /** Leaves it out of the menu until someone types part of its name. */
  isQuiet?: boolean;
  run: () => void;
}

/** What each part of the page offers at the moment. The newest is first, because it's what people are looking at. */
const offered: { current: Command[] }[] = [];

/** Offers some commands for as long as the component is on the page. */
export function useCommands(commands: Command[]) {
  const mine = useRef(commands);
  mine.current = commands;
  useEffect(() => {
    offered.unshift(mine);
    return () => void offered.splice(offered.indexOf(mine), 1);
  }, []);
}

export const allCommands = () => offered.flatMap((some) => some.current);

/** How long to wait for the second of two keys. */
const SECOND_KEY = 1500;

/** People who talk to their computer, or whose hands shake, can turn off the keys that work on their own. */
const areKeysOn = () => localStorage.getItem("single keys") !== "off";

const openMenu = new EventTarget();

/** Opens the menu, or the list of keys. */
export const open = (what: "menu" | "keys") => openMenu.dispatchEvent(new Event(what));

const isTyping = (element: Element | null) => element?.matches("input:not([type=checkbox], [type=radio]), textarea, select, [contenteditable]") ?? false;

/** Listens for keys, and shows the menu and the list of keys when they are asked for. */
export function CommandKeys() {
  const [shown, setShown] = useState<"menu" | "keys" | null>(null);
  const moving = useMovingWords();

  useEffect(() => {
    let first = { key: "", at: 0 };
    const onKey = (event: KeyboardEvent) => {
      const isHandled = event.defaultPrevented;
      const isMenuKey = (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "k";
      if (isMenuKey) event.preventDefault();
      if (isHandled || document.querySelector("dialog[open]")) return;
      if (isMenuKey) return setShown("menu");
      if (event.ctrlKey || event.metaKey || event.altKey || event.repeat || !areKeysOn() || isTyping(document.activeElement)) return;
      const commands = allCommands();
      const isSecond = Date.now() - first.at < SECOND_KEY;
      const found = (isSecond && commands.find(({ keys }) => keys === `${first.key} ${event.key}`)) || commands.find(({ keys }) => keys === event.key);
      first = found ? { key: "", at: 0 } : { key: event.key, at: Date.now() };
      if (!found) return;
      // Otherwise the key would also be typed into whatever opens.
      event.preventDefault();
      found.run();
    };
    const onMenu = () => setShown("menu");
    const onKeys = () => setShown("keys");
    window.addEventListener("keydown", onKey);
    openMenu.addEventListener("menu", onMenu);
    openMenu.addEventListener("keys", onKeys);
    return () => {
      window.removeEventListener("keydown", onKey);
      openMenu.removeEventListener("menu", onMenu);
      openMenu.removeEventListener("keys", onKeys);
    };
  }, []);

  return (
    <>
      <p id="how-to-move" hidden>
        Press Space to move it.
      </p>
      <p role="status" className={moving.startsWith("Moving") ? "moving" : "unseen"}>
        {moving}
      </p>
      {shown === "menu" && <SearchDialog commands={allCommands()} onClose={() => setShown(null)} />}
      {shown === "keys" && <KeyList onClose={() => setShown(null)} />}
    </>
  );
}

export function Keys({ keys }: { keys: string }) {
  return keys.split(" ").map((key, index) => (
    <span key={index}>
      {index > 0 && <span className="muted"> then </span>}
      <kbd>{key.length === 1 ? key.toUpperCase() : key}</kbd>
    </span>
  ));
}

function KeyList({ onClose }: { onClose: () => void }) {
  const commands = allCommands().filter(({ keys }) => keys);
  const groups = [...new Set(commands.map(({ group }) => group))];
  const lines: [string, [string, string][]][] = [
    ...groups.map((group): [string, [string, string][]] => [
      group,
      commands.filter((command) => command.group === group).map(({ name, keys }): [string, string] => [name, keys!]),
    ]),
    [
      "Cards on a board or backlog",
      [
        ["Go to another card", "Arrows"],
        ["Open it", "Enter"],
        ["Pick it up, and put it down", "Space"],
        ["Move it while it's picked up", "Arrows"],
        ["Leave it where it was", "Escape"],
      ],
    ],
  ];
  return (
    <Dialog title="Keyboard shortcuts" className="key-list" onClose={onClose}>
      <div className="key-groups">
        {lines.map(([group, keys]) => (
          <section key={group}>
            <h3>{group}</h3>
            <dl>
              {keys.map(([name, key]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  <dd>
                    <Keys keys={key} />
                  </dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
      <p className="muted">On a phone or tablet, hold your finger on a card for a moment to pick it up.</p>
      <label className="check">
        <input type="checkbox" defaultChecked={areKeysOn()} onChange={(event) => localStorage.setItem("single keys", event.target.checked ? "on" : "off")} />
        Use the keys that work on their own, such as C and G
      </label>
      <form method="dialog">
        <button autoFocus>Close</button>
      </form>
    </Dialog>
  );
}
