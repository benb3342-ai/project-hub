// Saves work items and the time recorded on them as files for Excel.

import { useState } from "react";
import { type Item, download } from "./api";
import { useProject } from "./project";
import { Popover, today } from "./ui";

/** Offers the work items that are on the screen, in the order they are shown. */
export function ExportMenu({ items }: { items: Item[] }) {
  const { project, attempt } = useProject();
  const [busy, setBusy] = useState(false);
  const hasTime = items.some((item) => item.hours_spent > 0);

  async function save(what: "items" | "time", name: string) {
    setBusy(true);
    const item_ids = items.map((item) => item.id);
    await attempt(() => download(`/projects/${project.id}/${what}/export`, { item_ids }, `${project.key} ${name} ${today()}.csv`));
    setBusy(false);
  }

  return (
    <Popover label="Export">
      {(close) => {
        const choice = (what: "items" | "time", name: string, title: string, isOffered: boolean) => (
          <li>
            <button
              className="quiet"
              disabled={busy || !isOffered}
              onClick={() => {
                close();
                void save(what, name);
              }}
            >
              {title}
            </button>
          </li>
        );
        return (
          <>
            <ul className="menu">
              {choice("items", "work items", `${items.length} work ${items.length === 1 ? "item" : "items"}`, items.length > 0)}
              {choice("time", "recorded time", "Time recorded on them", hasTime)}
            </ul>
            <small className="muted">Saves what the filters show, as a CSV file for Excel.</small>
          </>
        );
      }}
    </Popover>
  );
}
