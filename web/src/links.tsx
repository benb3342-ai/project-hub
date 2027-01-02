// How one work item is connected to others: what it waits for, duplicates, was caused by and so on.

import { useState } from "react";
import { type FullItem, type LinkKind, type LinkedItem, type Timing, type WaitingItem, api } from "./api";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { Field, Form, Popover, count, textFrom } from "./ui";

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

const isIn = (key: string, project: string) => key.startsWith(`${project}-`);
/** Work in this project opens beside what is on the screen, and other work opens in its own project. */
const linkTo = (key: string, project: string) => (isIn(key, project) ? withItem(key) : `/p/${key.slice(0, key.lastIndexOf("-"))}/board?item=${key}`);

const linkedBy = (item: FullItem, kind: LinkKind): LinkedItem[] =>
  kind === "waits_for" || kind === "blocks" ? item[kind] : item.links.filter((link) => link.kind === kind);

/** Says when one piece of work can happen, given another. `other` is how to refer to that one. */
function timingWords({ timing, gap }: { timing: Timing; gap: number }, other: string): string {
  const days = count(Math.abs(gap), "working day");
  const verb = timing === "finish_finish" ? "finish" : "start";
  const event = timing === "start_start" ? "starts" : "finishes";
  if (gap > 0) return `Can ${verb} ${days} after ${other} ${event}`;
  if (gap < 0) return `Can ${verb} ${days} before ${other} ${event}`;
  return timing === "finish_start" ? `Can start after ${other} finishes` : `Can ${verb} when ${other} ${event}`;
}

/** Changes how one piece of work waits for another. */
function TimingChoice({ item, kind, other, attempt }: { item: FullItem; kind: LinkKind; other: WaitingItem; attempt: (action: () => Promise<unknown>) => Promise<void> }) {
  const words = timingWords(other, kind === "waits_for" ? "it" : "this");
  return (
    <Popover label={words} isActive={other.timing !== "finish_start" || other.gap !== 0}>
      {(close) => (
        <Form
          submit="Save"
          onSubmit={async (data) => {
            await attempt(() => api("PUT", addressOf(item, kind, other.id), { kind: textFrom(data, "timing"), gap: Number(data.get("gap")) || 0 }));
            close();
          }}
        >
          <Field label="Timing">
            <select name="timing" defaultValue={other.timing}>
              <option value="finish_start">One after the other</option>
              <option value="start_start">Start together</option>
              <option value="finish_finish">Finish together</option>
            </select>
          </Field>
          <Field label="Gap in working days" hint="Below zero, they can overlap by that many.">
            <input name="gap" type="number" step="1" min="-250" max="250" defaultValue={other.gap} />
          </Field>
        </Form>
      )}
    </Popover>
  );
}

/** Finds work in another project by its number, such as HR-12. */
function OtherProject({ onAdd, onCancel }: { onAdd: (id: number) => Promise<void>; onCancel: () => void }) {
  return (
    <Form
      className="inline-form"
      submit="Link"
      onCancel={onCancel}
      onSubmit={async (data) => {
        const found = await api<FullItem>("GET", `/items/by-key/${encodeURIComponent(textFrom(data, "key"))}`);
        await onAdd(found.id);
      }}
    >
      <input name="key" required autoFocus aria-label="Number in the other project" placeholder="Its number, such as HR-12" />
    </Form>
  );
}

/** `attempt` does something to the work item and then reloads it. */
export function Links({ item, attempt }: { item: FullItem; attempt: (action: () => Promise<unknown>) => Promise<void> }) {
  const { project, items, projects, canEdit } = useProject();
  const [kind, setKind] = useState<LinkKind>("waits_for");
  const [isElsewhere, setElsewhere] = useState(false);
  const kinds = Object.keys(KIND_NAMES) as LinkKind[];
  const used = kinds.filter((option) => linkedBy(item, option).length > 0);
  const linked = new Set(linkedBy(item, kind).map((other) => other.id));
  const choices = items.filter((other) => other.id !== item.id && !linked.has(other.id));
  // Waiting is the only kind of link that reaches other projects, and this project's own work does the waiting.
  const canReach = kind === "waits_for" && projects.length > 1;
  const canAdd = canEdit && (items.length > 1 || projects.length > 1);
  if (used.length === 0 && !canAdd) return null;

  return (
    <>
      <h3>Links</h3>
      {used.map((option) => (
        <section key={option} className="link-group">
          <h4>{KIND_NAMES[option]}</h4>
          <ul className="rows linked" aria-label={KIND_NAMES[option]}>
            {linkedBy(item, option).map((other) => (
              <li key={other.id}>
                <Link className="row" href={linkTo(other.key, project.key)}>
                  {isIn(other.key, project.key) && <ItemIcon item={other} />}
                  <span className="key">{other.key}</span>
                  <span className="title">{other.title}</span>
                  <span className="tag">{other.state_name}</span>
                </Link>
                {"timing" in other && (canEdit ? <TimingChoice item={item} kind={option} other={other as WaitingItem} attempt={attempt} /> : <span className="muted">{timingWords(other as WaitingItem, option === "waits_for" ? "it" : "this")}</span>)}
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
      {canAdd && (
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
            onChange={(event) =>
              event.target.value === "elsewhere" ? setElsewhere(true) : attempt(() => api("PUT", addressOf(item, kind, Number(event.target.value))))
            }
          >
            <option value="">Choose work to link to</option>
            {canReach && <option value="elsewhere">Work in another project…</option>}
            {choices.map((other) => (
              <option key={other.id} value={other.id}>
                {other.key} {other.title}
              </option>
            ))}
          </select>
        </div>
      )}
      {canReach && isElsewhere && (
        <OtherProject
          onCancel={() => setElsewhere(false)}
          onAdd={async (id) => {
            await attempt(() => api("PUT", addressOf(item, "waits_for", id)));
            setElsewhere(false);
          }}
        />
      )}
    </>
  );
}
