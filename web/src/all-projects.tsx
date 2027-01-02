// Every project on one timeline, with arrows for what one waits for in another.

import { useEffect, useRef, useState } from "react";
import { type Dependency, type Milestone, type ProjectPlan, api, messageOf } from "./api";
import { typeOf } from "./choices";
import { dayNumber, weekday } from "./days";
import { Link } from "./router";
import { Dates, HEADER, ROW, ZOOMS, Zoom, type ZoomName } from "./timeline";
import { type Row, arrowBetween, buildRows } from "./timeline-rows";
import { TypeIcon } from "./type-icons";
import { Popover, Problem, count as countOf, formatDate, formatShortDate, today } from "./ui";

interface Plans {
  projects: ProjectPlan[];
  dependencies: Dependency[];
}

type Work = ProjectPlan["items"][number];

/** One line of the chart: a project, or a piece of its work. */
interface Line {
  project: ProjectPlan;
  /** Empty for the project itself. */
  row: Row<Work> | null;
  start: string | null;
  end: string | null;
}

export function AllProjects() {
  const [plans, setPlans] = useState<Plans | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [zoom, setZoom] = useState<ZoomName>("Weeks");
  const [opened, setOpened] = useState<ReadonlySet<number>>(new Set());
  const [hidden, setHidden] = useState<ReadonlySet<number>>(new Set());
  useEffect(() => void api<Plans>("GET", "/timeline").then(setPlans, (cause) => setProblem(messageOf(cause))), []);
  if (!plans) return <Problem message={problem} />;

  const shown = plans.projects.filter((project) => !hidden.has(project.id));
  const isAllOpen = shown.every((project) => opened.has(project.id));
  const lines = shown.flatMap((project): Line[] => {
    const rows = buildRows(project.items);
    const starts = rows.map((row) => row.start).sort();
    const ends = rows.map((row) => row.end).sort();
    const whole = { project, row: null, start: starts[0] ?? null, end: ends.at(-1) ?? null };
    return [whole, ...(opened.has(project.id) ? rows.map((row) => ({ project, row, start: row.start, end: row.end })) : [])];
  });
  const withChange = (set: ReadonlySet<number>, id: number, isIn: boolean) => new Set(isIn ? [...set, id] : [...set].filter((other) => other !== id));
  const clashes = new Set(plans.dependencies.filter((wait) => wait.is_clash).map((wait) => wait.item_id)).size;

  return (
    <div className="timeline-page">
      <div className="toolbar">
        <h1>All timelines</h1>
        <Zoom zoom={zoom} onChoose={setZoom} />
        {plans.projects.length > 1 && (
          <Popover label={hidden.size === 0 ? "Every project" : `${shown.length} of ${plans.projects.length} projects`} isActive={hidden.size > 0}>
            {() => (
              <div className="filter-choices">
                {plans.projects.map((project) => (
                  <label key={project.id} className="check">
                    <input
                      type="checkbox"
                      checked={!hidden.has(project.id)}
                      onChange={(event) => setHidden(withChange(hidden, project.id, !event.target.checked))}
                    />{" "}
                    {project.name}
                  </label>
                ))}
              </div>
            )}
          </Popover>
        )}
        {shown.length > 0 && (
          <button onClick={() => setOpened(new Set(isAllOpen ? [] : shown.map((project) => project.id)))}>{isAllOpen ? "Hide the work" : "Show the work"}</button>
        )}
      </div>
      {clashes > 0 && (
        <p className="notice" role="status">
          {countOf(clashes, "work item")} {clashes === 1 ? "is" : "are"} too early for the work {clashes === 1 ? "it waits" : "they wait"} for. Open the project's own
          timeline to move {clashes === 1 ? "it" : "them"}.
        </p>
      )}
      {shown.length === 0 ? (
        <p className="muted">There are no projects to show.</p>
      ) : (
        <Chart
          lines={lines}
          dependencies={plans.dependencies}
          dayWidth={ZOOMS[zoom]}
          opened={opened}
          onToggle={(id) => setOpened(withChange(opened, id, !opened.has(id)))}
        />
      )}
    </div>
  );
}

