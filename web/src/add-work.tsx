// Adding work at the bottom of a board column.

import { useEffect, useRef, useState } from "react";
import { type Start, isLarge, startOfTitle, startsIn } from "./choices";
import { asksFor } from "./filter-rules";
import { useProject } from "./project";
import { StartSelect } from "./templates";

export function AddWork(props: {
  column: string;
  /** How many cards are above this. */
  count: number;
  sprint?: string;
  /** Says whether it worked. */
  onAdd: (title: string, start: Start) => Promise<boolean>;
}) {
  const { project, filters } = useProject();
  const starts = startsIn(project).filter((option) => !isLarge(option));
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const [picked, setPicked] = useState("");
  const form = useRef<HTMLFormElement>(null);
  // Start on a type that the filters show.
  const start = starts.find((option) => option.key === picked) ?? starts.find((option) => asksFor(filters, "type", option.key)) ?? starts[0]!;
  const blank = startOfTitle(start);

  // Each new card pushes the box down, so keep it in view for the next one.
  useEffect(() => {
    if (form.current?.contains(document.activeElement)) form.current.scrollIntoView({ block: "nearest" });
  }, [props.count, open]);

  if (!open) {
    return (
      <li className="add-work">
        <button className="quiet" aria-label={`Add work to ${props.column}`} onClick={() => setOpen(true)}>
          + Add work
        </button>
      </li>
    );
  }
  return (
    <li className="add-work">
      <form
        ref={form}
        onSubmit={async (event) => {
          event.preventDefault();
          if (!title.trim()) return;
          setTitle(blank);
          // Give the title back if it wasn't saved, unless they've started on the next one.
          if (!(await props.onAdd(title, start))) setTitle((current) => (current === blank ? title : current));
        }}
        onKeyDown={(event) => {
          if (event.key !== "Escape") return;
          event.stopPropagation();
          setTitle(blank);
          setOpen(false);
        }}
        onBlur={(event) => {
          if ((title === blank || !title.trim()) && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
        }}
      >
        <input
          autoFocus
          aria-label={`Title of new work in ${props.column}`}
          placeholder="Type a title, then press Enter"
          maxLength={300}
          value={title}
          onChange={(event) => setTitle(event.target.value)}
        />
        <StartSelect
          label="Type of new work"
          starts={starts}
          value={start}
          onChoose={(next) => {
            setPicked(next.key);
            if (title === blank) setTitle(startOfTitle(next));
          }}
        />
        {props.sprint && <small>Goes into {props.sprint}</small>}
      </form>
    </li>
  );
}
