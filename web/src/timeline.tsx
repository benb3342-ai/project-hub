// The waterfall view: a bar for each dated work item, with dependencies and milestones.

import { type PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import { BaselineMenu, ComparisonSummary, useComparison } from "./baselines";
import { type Comparison, type CriticalPath, type Item, type Milestone, api, messageOf } from "./api";
import { MONTH, addDays, dayNumber, fromNumber, weekday } from "./days";
import { MilestoneForm } from "./milestone-form";
import { MilestoneList } from "./milestones";
import { ItemIcon, useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { Problem, count, formatDate, formatShortDate, today } from "./ui";
import { type Row, type TimelineData, arrowBetween, buildRows } from "./timeline-rows";
import { PrintTimeline } from "./timeline-print";
import { WhatIfChanges, WhatIfMenu, WhatIfNotice } from "./what-if";
import { WorkloadScreen } from "./workload";
import { holidayOn, hoursOn } from "./working-days";

export const ROW = 36;
export const HEADER = 48;
/** How wide a day is at each zoom level, in pixels. */
export const ZOOMS = { Days: 32, Weeks: 13, Months: 5 };

export type ZoomName = keyof typeof ZOOMS;

export function Zoom({ zoom, onChoose }: { zoom: ZoomName; onChoose: (zoom: ZoomName) => void }) {
  return (
    <div className="segments" role="group" aria-label="Zoom">
      {(Object.keys(ZOOMS) as ZoomName[]).map((name) => (
        <button key={name} aria-pressed={zoom === name} onClick={() => onChoose(name)}>
          {name}
        </button>
      ))}
    </div>
  );
}

/** The timeline itself, or another screen about when the work happens. */
export function Timeline({ screen, detail }: { screen: string; detail: string }) {
  const { project, canEdit } = useProject();
  if (screen === "print") return <PrintTimeline />;
  // Viewers may be from outside the team, so they don't see who is away or how busy people are.
  if (!canEdit) return <Plan planId={null} />;
  const isWorkload = screen === "workload";
  return (
    <>
      <nav className="tabs sprint-screens" aria-label="Timeline">
        <Link href={`/p/${project.key}/timeline`} aria-current={isWorkload ? undefined : "page"}>
          Timeline
        </Link>
        <Link href={`/p/${project.key}/timeline/workload`} aria-current={isWorkload ? "page" : undefined}>
          Workload
        </Link>
        <Link href="/timeline">All projects</Link>
      </nav>
      {isWorkload ? <WorkloadScreen /> : <Plan key={detail} planId={screen === "what-if" ? Number(detail) || null : null} />}
    </>
  );
}

/** The real plan, or a what-if plan, which looks the same but keeps its changes to itself. */
function Plan({ planId }: { planId: number | null }) {
  const { project, items: realItems, canEdit, stateOf, attempt } = useProject();
  const [data, setData] = useState<TimelineData | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [zoom, setZoom] = useState<ZoomName>("Weeks");
  const [isCriticalShown, setCriticalShown] = useState(false);
  const [baselineId, setBaselineId] = useState<number | null>(null);
  const comparison = useComparison(baselineId, setProblem);
  const [milestone, setMilestone] = useState<Milestone | "new" | null>(null);

  // `items` changes whenever the project reloads, which keeps this up to date too.
  const reload = useCallback(async () => setData(await api("GET", `/projects/${project.id}/timeline${planId ? `?plan=${planId}` : ""}`)), [project.id, planId]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, realItems]);
  if (!data) return <Problem message={problem} />;

  const tried = new Map(data.what_if?.changes.map((change) => [change.item_id, change]));
  const items = realItems.map((item) => {
    const change = tried.get(item.id);
    return change ? { ...item, start_date: change.start_date, due_date: change.due_date } : item;
  });

  const isFinished = (item: Item) => ["done", "cancelled"].includes(stateOf(item)?.category ?? "");
  const rows = buildRows(items);
  const clashes = data.dependencies.filter((wait) => wait.is_clash);
  const clashing = new Set(clashes.map((clash) => clash.item_id));
  const baseline = data.baselines.find((option) => option.id === baselineId);
  const undated = items.filter((item) => !item.start_date && !item.due_date && !isFinished(item) && !["epic", "feature"].includes(item.type));

  return (
    <div className="timeline-page">
      <div className="toolbar">
        <Zoom zoom={zoom} onChoose={setZoom} />
        <button aria-pressed={isCriticalShown} className={isCriticalShown ? "in-use" : ""} onClick={() => setCriticalShown(!isCriticalShown)}>
          Critical path
        </button>
        <WhatIfMenu plans={data.what_if_plans} chosen={data.what_if} />
        {!data.what_if && <BaselineMenu baselines={data.baselines} chosen={baseline} onChoose={setBaselineId} onChanged={reload} />}
        <span className="space" />
        {!data.what_if && (
          <Link className="button" href={`/p/${project.key}/timeline/print`}>
            Print or save
          </Link>
        )}
        {canEdit && !data.what_if && <button onClick={() => setMilestone("new")}>Add milestone</button>}
      </div>
      <Problem message={problem} />
      {data.what_if && <WhatIfNotice plan={data.what_if} plans={data.what_if_plans} end={data.critical_path.end} />}
      {isCriticalShown && <CriticalNotice path={data.critical_path} hasLinks={data.dependencies.length > 0} />}
      {clashing.size > 0 && (
        <div className="notice" role="status">
          <span>
            {clashing.size === 1 ? "1 work item is too early for the work it waits for." : `${clashing.size} work items are too early for the work they wait for.`}
          </span>
          {canEdit && (
            <button onClick={() => attempt(() => api("POST", `/projects/${project.id}/schedule`, { plan_id: planId }))}>
              Move {clashing.size === 1 ? "it" : "them"} later
            </button>
          )}
        </div>
      )}
      {rows.length === 0 && data.milestones.length === 0 ? (
        <p className="muted">Nothing has dates yet. Schedule some work below, or set dates on a work item.</p>
      ) : (
        <Chart
          rows={rows}
          data={data}
          dayWidth={ZOOMS[zoom]}
          clashing={clashing}
          spare={isCriticalShown ? data.critical_path.spare : null}
          before={data.what_if ? realDates(realItems, tried) : baseline && comparison ? comparison.items : []}
          onMove={(item, dates) => attempt(() => (planId ? api("PUT", `/what-if-plans/${planId}/items/${item.id}`, dates) : api("PATCH", `/items/${item.id}`, dates)))}
          isFinished={isFinished}
          onMilestone={(chosen) => canEdit && setMilestone(chosen)}
        />
      )}
      {data.what_if && <WhatIfChanges plan={data.what_if} />}
      {baseline && comparison && <ComparisonSummary baseline={baseline} comparison={comparison} />}
      <MilestoneList onEdit={setMilestone} />
      {canEdit && undated.length > 0 && <Undated items={undated} planId={planId} />}
      {milestone && (
        <MilestoneForm milestone={milestone === "new" ? null : milestone} onClose={() => setMilestone(null)} onSaved={reload} />
      )}
    </div>
  );
}

/** Says what decides when the plan ends. */
function CriticalNotice({ path, hasLinks }: { path: CriticalPath; hasLinks: boolean }) {
  const critical = Object.values(path.spare).filter((spare) => spare <= 0).length;
  return (
    <p className="notice" role="status">
      {path.end === null ? (
        "There is no unfinished work with dates, so nothing can delay the plan."
      ) : (
        <span>
          Unfinished work ends on <strong>{formatDate(path.end)}</strong>. {critical === 1 ? "The highlighted work item decides" : `The ${critical} highlighted work items decide`}{" "}
          that, so any delay there moves the end.{" "}
          {!hasLinks && "Nothing waits for anything else yet. Link work that does, and the whole chain will show. "}
          Point at other bars to see how long they can slip.
        </span>
      )}
    </p>
  );
}

function Chart(props: {
  rows: Row[];
  data: TimelineData;
  dayWidth: number;
  clashing: Set<number>;
  /** How many working days each work item can slip, while the critical path is showing. */
  spare: Record<string, number> | null;
  /** The dates that work had before, in a baseline or the real plan, drawn as a thin line below each bar. */
  before: Before[];
  onMove: (item: Item, dates: { start_date: string; due_date: string }) => Promise<void>;
  isFinished: (item: Item) => boolean;
  onMilestone: (milestone: Milestone) => void;
}) {
  const { rows, data, dayWidth, spare } = props;
  const planned = new Map(props.before.map((saved) => [saved.item_id, saved]));
  const isCritical = (id: number) => (spare?.[id] ?? 1) <= 0;
  const { project } = useProject();
  const dates = [today(), ...rows.flatMap((row) => [row.start, row.end, ...datesIn(planned.get(row.item.id))]), ...data.milestones.map((milestone) => milestone.date)].map(dayNumber);
  // Start on a Monday, with some space either side.
  const earliest = Math.min(...dates) - 7;
  const first = earliest - weekday(earliest);
  const count = Math.max(Math.max(...dates) - first + 21, Math.ceil(900 / dayWidth));
  const x = (day: string) => (dayNumber(day) - first) * dayWidth;
  const days = Array.from({ length: count }, (_, index) => first + index);
  const scroller = useRef<HTMLDivElement>(null);
  // Open with today in view, however long ago the project began.
  useEffect(() => {
    if (scroller.current) scroller.current.scrollLeft = (dayNumber(today()) - first) * dayWidth - 200;
  }, [dayWidth, first]);
  const top = data.milestones.length > 0 ? 1 : 0;
  const height = (rows.length + top) * ROW;
  const rowOf = new Map(rows.map((row, index) => [row.item.id, { ...row, index }]));

  const arrows = data.dependencies.flatMap(({ item_id, waits_for_id, kind, is_clash }) => {
    const [to, from] = [rowOf.get(item_id), rowOf.get(waits_for_id)];
    if (!to || !from) return [];
    const place = (row: typeof to) => ({ left: x(row.start), right: x(row.end) + dayWidth, middle: (row.index + top + 0.5) * ROW });
    const look = is_clash ? "clash" : isCritical(item_id) && isCritical(waits_for_id) ? "critical" : "";
    return [{ key: `${waits_for_id} ${item_id}`, ...arrowBetween(kind, place(from), place(to), ROW), look }];
  });

  return (
    <div className={`timeline ${spare ? "shows-critical" : ""}`}>
      <div className="timeline-names">
        <div style={{ height: HEADER }} />
        {top > 0 && <div className="timeline-name">Milestones</div>}
        {rows.map(({ item, depth }) => (
          <div key={item.id} className="timeline-name" style={{ paddingLeft: 8 + depth * 16 }}>
            <ItemIcon item={item} />
            <Link href={withItem(item.key)} title={`${item.key} ${item.title}`}>
              {item.title}
            </Link>
          </div>
        ))}
      </div>
      <div className="timeline-scroll" ref={scroller}>
        <div className="timeline-chart" style={{ width: count * dayWidth, height: HEADER + height }}>
          <Dates first={first} count={count} dayWidth={dayWidth} />
          <div className="timeline-body" style={{ top: HEADER, height }}>
            {days.map((day) =>
              hoursOn(project, day) === 0 ? (
                <div key={day} className="day-off" title={holidayOn(project, day)?.name} style={{ left: (day - first) * dayWidth, width: dayWidth }} />
              ) : null,
            )}
            <div className="today" title="Today" style={{ left: x(today()) }} />
            <svg width={count * dayWidth} height={height} aria-hidden="true">
              {arrows.map((arrow) => (
                <g key={arrow.key} className={arrow.look}>
                  <path className="arrow" d={arrow.line} />
                  <path className="arrow-tip" d={arrow.tip} />
                </g>
              ))}
            </svg>
            {data.milestones.map((milestone) => (
              <button
                key={milestone.id}
                className={`milestone ${milestone.is_reached ? "reached" : ""}`}
                style={{ left: x(milestone.date) + dayWidth / 2 }}
                title={`${milestone.name}, ${formatDate(milestone.date)}${milestone.is_reached ? ", reached" : ""}`}
                onClick={() => props.onMilestone(milestone)}
              >
                <span className="diamond" /> {milestone.name}
              </button>
            ))}
            {rows.map((row, index) => {
              const saved = planned.get(row.item.id);
              return saved ? (
                <div
                  key={row.item.id}
                  className="planned-bar"
                  title={`Planned: ${formatShortDate(saved.start_date)} to ${formatDate(saved.due_date)}`}
                  style={{
                    top: (index + top) * ROW + 30,
                    left: x(saved.start_date),
                    width: (dayNumber(saved.due_date) - dayNumber(saved.start_date) + 1) * dayWidth,
                  }}
                />
              ) : null;
            })}
            {rows.map((row, index) => (
              <Bar
                key={`${row.item.id} ${row.start} ${row.end}`}
                row={row}
                top={(index + top) * ROW}
                left={x(row.start)}
                dayWidth={dayWidth}
                isFinished={props.isFinished(row.item)}
                isClash={props.clashing.has(row.item.id)}
                spare={spare?.[row.item.id]}
                onMove={props.onMove}
              />
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

/** The months and days along the top, from the day numbered `first`. */
export function Dates({ first, count, dayWidth }: { first: number; count: number; dayWidth: number }) {
  const days = Array.from({ length: count }, (_, index) => first + index);
  const months = days.filter((day, index) => index === 0 || fromNumber(day).endsWith("-01"));
  const isLabelled = (day: number) => dayWidth > 20 || (weekday(day) === 0 && dayWidth > 10);
  return (
    <>
      {months.map((day) => (
        <span key={day} className="month" style={{ left: (day - first) * dayWidth }}>
          {MONTH.format(new Date(fromNumber(day)))}
        </span>
      ))}
      {days.filter(isLabelled).map((day) => (
        <span key={day} className="day" style={{ left: (day - first) * dayWidth }}>
          {Number(fromNumber(day).slice(8))}
        </span>
      ))}
    </>
  );
}

type Before = Pick<Comparison["items"][number], "item_id" | "start_date" | "due_date">;

/** The real dates of work that a what-if plan moves. */
const realDates = (items: Item[], tried: ReadonlyMap<number, unknown>): Before[] =>
  items.flatMap((item) => {
    const [start, due] = [item.start_date ?? item.due_date, item.due_date ?? item.start_date];
    return tried.has(item.id) && start && due ? [{ item_id: item.id, start_date: start, due_date: due }] : [];
  });

const datesIn = (saved?: { start_date: string; due_date: string }) => (saved ? [saved.start_date, saved.due_date] : []);

/** Drag a bar to move it, or its right-hand end to change how long it lasts. */
function Bar(props: { row: Row; top: number; left: number; dayWidth: number; isFinished: boolean; isClash: boolean; spare: number | undefined; onMove: (item: Item, dates: { start_date: string; due_date: string }) => Promise<void> }) {
  const { row, dayWidth } = props;
  const { canEdit } = useProject();
  const [drag, setDrag] = useState<{ from: number; days: number; isResize: boolean } | null>(null);
  const length = dayNumber(row.end) - dayNumber(row.start) + 1;
  const canDrag = canEdit && !row.isSummary;
  const shift = drag && !drag.isResize ? drag.days : 0;
  const extra = drag?.isResize ? Math.max(drag.days, 1 - length) : 0;

  function begin(event: PointerEvent<HTMLElement>) {
    if (!canDrag || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    setDrag({ from: event.clientX, days: 0, isResize: (event.target as Element).classList.contains("handle") });
  }

  function finish() {
    setDrag(null);
    if (!drag) return;
    if (shift === 0 && extra === 0) {
      if (!drag.isResize) navigate(withItem(row.item.key));
      return;
    }
    const changes = drag.isResize
      ? { start_date: row.start, due_date: addDays(row.end, extra) }
      : { start_date: addDays(row.start, shift), due_date: addDays(row.end, shift) };
    void props.onMove(row.item, changes);
  }

  const start = addDays(row.start, shift);
  const end = addDays(row.end, shift + extra);
  const isCritical = props.spare !== undefined && props.spare <= 0;
  const spareWords = isCritical ? ", on the critical path" : `, can slip ${count(props.spare ?? 0, "working day")}`;
  const words = `${row.item.title}, ${formatShortDate(start)} to ${formatDate(end)}${props.spare === undefined ? "" : spareWords}`;
  return (
    <button
      className={`bar ${row.isSummary ? "summary" : ""} ${props.isFinished ? "finished" : ""} ${props.isClash ? "clash" : ""} ${isCritical ? "critical" : ""}`}
      style={{ top: props.top + 7, left: props.left + shift * dayWidth, width: (length + extra) * dayWidth, cursor: canDrag ? "grab" : "pointer" }}
      title={words}
      aria-label={words}
      onPointerDown={begin}
      onPointerMove={(event) => drag && setDrag({ ...drag, days: Math.round((event.clientX - drag.from) / dayWidth) })}
      onPointerUp={finish}
      onPointerCancel={() => setDrag(null)}
      // A mouse click is handled when the pointer lifts; this catches the keyboard, and bars that can't be dragged.
      onClick={(event) => (event.detail === 0 || !canDrag) && navigate(withItem(row.item.key))}
    >
      {drag && (shift !== 0 || extra !== 0) && (
        <span className="bar-dates">
          {formatShortDate(start)} to {formatShortDate(end)}
        </span>
      )}
      {canDrag && <span className="handle" />}
    </button>
  );
}

/** Work with no dates yet, ready to be laid out from its hours. */
function Undated({ items, planId }: { items: Item[]; planId: number | null }) {
  const { project, attempt } = useProject();
  const [chosen, setChosen] = useState<Set<number>>(new Set());
  const [from, setFrom] = useState(today());
  // Forget anything that has since been given dates.
  const ids = items.filter((item) => chosen.has(item.id)).map((item) => item.id);
  const everything = ids.length === items.length;

  return (
    <section className="undated">
      <h2>Not scheduled ({items.length})</h2>
      <p className="muted">
        Dates come from each item's hours and the project's working hours, after any work it waits for. They leave out holidays, and the
        days off of whoever has the work. Items with no hours get one day.
      </p>
      <div className="toolbar">
        <label>
          <input type="checkbox" checked={everything} onChange={() => setChosen(new Set(everything ? [] : items.map((item) => item.id)))} /> Choose all
        </label>
        <label>
          Start from <input type="date" value={from} onChange={(event) => setFrom(event.target.value)} />
        </label>
        <button
          className="primary"
          disabled={ids.length === 0 || !from}
          onClick={() => attempt(() => api("POST", `/projects/${project.id}/schedule`, { item_ids: ids, from, plan_id: planId }))}
        >
          Schedule {ids.length > 0 ? ids.length : ""}
        </button>
      </div>
      <ul className="rows">
        {items.map((item) => (
          <li key={item.id} className="row">
            <input
              type="checkbox"
              aria-label={`Choose ${item.title}`}
              checked={chosen.has(item.id)}
              onChange={(event) => {
                const next = new Set(chosen);
                if (event.target.checked) next.add(item.id);
                else next.delete(item.id);
                setChosen(next);
              }}
            />
            <ItemIcon item={item} />
            <span className="key">{item.key}</span>
            <Link className="title" href={withItem(item.key)}>
              {item.title}
            </Link>
            <span className="muted">{item.hours === null ? "No hours" : `${item.hours} hours`}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
