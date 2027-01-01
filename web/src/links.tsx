// How one work item is connected to others: what it waits for, duplicates, was caused by and so on.

import { useState } from "react";
import { type FullItem, type LinkKind, type LinkedItem, api } from "./api";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";

const KIND_NAMES: Record<LinkKind, string> = {
  waits_for: "Waits for",
  blocks: "Holds up",
  relates_to: "Relates to",
  duplicates: "Duplicates",
  duplicated_by: "Duplicated by",
  caused_by: "Caused by",
  causes: "Caused",
};

/** Where the server keeps a link. Waiting for other work is kept apart, because it affects dates. */
function addressOf(item: FullItem, kind: LinkKind, otherId: number): string {
  if (kind === "waits_for") return `/items/${item.id}/waits-for/${otherId}`;
  if (kind === "blocks") return `/items/${otherId}/waits-for/${item.id}`;
  return `/items/${item.id}/links/${kind}/${otherId}`;
}

const linkedBy = (item: FullItem, kind: LinkKind): LinkedItem[] =>
  kind === "waits_for" || kind === "blocks" ? item[kind] : item.links.filter((link) => link.kind === kind);

/** `attempt` does something to the work item and then reloads it. */
export function Links({ item, attempt }: { item: FullItem; attempt: (action: () => Promise<unknown>) => Promise<void> }) {
  const { items, canEdit } = useProject();
  const [kind, setKind] = useState<LinkKind>("waits_for");
  const kinds = Object.keys(KIND_NAMES) as LinkKind[];
  const used = kinds.filter((option) => linkedBy(item, option).length > 0);
  const linked = new Set(linkedBy(item, kind).map((other) => other.id));
  const choices = items.filter((other) => other.id !== item.id && !linked.has(other.id));
  if (used.length === 0 && (!canEdit || items.length < 2)) return null;

  return (
    <>
      <h3>Links</h3>
      {used.map((option) => (
        <section key={option} className="link-group">
          <h4>{KIND_NAMES[option]}</h4>
          <ul className="rows linked" aria-label={KIND_NAMES[option]}>
            {linkedBy(item, option).map((other) => (
              <li key={other.id}>
                <Link className="row" href={withItem(other.key)}>
                  <ItemIcon item={other} />
                  <span className="key">{other.key}</span>
                  <span className="title">{other.title}</span>
                  <span className="tag">{other.state_name}</span>
                </Link>
                {canEdit && (
                  <button
                    className="quiet"
                    aria-label={`Remove link: ${KIND_NAMES[option]} ${other.title}`}
                    onClick={() => attempt(() => api("DELETE", addressOf(item, option, other.id)))}
                  >
                    ✕
                  </button>
                )}
              </li>
            ))}
          </ul>
        </section>
      ))}
      {canEdit && items.length > 1 && (
        <div className="add-link">
          <select aria-label="Kind of link" value={kind} onChange={(event) => setKind(event.target.value as LinkKind)}>
            {kinds.map((option) => (
              <option key={option} value={option}>
                {KIND_NAMES[option]}
              </option>
            ))}
          </select>
          <select
            aria-label="Work to link to"
            value=""
            onChange={(event) => attempt(() => api("PUT", addressOf(item, kind, Number(event.target.value))))}
          >
            <option value="">Choose work to link to</option>
            {choices.map((other) => (
              <option key={other.id} value={other.id}>
                {other.key} {other.title}
              </option>
            ))}
          </select>
        </div>
      )}
    </>
  );
}
