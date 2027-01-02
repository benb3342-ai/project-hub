// The weekly timesheet: type the hours you worked on each thing, each day, on one page.

import { type KeyboardEvent, useCallback, useEffect, useRef, useState } from "react";
import { type DaysOff, type Holiday, type ProjectSummary, api, messageOf } from "./api";
import { addDays, dayNumber, weekday } from "./days";
import { Link } from "./router";
import { type Approval, WeekApproval } from "./time-approval";
import { TypeIcon, type TypeLook } from "./type-icons";
import { Problem, addressOf, formatDate, formatShortDate, today } from "./ui";

interface Work extends TypeLook {
  id: number;
  key: string;
  title: string;
  project_name: string;
}

interface SheetItem extends Work {
  state_name: string;
  /** Whether the person can still record time on it. */
  is_open: boolean;
  days: { day: string; hours: number; notes: string | null }[];
}

interface Sheet {
  monday: string;
  approval: Approval;
  items: SheetItem[];
  holidays: Holiday[];
  days_off: DaysOff[];
}

const WEEK = 7;
const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });
const WEEKDAY = new Intl.DateTimeFormat("en-GB", { weekday: "short", timeZone: "UTC" });

const mondayOf = (day: string) => addDays(day, -weekday(dayNumber(day)));

/** Reads hours typed as 1.5, 1,5, 1:30 or 1h 30m. Returns nothing if it can't. */
export function readHours(text: string): number | null {
  const typed = text.trim().toLowerCase().replace(",", ".");
  if (typed === "") return 0;
  if (/^(\d+\.?\d*|\.\d+)$/.test(typed)) return Number(typed);
  const parts = /^(\d+):([0-5]\d)$/.exec(typed) ?? /^(?=.)(?:(\d+(?:\.\d+)?)\s*h)?\s*(?:(\d+)\s*m)?$/.exec(typed);
  return parts ? Number(parts[1] ?? 0) + Number(parts[2] ?? 0) / 60 : null;
}

