// The two lists to tick off on a work item: its acceptance criteria, and a checklist of things to do.

import { type ClipboardEvent, useState } from "react";
import { type ChecklistLine, type FullItem, type Item, type ListName, api } from "./api";
import { useProject } from "./project";
import { linesIn } from "./ui";

const LISTS: { name: ListName; title: string; start: string }[] = [
  { name: "criteria", title: "Acceptance criteria", start: "Add acceptance criteria" },
  { name: "checklist", title: "Checklist", start: "Add a checklist" },
];

/** How much is ticked off across both lists, or nothing if there is nothing to tick. */
export function TickedOff({ item }: { item: Pick<Item, "checks" | "checks_done"> }) {
  const { checks, checks_done } = item;
  if (checks === 0) return null;
  const words = `${checks_done} of ${checks} ticked off`;
  return (
    <span className={`ticked-off ${checks_done === checks ? "complete" : ""}`} title={words} role="img" aria-label={words}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <rect x="2" y="2" width="12" height="12" rx="2.5" />
        <path d="M5 8.2 7.2 10.4 11 6" />
      </svg>
      {checks_done}/{checks}
    </span>
  );
}

/** The lines of a list that someone typed or pasted, without the marks that started them. */
export const listLinesIn = (text: string) => linesIn(text).map((line) => line.replace(/^[-*+•☐☑] +(\[[ x]\] +)?/i, ""));

type Attempt = (action: () => Promise<unknown>) => Promise<void>;

/** `attempt` does something to the work item and then reloads it. */
export function Checklists({ item, attempt }: { item: FullItem; attempt: Attempt }) {
  const { canEdit } = useProject();
  const [started, setStarted] = useState<ListName | null>(null);
  const isShown = (name: ListName) => name === started || item.checklist_lines.some((line) => line.list === name);
  return (
    <>
      {LISTS.filter(({ name }) => isShown(name)).map(({ name, title }) => (
        <List
          key={name}
          title={title}
          lines={item.checklist_lines.filter((line) => line.list === name)}
          isNew={name === started}
          attempt={attempt}
          onAdd={(lines) => attempt(() => api("PATCH", `/items/${item.id}`, { [name]: lines }))}
        />
      ))}
      {canEdit && LISTS.some(({ name }) => !isShown(name)) && (
        <div className="start-lists">
          {LISTS.filter(({ name }) => !isShown(name)).map(({ name, start }) => (
            <button key={name} className="quiet" onClick={() => setStarted(name)}>
              + {start}
            </button>
          ))}
        </div>
      )}
    </>
  );
}

function List(props: { title: string; lines: ChecklistLine[]; isNew: boolean; attempt: Attempt; onAdd: (lines: string[]) => Promise<void> }) {
  const { title, lines, attempt } = props;
  const { canEdit } = useProject();
  const [text, setText] = useState("");
  const done = lines.filter((line) => line.is_done).length;

  /** Adds a whole list at once when someone pastes one, such as from an email. */
  function pasteSeveral(event: ClipboardEvent) {
    const pasted = listLinesIn(event.clipboardData.getData("text"));
    if (pasted.length < 2) return;
    event.preventDefault();
    void props.onAdd(pasted);
  }

  return (
    <section className="checklist" aria-label={title}>
      <div className="section-title">
        <h3>{title}</h3>
        {lines.length > 0 && (
          <>
            <span className="muted">
              {done} of {lines.length}
            </span>
            <progress value={done} max={lines.length} aria-label={`${title} ticked off`} />
          </>
        )}
      </div>
      <ul>
        {lines.map((line, index) => (
          <Line key={line.id} line={line} index={index} count={lines.length} attempt={attempt} />
        ))}
      </ul>
      {canEdit && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (!text.trim()) return;
            setText("");
            void props.onAdd([text]);
          }}
        >
          <input
            autoFocus={props.isNew}
            aria-label={`Add to ${title.toLowerCase()}`}
            placeholder="Type a line and press Enter, or paste several"
            maxLength={500}
            value={text}
            onChange={(event) => setText(event.target.value)}
            onPaste={pasteSeveral}
          />
        </form>
      )}
    </section>
  );
}

function Line({ line, index, count, attempt }: { line: ChecklistLine; index: number; count: number; attempt: Attempt }) {
  const { canEdit } = useProject();
  const [editing, setEditing] = useState(false);
  const change = (changes: { text?: string; is_done?: boolean; position?: number }) =>
    attempt(() => api("PATCH", `/checklist-lines/${line.id}`, changes));

  if (editing) {
    const finish = (text: string) => {
      setEditing(false);
      if (text.trim() && text.trim() !== line.text) void change({ text });
    };
    return (
      <li>
        <input
          autoFocus
          aria-label="Change this line"
          maxLength={500}
          defaultValue={line.text}
          onBlur={(event) => finish(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") finish(event.currentTarget.value);
            if (event.key !== "Escape") return;
            // Leaves the line as it was, rather than closing the work item.
            event.stopPropagation();
            setEditing(false);
          }}
        />
      </li>
    );
  }
  return (
    <li>
      <label className={line.is_done ? "done" : ""}>
        <input type="checkbox" checked={line.is_done} disabled={!canEdit} onChange={(event) => change({ is_done: event.target.checked })} />
        <span>{line.text}</span>
      </label>
      {canEdit && (
        <span className="line-actions">
          <button className="quiet" aria-label={`Edit ${line.text}`} onClick={() => setEditing(true)}>
            Edit
          </button>
          <button className="quiet" aria-label={`Move ${line.text} up`} disabled={index === 0} onClick={() => change({ position: index - 1 })}>
            ↑
          </button>
          <button
            className="quiet"
            aria-label={`Move ${line.text} down`}
            disabled={index === count - 1}
            onClick={() => change({ position: index + 1 })}
          >
            ↓
          </button>
          <button className="quiet" aria-label={`Delete ${line.text}`} onClick={() => attempt(() => api("DELETE", `/checklist-lines/${line.id}`))}>
            ✕
          </button>
        </span>
      )}
    </li>
  );
}
