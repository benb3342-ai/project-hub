// How much each past sprint planned and finished, to help plan the next one.

import { useEffect, useState } from "react";
import { type SprintTotals, api, messageOf } from "./api";
import { marksUpTo, round, useWidth } from "./chart";
import { useProject } from "./project";
import { Problem, formatDate, formatShortDate } from "./ui";

const HEIGHT = 280;
const LEFT = 40;
const TOP = 24;
const BOTTOM = 44;
const BAR = 24;
/** The space between a sprint's two bars. */
const GAP = 2;
/** How many sprints the chart shows, and the least width that each needs. */
const MOST_SHOWN = 10;
const LEAST_BAND = 62;
/** How many of the latest sprints make up the average. */
const AVERAGED = 3;

interface Finished {
  id: number;
  name: string;
  dates: string;
  planned: number;
  finished: number;
}

export interface Velocity {
  unit: "points" | "items";
  /** Oldest first. */
  sprints: Finished[];
  /** What the latest sprints finished on average, and how many of them there were. */
  average: number;
  averaged: number;
}

export const amount = (value: number, unit: Velocity["unit"]) => `${round(value)} ${round(value) === 1 ? unit.slice(0, -1) : unit}`;

/** Uses points if the team has given any, and otherwise counts work items. */
function velocityOf(totals: SprintTotals[]): Velocity {
  const usePoints = totals.some((sprint) => sprint.planned_points > 0 || sprint.done_points > 0);
  const sprints = totals.map((sprint) => ({
    id: sprint.id,
    name: sprint.name,
    dates: `${formatShortDate(sprint.start_date)} to ${formatDate(sprint.end_date)}`,
    planned: usePoints ? sprint.planned_points : sprint.planned_items,
    finished: usePoints ? sprint.done_points : sprint.done_items,
  }));
  const latest = sprints.slice(-AVERAGED);
  const average = latest.reduce((sum, sprint) => sum + sprint.finished, 0) / Math.max(1, latest.length);
  return { unit: usePoints ? "points" : "items", sprints, average, averaged: latest.length };
}

