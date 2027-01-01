// The waterfall view: a bar for each dated work item, with dependencies and milestones.

import { type PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import { BaselineMenu, ComparisonSummary, useComparison } from "./baselines";
import { type Baseline, type Comparison, type CriticalPath, type Dependency, type Item, type Milestone, api, messageOf } from "./api";
import { MONTH, addDays, dayNumber, fromNumber, weekday } from "./days";
import { MilestoneForm } from "./milestone-form";
import { MilestoneList } from "./milestones";
import { ItemIcon, useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { Problem, count, formatDate, formatShortDate, today } from "./ui";
import { WorkloadScreen } from "./workload";
import { holidayOn, hoursOn } from "./working-days";

interface TimelineData {
  dependencies: Dependency[];
  milestones: Milestone[];
  critical_path: CriticalPath;
  baselines: Baseline[];
}

interface Row {
  item: Item;
  depth: number;
  start: string;
  end: string;
  /** True for an epic or feature with no dates of its own, drawn around what it contains. */
  isSummary: boolean;
}

const ROW = 36;
const HEADER = 48;
/** How wide a day is at each zoom level, in pixels. */
const ZOOMS = { Days: 32, Weeks: 13, Months: 5 };

/** Lists dated work in tree order, with each item under its parent. */
function buildRows(items: Item[]): Row[] {
  const known = new Set(items.map((item) => item.id));
  const childrenOf = Map.groupBy(items, (item) => (item.parent_id !== null && known.has(item.parent_id) ? item.parent_id : null));
  function visit(item: Item, depth: number): Row[] {
    const below = (childrenOf.get(item.id) ?? []).flatMap((child) => visit(child, depth + 1));
    const start = item.start_date ?? item.due_date;
    const end = item.due_date ?? item.start_date;
    if (start && end) return [{ item, depth, start, end, isSummary: false }, ...below];
    if (below.length === 0) return [];
    const starts = below.map((row) => row.start).sort();
    const ends = below.map((row) => row.end).sort();
    return [{ item, depth, start: starts[0]!, end: ends.at(-1)!, isSummary: true }, ...below];
  }
  return (childrenOf.get(null) ?? []).flatMap((item) => visit(item, 0));
}

/** The timeline itself, or another screen about when the work happens. */
export function Timeline({ screen }: { screen: string }) {
  const { project, canEdit } = useProject();
  // Viewers may be from outside the team, so they don't see who is away or how busy people are.
  if (!canEdit) return <Plan />;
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
      </nav>
      {isWorkload ? <WorkloadScreen /> : <Plan />}
    </>
  );
}

function Plan() {
  const { project, items, canEdit, stateOf, attempt } = useProject();
  const [data, setData] = useState<TimelineData | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [zoom, setZoom] = useState<keyof typeof ZOOMS>("Weeks");
  const [isCriticalShown, setCriticalShown] = useState(false);
  const [baselineId, setBaselineId] = useState<number | null>(null);
  const comparison = useComparison(baselineId, setProblem);
  const [milestone, setMilestone] = useState<Milestone | "new" | null>(null);

  // `items` changes whenever the project reloads, which keeps this up to date too.
  const reload = useCallback(async () => setData(await api("GET", `/projects/${project.id}/timeline`)), [project.id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, items]);
  if (!data) return <Problem message={problem} />;

  const isFinished = (item: Item) => ["done", "cancelled"].includes(stateOf(item)?.category ?? "");
  const rows = buildRows(items);
  const rowOf = new Map(rows.map((row, index) => [row.item.id, { ...row, index }]));
  const clashes = data.dependencies.filter(({ item_id, waits_for_id }) => {
    const [later, earlier] = [rowOf.get(item_id), rowOf.get(waits_for_id)];
    return later && earlier && !later.isSummary && !earlier.isSummary && !isFinished(later.item) && later.start <= earlier.end;
  });
  const clashing = new Set(clashes.map((clash) => clash.item_id));
  const baseline = data.baselines.find((option) => option.id === baselineId);
  const undated = items.filter((item) => !item.start_date && !item.due_date && !isFinished(item) && !["epic", "feature"].includes(item.type));

  return (
    <div className="timeline-page">
      <div className="toolbar">
        <div className="segments" role="group" aria-label="Zoom">
          {(Object.keys(ZOOMS) as (keyof typeof ZOOMS)[]).map((name) => (
            <button key={name} aria-pressed={zoom === name} onClick={() => setZoom(name)}>
              {name}
            </button>
          ))}
        </div>
        <button aria-pressed={isCriticalShown} className={isCriticalShown ? "in-use" : ""} onClick={() => setCriticalShown(!isCriticalShown)}>
          Critical path
        </button>
        <BaselineMenu baselines={data.baselines} chosen={baseline} onChoose={setBaselineId} onChanged={reload} />
        <span className="space" />
        {canEdit && <button onClick={() => setMilestone("new")}>Add milestone</button>}
      </div>
      <Problem message={problem} />
      {isCriticalShown && <CriticalNotice path={data.critical_path} hasLinks={data.dependencies.length > 0} />}
      {clashing.size > 0 && (
        <div className="notice" role="status">
          <span>
            {clashing.size === 1 ? "1 work item starts" : `${clashing.size} work items start`} before the work it waits for has finished.
          </span>
          {canEdit && (
            <button onClick={() => attempt(() => api("POST", `/projects/${project.id}/schedule`, {}))}>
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
          comparison={baseline ? comparison : null}
          isFinished={isFinished}
          onMilestone={(chosen) => canEdit && setMilestone(chosen)}
        />
      )}
      {baseline && comparison && <ComparisonSummary baseline={baseline} comparison={comparison} />}
      <MilestoneList onEdit={setMilestone} />
      {canEdit && undated.length > 0 && <Undated items={undated} />}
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
  comparison: Comparison | null;
  isFinished: (item: Item) => boolean;
  onMilestone: (milestone: Milestone) => void;
}) {
  const { rows, data, dayWidth, spare } = props;
  const planned = new Map(props.comparison?.items.map((saved) => [saved.item_id, saved]));
  const isCritical = (id: number) => (spare?.[id] ?? 1) <= 0;
  const { project } = useProject();
  const dates = [today(), ...rows.flatMap((row) => [row.start, row.end, ...datesIn(planned.get(row.item.id))]), ...data.milestones.map((milestone) => milestone.date)].map(dayNumber);
  // Start on a Monday, with some space either side.
  const earliest = Math.min(...dates) - 7;
  const first = earliest - weekday(earliest);
  const count = Math.max(Math.max(...dates) - first + 21, Math.ceil(900 / dayWidth));
  const x = (day: string) => (dayNumber(day) - first) * dayWidth;
  const days = Array.from({ length: count }, (_, index) => first + index);
  const months = days.filter((day, index) => index === 0 || fromNumber(day).endsWith("-01"));
  const scroller = useRef<HTMLDivElement>(null);
  // Open with today in view, however long ago the project began.
  useEffect(() => {
    if (scroller.current) scroller.current.scrollLeft = (dayNumber(today()) - first) * dayWidth - 200;
  }, [dayWidth, first]);
  const top = data.milestones.length > 0 ? 1 : 0;
  const height = (rows.length + top) * ROW;
  const rowOf = new Map(rows.map((row, index) => [row.item.id, { ...row, index }]));

  const arrows = data.dependencies.flatMap(({ item_id, waits_for_id }) => {
    const [to, from] = [rowOf.get(item_id), rowOf.get(waits_for_id)];
    if (!to || !from) return [];
    const startX = x(from.end) + dayWidth;
    const endX = x(to.start);
    const startY = (from.index + top + 0.5) * ROW;
    const endY = (to.index + top + 0.5) * ROW;
    const turn = startX + 6;
    const between = endY > startY ? endY - ROW / 2 : endY + ROW / 2;
    // Go straight across when there's room, and otherwise loop back between the rows.
    const path =
      endX - turn >= 6
        ? `M${startX} ${startY}H${turn}V${endY}H${endX - 2}`
        : `M${startX} ${startY}H${turn}V${between}H${endX - 10}V${endY}H${endX - 2}`;
    const isClash = props.clashing.has(item_id) && to.start <= from.end;
    const look = isClash ? "clash" : isCritical(item_id) && isCritical(waits_for_id) ? "critical" : "";
    return [{ key: `${waits_for_id} ${item_id}`, path, tip: `M${endX - 6} ${endY - 4}L${endX} ${endY}L${endX - 6} ${endY + 4}z`, look }];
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
          {months.map((day) => (
            <span key={day} className="month" style={{ left: (day - first) * dayWidth }}>
              {MONTH.format(new Date(fromNumber(day)))}
            </span>
          ))}
          {days.map((day) => {
            const isLabelled = dayWidth > 20 || (weekday(day) === 0 && dayWidth > 10);
            return isLabelled ? (
              <span key={day} className="day" style={{ left: (day - first) * dayWidth }}>
                {Number(fromNumber(day).slice(8))}
              </span>
            ) : null;
          })}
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
                  <path className="arrow" d={arrow.path} />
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
              />
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

const datesIn = (saved?: { start_date: string; due_date: string }) => (saved ? [saved.start_date, saved.due_date] : []);

/** Drag a bar to move it, or its right-hand end to change how long it lasts. */
function Bar(props: { row: Row; top: number; left: number; dayWidth: number; isFinished: boolean; isClash: boolean; spare: number | undefined }) {
  const { row, dayWidth } = props;
  const { canEdit, attempt } = useProject();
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
    void attempt(() => api("PATCH", `/items/${row.item.id}`, changes));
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
function Undated({ items }: { items: Item[] }) {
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
          onClick={() => attempt(() => api("POST", `/projects/${project.id}/schedule`, { item_ids: ids, from }))}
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