export function Timesheet({ projects }: { projects: ProjectSummary[] }) {
  const [monday, setMonday] = useState(() => mondayOf(today()));
  const [sheet, setSheet] = useState<Sheet | null>(null);
  /** Work the person has added to a week that has no time on it yet. */
  const [added, setAdded] = useState<Record<string, SheetItem[]>>({});
  const [problem, setProblem] = useState<string | null>(null);
  const table = useRef<HTMLTableElement>(null);
  const wanted = useRef(monday);
  wanted.current = monday;

  const reload = useCallback(async () => {
    const loaded = await api<Sheet>("GET", `/timesheet?day=${monday}`);
    // Someone pressing the arrows quickly can have moved on before this arrives.
    if (wanted.current === monday) setSheet(loaded);
  }, [monday]);
  useEffect(() => {
    const refresh = () => void reload().catch((cause) => setProblem(messageOf(cause)));
    refresh();
    window.addEventListener("time-recorded", refresh);
    return () => window.removeEventListener("time-recorded", refresh);
  }, [reload]);

  const days = Array.from({ length: WEEK }, (_, index) => addDays(monday, index));
  const loaded = sheet?.monday === monday ? sheet : null;
  const items = loaded ? [...loaded.items, ...(added[monday] ?? []).filter((item) => !loaded.items.some((other) => other.id === item.id))] : [];
  const isLocked = loaded?.approval.status === "waiting" || loaded?.approval.status === "approved";
  const hoursOn = (item: SheetItem, day: string) => item.days.find((entry) => entry.day === day)?.hours ?? 0;
  const sum = (entries: number[]) => entries.reduce((total, hours) => total + hours, 0);
  const nameOfDayOff = (day: string) => {
    const covers = (entry: { start_date: string; end_date: string }) => entry.start_date <= day && day <= entry.end_date;
    const off = loaded?.days_off.find(covers);
    return loaded?.holidays.find(covers)?.name ?? (off ? (off.is_half ? "Half day off" : "Day off") : null);
  };

  async function save(item: SheetItem, day: string, hours: number) {
    setProblem(null);
    try {
      await api("PUT", `/items/${item.id}/time/${day}`, { hours });
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await reload().catch(() => {});
  }

  /** Moves between rows, as in a spreadsheet. Tab already moves along them. */
  function press(event: KeyboardEvent<HTMLInputElement>) {
    const step = { ArrowUp: -1, ArrowDown: 1, Enter: 1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const inputs = [...table.current!.querySelectorAll<HTMLInputElement>(`input[data-day="${event.currentTarget.dataset.day}"]`)];
    const next = inputs[inputs.indexOf(event.currentTarget) + step];
    if (next) next.select();
    else event.currentTarget.blur();
  }

  return (
    <>
      <div className="toolbar">
        <button aria-label="Week before" onClick={() => setMonday(addDays(monday, -WEEK))}>
          ←
        </button>
        <h2>
          {formatShortDate(monday)} to {formatDate(days.at(-1)!)}
        </h2>
        <button aria-label="Week after" onClick={() => setMonday(addDays(monday, WEEK))}>
          →
        </button>
        {monday !== mondayOf(today()) && <button onClick={() => setMonday(mondayOf(today()))}>This week</button>}
      </div>
      <Problem message={problem} />
      {loaded && (
        <WeekApproval monday={monday} approval={loaded.approval} hours={sum(loaded.items.flatMap((item) => item.days.map((entry) => entry.hours)))} onChanged={reload} />
      )}
      {loaded && (
        <div className="table-scroll">
          <table className="lines timesheet" ref={table}>
            <thead>
              <tr>
                <th>Work</th>
                {days.map((day) => (
                  <th key={day} className={`number ${day === today() ? "is-today" : ""}`}>
                    {WEEKDAY.format(new Date(day))} {formatShortDate(day)}
                    {nameOfDayOff(day) && <div className="muted">{nameOfDayOff(day)}</div>}
                  </th>
                ))}
                <th className="number">Total</th>
              </tr>
            </thead>
            <tbody>
              {items.map((item) => (
                <tr key={item.id}>
                  <td className="task">
                    <TypeIcon {...item} /> <Link href={addressOf(item.key)}>{item.key}</Link> {item.title}
                    <div className="muted">
                      {item.project_name}, {item.state_name}
                      {!item.is_open && ". You can only look at this project now."}
                    </div>
                  </td>
                  {days.map((day) => {
                    const entry = item.days.find((other) => other.day === day);
                    return (
                      <td key={day} className="number">
                        <HoursBox
                          key={entry?.hours ?? 0}
                          label={`${item.key}, ${WEEKDAY.format(new Date(day))} ${formatShortDate(day)}`}
                          day={day}
                          hours={entry?.hours ?? 0}
                          notes={entry?.notes ?? undefined}
                          isOpen={item.is_open && !isLocked}
                          onKeyDown={press}
                          onSave={(hours) => save(item, day, hours)}
                        />
                      </td>
                    );
                  })}
                  <td className="number">{number.format(sum(item.days.map((entry) => entry.hours)))}</td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr className="sum">
                <th scope="row">Total</th>
                {days.map((day) => (
                  <td key={day} className="number">
                    {number.format(sum(items.map((item) => hoursOn(item, day))))}
                  </td>
                ))}
                <td className="number" aria-label="Total for the week">
                  {number.format(sum(items.flatMap((item) => item.days.map((entry) => entry.hours))))}
                </td>
              </tr>
            </tfoot>
          </table>
        </div>
      )}
      {loaded && items.length === 0 && <p className="muted">Nothing here yet. Find the work you did below, and type your hours.</p>}
      {loaded && !isLocked && (
        <AddWork
          projects={projects}
          shown={items}
          onAdd={(work) => setAdded((all) => ({ ...all, [monday]: [...(all[monday] ?? []), { ...work, is_open: true, days: [] }] }))}
        />
      )}
      <p className="muted explanation">
        Type hours as 1.5 or 1:30. They save when you move on. Work in progress that is assigned to you is listed already, and so is unfinished work from
        the week before.
      </p>
    </>
  );
}

function HoursBox(props: {
  label: string;
  day: string;
  hours: number;
  notes: string | undefined;
  isOpen: boolean;
  onKeyDown: (event: KeyboardEvent<HTMLInputElement>) => void;
  onSave: (hours: number) => void;
}) {
  const shown = props.hours ? number.format(props.hours) : "";
  const [text, setText] = useState(shown);
  const [isWrong, setWrong] = useState(false);

  function leave() {
    if (text === shown) return setWrong(false);
    const hours = readHours(text);
    const isFine = hours !== null && hours <= 24;
    setWrong(!isFine);
    if (isFine) props.onSave(Math.round(hours * 100) / 100);
  }

  return (
    <input
      inputMode="decimal"
      autoComplete="off"
      aria-label={props.label}
      aria-invalid={isWrong}
      title={isWrong ? "Type hours as 1.5 or 1:30, up to 24." : props.notes}
      data-day={props.day}
      disabled={!props.isOpen}
      value={text}
      onChange={(event) => setText(event.target.value)}
      onFocus={(event) => event.target.select()}
      onKeyDown={props.onKeyDown}
      onBlur={leave}
    />
  );
}

/** Finds work in any project the person can change, to add a row for it. */
function AddWork({ projects, shown, onAdd }: { projects: ProjectSummary[]; shown: SheetItem[]; onAdd: (item: Work & { state_name: string }) => void }) {
  const [text, setText] = useState("");
  const [found, setFound] = useState<(Work & { state_name: string })[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    if (!text.trim()) {
      setFound(null);
      return;
    }
    let isCurrent = true;
    const timer = setTimeout(async () => {
      try {
        const { items } = await api<{ items: (Work & { state_name: string })[] }>("GET", `/search?q=${encodeURIComponent(text)}`);
        if (isCurrent) setFound(items);
      } catch (cause) {
        if (isCurrent) setProblem(messageOf(cause));
      }
    }, 200);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [text]);

  const canRecord = (item: Work) => projects.some((project) => item.key.startsWith(`${project.key}-`) && project.role !== "viewer" && !project.is_archived);
  const offered = found?.filter((item) => canRecord(item) && !shown.some((other) => other.id === item.id)).slice(0, 8);
  return (
    <div className="add-to-sheet">
      <input type="search" aria-label="Add work to the timesheet" placeholder="Add work: type its number or words from its title" value={text} onChange={(event) => setText(event.target.value)} />
      <Problem message={problem} />
      {offered && (
        <ul className="rows">
          {offered.length === 0 && <li className="empty-row muted">No other work matches.</li>}
          {offered.map((item) => (
            <li key={item.id}>
              <button
                className="row quiet"
                onClick={() => {
                  onAdd(item);
                  setText("");
                }}
              >
                <TypeIcon {...item} />
                <span className="key">{item.key}</span>
                <span className="title">{item.title}</span>
                <span className="muted">{item.project_name}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