/** One team's velocity, which is null until it has loaded. */
export function useVelocity(teamId: number | undefined) {
  const { project } = useProject();
  const [totals, setTotals] = useState<SprintTotals[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // These figures only change when a sprint is completed.
  const completed = project.sprints.filter((sprint) => sprint.status === "completed").length;
  useEffect(() => {
    let current = true;
    api<SprintTotals[]>("GET", `/projects/${project.id}/velocity`).then(
      (loaded) => current && setTotals(loaded),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [project.id, completed]);
  return { velocity: totals && velocityOf(totals.filter((sprint) => sprint.team_id === teamId)), problem };
}

/** One line for a sprint that is being planned: what the team usually finishes, and what this one holds. */
export function PlanningHint({ sprintId, teamId }: { sprintId: number; teamId: number }) {
  const { items, stateOf } = useProject();
  const { velocity } = useVelocity(teamId);
  if (!velocity || velocity.averaged === 0) return null;
  const { unit, average, averaged } = velocity;
  const work = items.filter(
    (item) => item.sprint_id === sprintId && !["epic", "feature"].includes(item.type) && stateOf(item)?.category !== "cancelled",
  );
  const held = unit === "points" ? work.reduce((sum, item) => sum + (item.points ?? 0), 0) : work.length;
  return (
    <p>
      This sprint holds <strong>{amount(held, unit)}</strong>. {averaged === 1 ? "The last sprint" : `On average, the last ${averaged} sprints`} finished{" "}
      <strong>{amount(average, unit)}</strong>.
    </p>
  );
}

export function VelocityScreen() {
  const [team, choice] = useTeam();
  return (
    <section>
      {choice}
      <TeamVelocity teamId={team?.id} />
    </section>
  );
}

/** Lets someone choose a team. Returns it, and the list to choose from if there are several. */
export function useTeam() {
  const { project } = useProject();
  const [chosenId, setChosenId] = useState<number | null>(null);
  const team = project.teams.find((option) => option.id === chosenId) ?? project.teams[0];
  const choice = project.teams.length > 1 && (
    <label>
      Team{" "}
      <select value={team?.id} onChange={(event) => setChosenId(Number(event.target.value))}>
        {project.teams.map((option) => (
          <option key={option.id} value={option.id}>
            {option.name}
          </option>
        ))}
      </select>
    </label>
  );
  return [team, choice] as const;
}

export function TeamVelocity({ teamId }: { teamId: number | undefined }) {
  const { velocity, problem } = useVelocity(teamId);
  if (!velocity) return <Problem message={problem} />;
  if (velocity.averaged === 0) return <p className="muted">The velocity chart appears once a sprint is completed.</p>;
  return <VelocityChart velocity={velocity} />;
}

/** A bar that stands on the axis, with its top corners rounded. */
function barPath(x: number, top: number, bottom: number): string {
  const curve = Math.min(4, bottom - top);
  return `M${x} ${bottom}V${top + curve}q0 ${-curve} ${curve} ${-curve}h${BAR - 2 * curve}q${curve} 0 ${curve} ${curve}V${bottom}z`;
}

function VelocityChart({ velocity: { unit, sprints, average, averaged } }: { velocity: Velocity }) {
  const [hovered, setHovered] = useState<number | null>(null);
  const [box, width] = useWidth();
  const shown = sprints.slice(-Math.min(MOST_SHOWN, Math.floor((width - LEFT) / LEAST_BAND)));
  const highest = Math.max(1, ...shown.map((sprint) => Math.max(sprint.planned, sprint.finished)));
  const marks = marksUpTo(highest);
  const top = marks.at(-1)!;
  // A few sprints sit together on the left, rather than far apart.
  const band = Math.min(120, (width - LEFT) / shown.length);
  const middle = (index: number) => LEFT + band * (index + 0.5);
  const y = (value: number) => TOP + (1 - value / top) * (HEIGHT - TOP - BOTTOM);
  const longest = Math.floor(band / 7);
  const pointed = hovered === null ? undefined : shown[hovered];

  return (
    <figure className="burndown">
      <figcaption>
        <strong>{amount(average, unit)} a sprint</strong>{" "}
        <span className="muted">{averaged === 1 ? "from the one sprint completed so far" : `on average over the last ${averaged} sprints`}</span>
      </figcaption>
      <div className="chart" ref={box}>
        <svg
          viewBox={`0 0 ${width} ${HEIGHT}`}
          role="img"
          aria-label={`Velocity chart. ${amount(average, unit)} finished a sprint on average. The figures are in the table below.`}
          onPointerLeave={() => setHovered(null)}
        >
          {marks.map((value) => (
            <g key={value}>
              <line className="grid" x1={LEFT} x2={width} y1={y(value)} y2={y(value)} />
              <text x={LEFT - 8} y={y(value) + 4} textAnchor="end">
                {value}
              </text>
            </g>
          ))}
          {shown.map((sprint, index) => (
            <g key={sprint.id} onPointerEnter={() => setHovered(index)}>
              <rect className={hovered === index ? "band pointed" : "band"} x={middle(index) - band / 2} y={TOP} width={band} height={HEIGHT - TOP} />
              {sprint.planned > 0 && <path className="planned" d={barPath(middle(index) - BAR - GAP / 2, y(sprint.planned), y(0))} />}
              {sprint.finished > 0 && <path className="finished" d={barPath(middle(index) + GAP / 2, y(sprint.finished), y(0))} />}
              <text className="value" x={middle(index) + GAP / 2 + BAR / 2} y={y(sprint.finished) - 6} textAnchor="middle">
                {round(sprint.finished)}
              </text>
              <text x={middle(index)} y={HEIGHT - 24} textAnchor="middle">
                {sprint.name.length > longest ? `${sprint.name.slice(0, longest - 1)}…` : sprint.name}
              </text>
            </g>
          ))}
        </svg>
        {pointed && hovered !== null && (
          <div className={hovered > shown.length / 2 && shown.length > 4 ? "tooltip before" : "tooltip"} style={{ left: `${(middle(hovered) / width) * 100}%` }}>
            <strong>{pointed.name}</strong>
            <div className="muted">{pointed.dates}</div>
            <div>Planned: {amount(pointed.planned, unit)}</div>
            <div>Finished: {amount(pointed.finished, unit)}</div>
          </div>
        )}
      </div>
      <p className="legend">
        <span className="key-block planned" /> Planned at the start <span className="key-block finished" /> Finished
      </p>
      <details>
        <summary>Show the figures{sprints.length > shown.length && " for every sprint"}</summary>
        <table>
          <thead>
            <tr>
              <th>Sprint</th>
              <th>Dates</th>
              <th className="number">Planned {unit}</th>
              <th className="number">Finished {unit}</th>
            </tr>
          </thead>
          <tbody>
            {sprints.toReversed().map((sprint) => (
              <tr key={sprint.id}>
                <td>{sprint.name}</td>
                <td>{sprint.dates}</td>
                <td className="number">{round(sprint.planned)}</td>
                <td className="number">{round(sprint.finished)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  );
}