function Chart(props: { lines: Line[]; dependencies: Dependency[]; dayWidth: number; opened: ReadonlySet<number>; onToggle: (projectId: number) => void }) {
  const { lines, dayWidth } = props;
  const milestones = lines.flatMap((line) => (line.row ? [] : line.project.milestones));
  const dates = [today(), ...lines.flatMap((line) => [line.start, line.end]), ...milestones.map((milestone) => milestone.date)].filter((day) => day !== null).map(dayNumber);
  // Start on a Monday, with some space either side.
  const earliest = Math.min(...dates) - 7;
  const first = earliest - weekday(earliest);
  const count = Math.max(Math.max(...dates) - first + 21, Math.ceil(900 / dayWidth));
  const x = (day: string) => (dayNumber(day) - first) * dayWidth;
  const scroller = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (scroller.current) scroller.current.scrollLeft = (dayNumber(today()) - first) * dayWidth - 200;
  }, [dayWidth, first]);

  // Work in a project that is closed up is drawn on the project's own line, at the work's own dates.
  const placeOf = new Map<number, { left: number; right: number; middle: number; projectId: number; isOpen: boolean }>();
  const lineOf = new Map(lines.map((line, index) => [line.row?.item.id ?? `project ${line.project.id}`, index]));
  for (const line of lines.filter((option) => !option.row)) {
    for (const row of buildRows(line.project.items)) {
      const own = lineOf.get(row.item.id);
      const index = own ?? lineOf.get(`project ${line.project.id}`)!;
      placeOf.set(row.item.id, { left: x(row.start), right: x(row.end) + dayWidth, middle: (index + 0.5) * ROW, projectId: line.project.id, isOpen: own !== undefined });
    }
  }
  const arrows = props.dependencies.flatMap(({ item_id, waits_for_id, kind, is_clash }) => {
    const [to, from] = [placeOf.get(item_id), placeOf.get(waits_for_id)];
    // Links inside a project that is closed up would only clutter its line.
    if (!to || !from || (to.projectId === from.projectId && !to.isOpen)) return [];
    return [{ key: `${waits_for_id} ${item_id}`, ...arrowBetween(kind, from, to, ROW), look: is_clash ? "clash" : "" }];
  });
  const clashing = new Set(props.dependencies.filter((wait) => wait.is_clash).map((wait) => wait.item_id));
  const height = lines.length * ROW;

  return (
    <div className="timeline all-projects">
      <div className="timeline-names">
        <div style={{ height: HEADER }} />
        {lines.map(({ project, row }) =>
          row ? (
            <div key={row.item.id} className="timeline-name" style={{ paddingLeft: 32 + row.depth * 16 }}>
              <TypeIcon {...typeOf(row.item, project)} />
              <Link href={`/p/${project.key}/timeline?item=${row.item.key}`} title={`${row.item.key} ${row.item.title}`}>
                {row.item.title}
              </Link>
            </div>
          ) : (
            <div key={`project ${project.id}`} className="timeline-name whole">
              <button
                className="quiet"
                aria-expanded={props.opened.has(project.id)}
                aria-label={`${props.opened.has(project.id) ? "Hide" : "Show"} the work in ${project.name}`}
                onClick={() => props.onToggle(project.id)}
              >
                {props.opened.has(project.id) ? "▾" : "▸"}
              </button>
              <Link href={`/p/${project.key}/timeline`}>{project.name}</Link>
            </div>
          ),
        )}
      </div>
      <div className="timeline-scroll" ref={scroller}>
        <div className="timeline-chart" style={{ width: count * dayWidth, height: HEADER + height }}>
          <Dates first={first} count={count} dayWidth={dayWidth} />
          <div className="timeline-body" style={{ top: HEADER, height }}>
            <div className="today" title="Today" style={{ left: x(today()) }} />
            {lines.map((line, index) => {
              if (!line.start || !line.end) return null;
              const name = line.row?.item.title ?? line.project.name;
              const words = `${name}, ${formatShortDate(line.start)} to ${formatDate(line.end)}`;
              const look = line.row
                ? `${line.row.isSummary ? "summary" : ""} ${line.row.item.is_finished ? "finished" : ""} ${clashing.has(line.row.item.id) ? "clash" : ""}`
                : "whole";
              const href = line.row ? `/p/${line.project.key}/timeline?item=${line.row.item.key}` : `/p/${line.project.key}/timeline`;
              return (
                <Link
                  key={line.row?.item.id ?? `project ${line.project.id}`}
                  className={`bar ${look}`}
                  href={href}
                  title={words}
                  aria-label={words}
                  style={{ top: index * ROW + 7, left: x(line.start), width: (dayNumber(line.end) - dayNumber(line.start) + 1) * dayWidth }}
                />
              );
            })}
            {lines.map((line, index) => (line.row ? null : line.project.milestones.map((milestone) => <Diamond key={milestone.id} milestone={milestone} left={x(milestone.date) + dayWidth / 2} top={index * ROW} />)))}
            <svg width={count * dayWidth} height={height} aria-hidden="true">
              {arrows.map((arrow) => (
                <g key={arrow.key} className={arrow.look}>
                  <path className="arrow" d={arrow.line} />
                  <path className="arrow-tip" d={arrow.tip} />
                </g>
              ))}
            </svg>
          </div>
        </div>
      </div>
    </div>
  );
}

function Diamond({ milestone, left, top }: { milestone: Milestone; left: number; top: number }) {
  const words = `${milestone.name}, ${formatDate(milestone.date)}${milestone.is_reached ? ", reached" : ""}`;
  return <span className={milestone.is_reached ? "diamond reached" : "diamond"} role="img" aria-label={words} title={words} style={{ left: left - 6, top: top + 12 }} />;
}
