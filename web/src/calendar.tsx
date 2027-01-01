// Dated work and milestones on a month calendar. Drag work to another day to change its dates.

import { type DragEvent, useCallback, useEffect, useRef, useState } from "react";
import { type Item, type Milestone, api, messageOf } from "./api";
import { MONTH, addDays, dayNumber, fromNumber, weekday } from "./days";
import { useFilters } from "./filters";
import { MilestoneForm } from "./milestone-form";
import { ItemIcon, useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { Problem, formatDate, formatShortDate, today } from "./ui";
import { holidayOn, hoursOn } from "./working-days";

const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
/** How many lines a week shows before it offers the rest. */
const LINES = 5;

/** Something on the calendar, from its first day to its last. Days are counted as in days.ts. */
interface Entry {
  first: number;
  last: number;
  item?: Item;
  milestone?: Milestone;
}

/** The part of an entry that falls in one week, and the line it is on. */
interface Piece {
  entry: Entry;
  /** From 0, for Monday, to 6. */
  from: number;
  to: number;
  line: number;
}

/** Fits a week's entries into as few lines as it can, so that none overlap. */
function arrange(entries: Entry[], monday: number): Piece[] {
  const lineEnds: number[] = [];
  return entries
    .filter((entry) => entry.first <= monday + 6 && entry.last >= monday)
    .map((entry) => {
      const from = Math.max(0, entry.first - monday);
      const to = Math.min(6, entry.last - monday);
      const free = lineEnds.findIndex((end) => end < from);
      const line = free < 0 ? lineEnds.length : free;
      lineEnds[line] = to;
      return { entry, from, to, line };
    });
}

/** The month some months after another, in the form 2027-01. */
function monthAfter(month: string, count: number): string {
  const [year = 0, number = 0] = month.split("-").map(Number);
  return new Date(Date.UTC(year, number - 1 + count, 1)).toISOString().slice(0, 7);
}

export function Calendar({ selected }: { selected: string }) {
  const { project, items, canEdit, stateOf, save } = useProject();
  const { bar, visible } = useFilters();
  const [milestones, setMilestones] = useState<Milestone[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<Milestone | "new" | null>(null);

  // `items` changes whenever the project reloads, which keeps this up to date too.
  const reload = useCallback(
    async () => setMilestones((await api<{ milestones: Milestone[] }>("GET", `/projects/${project.id}/timeline`)).milestones),
    [project.id],
  );
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, items]);
  if (!milestones) return <Problem message={problem} />;

  const month = /^\d{4}-(0[1-9]|1[0-2])$/.test(selected) ? selected : today().slice(0, 7);
  const firstDay = dayNumber(`${month}-01`);
  const lastDay = dayNumber(`${monthAfter(month, 1)}-01`) - 1;
  const mondays: number[] = [];
  for (let monday = firstDay - weekday(firstDay); monday <= lastDay; monday += 7) mondays.push(monday);

  const isFinished = (item: Item) => ["done", "cancelled"].includes(stateOf(item)?.category ?? "");
  const work = visible.flatMap((item): Entry[] => {
    const [start, end] = [item.start_date ?? item.due_date, item.due_date ?? item.start_date];
    return start && end ? [{ first: dayNumber(start), last: dayNumber(end), item }] : [];
  });
  // Milestones come first, then whatever began earliest, and the longest of those.
  const entries: Entry[] = [
    ...milestones.map((milestone) => ({ first: dayNumber(milestone.date), last: dayNumber(milestone.date), milestone })),
    ...work.sort((a, b) => a.first - b.first || b.last - a.last),
  ];
  const isEmpty = !entries.some((entry) => entry.first <= lastDay && entry.last >= firstDay);
  const undated = visible.filter((item) => !item.start_date && !item.due_date && !isFinished(item)).length;
  const show = (shown: string) => navigate(`/p/${project.key}/calendar/${shown}`);

  function moveWork(item: Item, days: number) {
    const moved = (day: string | null) => day && addDays(day, days);
    void save(item, { start_date: moved(item.start_date), due_date: moved(item.due_date) });
  }

  return (
    <div className="calendar-page">
      <div className="toolbar">{bar}</div>
      <div className="toolbar">
        <div className="segments" role="group" aria-label="Month">
          <button aria-label="Previous month" onClick={() => show(monthAfter(month, -1))}>
            ‹
          </button>
          <button onClick={() => show(today().slice(0, 7))}>Today</button>
          <button aria-label="Next month" onClick={() => show(monthAfter(month, 1))}>
            ›
          </button>
        </div>
        <h2 aria-live="polite">{MONTH.format(new Date(`${month}-01`))}</h2>
        {isEmpty && <span className="muted">Nothing has dates in this month.</span>}
        <span className="space" />
        {canEdit && <button onClick={() => setEditing("new")}>Add milestone</button>}
      </div>
      <div className="calendar-scroll">
        <div className="calendar">
          <div className="calendar-days" aria-hidden="true">
            {DAYS.map((name) => (
              <span key={name}>{name.slice(0, 3)}</span>
            ))}
          </div>
          {mondays.map((monday) => (
            <Week
              key={monday}
              monday={monday}
              month={month}
              pieces={arrange(entries, monday)}
              isFinished={isFinished}
              onMove={moveWork}
              onMilestone={setEditing}
            />
          ))}
        </div>
      </div>
      {undated > 0 && (
        <p className="muted">
          {undated === 1 ? "1 unfinished work item has" : `${undated} unfinished work items have`} no dates, so {undated === 1 ? "it isn't" : "they aren't"} shown
          here. Set dates on a work item, or schedule several at once on the <Link href={`/p/${project.key}/timeline`}>timeline</Link>.
        </p>
      )}
      {editing && <MilestoneForm milestone={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={reload} />}
    </div>
  );
}

/** The work item being dragged, and the day it was picked up by. Browsers hide what is dragged until the drop. */
let dragged: { item: Item; day: number } | null = null;

function Week(props: {
  monday: number;
  month: string;
  pieces: Piece[];
  isFinished: (item: Item) => boolean;
  onMove: (item: Item, days: number) => void;
  onMilestone: (milestone: Milestone) => void;
}) {
  const { monday, pieces } = props;
  const { project, canEdit } = useProject();
  const [isOpen, setOpen] = useState(false);
  /** The day that a drop would land on. */
  const [target, setTarget] = useState<number | null>(null);
  const box = useRef<HTMLDivElement>(null);

  const lines = Math.max(0, ...pieces.map((piece) => piece.line + 1));
  const isLong = lines > LINES;
  // One line makes way for the button that shows the rest.
  const shown = isLong && !isOpen ? pieces.filter((piece) => piece.line < LINES - 1) : pieces;
  const buttonRow = 2 + (isOpen ? lines : LINES - 1);
  const rows = 2 + (isLong ? buttonRow - 1 : lines);

  function dayAt(event: DragEvent): number {
    const { left, width } = box.current!.getBoundingClientRect();
    return monday + Math.min(6, Math.max(0, Math.floor(((event.clientX - left) / width) * 7)));
  }

  return (
    <div
      ref={box}
      className="calendar-week"
      role="group"
      aria-label={`Week of ${formatDate(fromNumber(monday))}`}
      onDragOver={(event) => {
        if (!dragged) return;
        event.preventDefault();
        setTarget(dayAt(event));
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setTarget(null);
      }}
      onDrop={(event) => {
        setTarget(null);
        if (!dragged) return;
        event.preventDefault();
        const days = dayAt(event) - dragged.day;
        if (days !== 0) props.onMove(dragged.item, days);
      }}
    >
      {DAYS.map((name, index) => {
        const day = fromNumber(monday + index);
        const holiday = holidayOn(project, monday + index);
        const classes = [
          "calendar-day",
          !day.startsWith(props.month) && "other-month",
          hoursOn(project, monday + index) === 0 && "not-worked",
          day === today() && "is-today",
          target === monday + index && "drop-here",
        ];
        return (
          <div key={name} className={classes.filter(Boolean).join(" ")} style={{ gridColumn: index + 1, gridRow: `1 / ${rows + 1}` }}>
            <span>{day.endsWith("-01") ? formatShortDate(day) : Number(day.slice(8))}</span>
            {holiday && (
              <span className="holiday" title={holiday.name}>
                {holiday.name}
              </span>
            )}
          </div>
        );
      })}
      {shown.map((piece) => {
        const { entry, from, to, line } = piece;
        const style = { gridColumn: `${from + 1} / ${to + 2}`, gridRow: line + 2 };
        const { item, milestone } = entry;
        if (milestone) {
          const words = `${milestone.name}, ${formatDate(milestone.date)}${milestone.is_reached ? ", reached" : ""}`;
          return (
            <button
              key={`milestone ${milestone.id}`}
              className={`calendar-milestone ${milestone.is_reached ? "reached" : ""}`}
              style={style}
              title={words}
              aria-label={`Milestone: ${words}`}
              disabled={!canEdit}
              onClick={() => props.onMilestone(milestone)}
            >
              <span className="diamond" /> <span className="title">{milestone.name}</span>
            </button>
          );
        }
        if (!item) return null;
        const isFinished = props.isFinished(item);
        const isLate = !isFinished && item.due_date !== null && item.due_date < today();
        const [start, end] = [fromNumber(entry.first), fromNumber(entry.last)];
        const dates = entry.first === entry.last ? formatDate(end) : `${formatShortDate(start)} to ${formatDate(end)}`;
        const classes = [
          "calendar-work",
          isFinished && "finished",
          isLate && "late",
          entry.first < monday + from && "from-before",
          entry.last > monday + to && "goes-on",
        ];
        return (
          <Link
            key={item.id}
            href={withItem(item.key)}
            className={classes.filter(Boolean).join(" ")}
            style={style}
            title={`${item.key} ${item.title}, ${dates}${isFinished ? ", finished" : isLate ? ", overdue" : ""}`}
            draggable={canEdit}
            onDragStart={(event) => {
              dragged = { item, day: dayAt(event) };
              event.dataTransfer.effectAllowed = "move";
              event.dataTransfer.setData("text/plain", `${item.key} ${item.title}`);
            }}
            onDragEnd={() => (dragged = null)}
          >
            <ItemIcon item={item} /> <span className="title">{item.title}</span>
          </Link>
        );
      })}
      {isLong &&
        (isOpen ? (
          <button className="quiet calendar-more" style={{ gridColumn: "1 / 8", gridRow: buttonRow }} onClick={() => setOpen(false)}>
            Show fewer
          </button>
        ) : (
          DAYS.map((name, index) => {
            const hidden = pieces.filter((piece) => piece.line >= LINES - 1 && piece.from <= index && piece.to >= index).length;
            return (
              hidden > 0 && (
                <button
                  key={`more ${name}`}
                  className="quiet calendar-more"
                  style={{ gridColumn: index + 1, gridRow: buttonRow }}
                  aria-label={`Show ${hidden} more on ${formatDate(fromNumber(monday + index))}`}
                  onClick={() => setOpen(true)}
                >
                  +{hidden} more
                </button>
              )
            );
          })
        ))}
    </div>
  );
}
