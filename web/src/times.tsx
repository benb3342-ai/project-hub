// How long each piece of finished work took: from when it was started (cycle time) or asked for (lead time).

import { useEffect, useState } from "react";
import { type Item, type Measure, type WorkTimes, api, messageOf } from "./api";
import { isNamed, marksUpTo, round, useWidth } from "./chart";
import { dayNumber, fromNumber } from "./days";
import { useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { Problem, count, formatShortDate, today } from "./ui";

const HEIGHT = 280;
const LEFT = 40;
const RIGHT = 16;
const TOP = 16;
const BOTTOM = 28;
const DAY = 86_400_000;

export const MEASURES: Record<Measure, { name: string; from: string }> = {
  cycle: { name: "Cycle time", from: "started" },
  lead: { name: "Lead time", from: "asked for" },
};

interface Finished {
  item: Item;
  /** The day it was finished, counted as in days.ts. */
  day: number;
  /** How many days it took. */
  took: number;
}

/** The time that this share of the work was finished within. The list must be sorted. */
function within(sorted: number[], share: number): number {
  return sorted[Math.max(0, Math.ceil(sorted.length * share) - 1)] ?? 0;
}

/** The middle value, or halfway between the middle two. The list must be sorted. */
const middleOf = (sorted: number[]) => ((sorted[Math.floor((sorted.length - 1) / 2)] ?? 0) + (sorted[Math.floor(sorted.length / 2)] ?? 0)) / 2;

/** A length of time in words, in hours when it is less than a day. */
function inWords(days: number): string {
  if (days >= 1) return count(round(days), "day");
  const hours = Math.round(days * 24);
  return hours === 0 ? "under an hour" : hours === 24 ? "1 day" : count(hours, "hour");
}

export function TimesChart({ days, teamId, measure }: { days: number; teamId: number | undefined; measure: Measure }) {
  // `items` changes whenever the project reloads, which keeps the chart up to date.
  const { project, items } = useProject();
  const [times, setTimes] = useState<WorkTimes[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [hovered, setHovered] = useState<Finished | null>(null);
  const [box, width] = useWidth();

  useEffect(() => {
    let current = true;
    api<WorkTimes[]>("GET", `/projects/${project.id}/times?days=${days}${teamId ? `&team_id=${teamId}` : ""}`).then(
      (loaded) => current && setTimes(loaded),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [project.id, days, teamId, items]);

  if (!times) return <Problem message={problem} />;
  const byId = new Map(items.map((item) => [item.id, item]));
  const finished = times.flatMap((work): Finished[] => {
    const item = byId.get(work.id);
    const start = measure === "cycle" ? work.started_at : work.asked_at;
    if (!item || !start) return [];
    return [{ item, day: dayNumber(work.finished_at.slice(0, 10)), took: (Date.parse(work.finished_at) - Date.parse(start)) / DAY }];
  });
  const unstarted = measure === "cycle" ? times.filter((work) => !work.started_at).length : 0;
  const note = unstarted > 0 && (
    <p className="muted">
      {unstarted === 1 ? "1 more work item was" : `${unstarted} more work items were`} finished without going through a column for work in progress, so{" "}
      {unstarted === 1 ? "it has" : "they have"} no cycle time.
    </p>
  );
  if (finished.length === 0) return note || <p className="muted">This chart appears once work is finished.</p>;

  const sorted = finished.map(({ took }) => took).sort((a, b) => a - b);
  const [middle, most] = [middleOf(sorted), within(sorted, 0.85)];
  // A newer project's chart begins with the first work it finished.
  const lastDay = Math.max(dayNumber(today()), ...finished.map(({ day }) => day));
  const firstDay = Math.min(lastDay - 1, ...finished.map(({ day }) => day));
  const length = lastDay - firstDay + 1;
  const marks = marksUpTo(Math.max(1, sorted.at(-1)!));
  const top = marks.at(-1)!;
  const x = (day: number) => LEFT + 8 + ((day - firstDay) * (width - LEFT - RIGHT - 8)) / (length - 1);
  const y = (value: number) => TOP + (1 - value / top) * (HEIGHT - TOP - BOTTOM);

  return (
    <figure className="burndown">
      <figcaption>
        <strong>{inWords(middle)}</strong>{" "}
        <span className="muted">
          is typical. 85% took {inWords(most)} or less, from {finished.length} finished.
        </span>
      </figcaption>
      <div className="chart" ref={box}>
        <svg
          viewBox={`0 0 ${width} ${HEIGHT}`}
          role="img"
          aria-label={`${MEASURES[measure].name} chart. ${inWords(middle)} is typical, and 85% took ${inWords(most)} or less. The figures are in the table below.`}
          onPointerLeave={() => setHovered(null)}
        >
          {marks.map((value) => (
            <g key={value}>
              <line className="grid" x1={LEFT} x2={width - RIGHT} y1={y(value)} y2={y(value)} />
              <text x={LEFT - 8} y={y(value) + 4} textAnchor="end">
                {value}
              </text>
            </g>
          ))}
          {Array.from(
            { length },
            (_, index) =>
              isNamed(index, length, width - LEFT - RIGHT) && (
                <text key={index} x={x(firstDay + index)} y={HEIGHT - 8} textAnchor="middle">
                  {formatShortDate(fromNumber(firstDay + index))}
                </text>
              ),
          )}
          <line className="typical" x1={LEFT} x2={width - RIGHT} y1={y(middle)} y2={y(middle)} />
          <line className="typical most" x1={LEFT} x2={width - RIGHT} y1={y(most)} y2={y(most)} />
          {finished.map((work) => (
            <g key={work.item.id} className="work-dot" onPointerEnter={() => setHovered(work)} onClick={() => navigate(withItem(work.item.key))}>
              <circle className="reach" cx={x(work.day)} cy={y(work.took)} r="11" />
              <circle className={hovered?.item.id === work.item.id ? "dot-mark pointed" : "dot-mark"} cx={x(work.day)} cy={y(work.took)} r="4.5" />
            </g>
          ))}
        </svg>
        {hovered && (
          <div className={x(hovered.day) > width / 2 ? "tooltip before" : "tooltip"} style={{ left: x(hovered.day) }}>
            <strong>{hovered.item.key}</strong>
            <div className="dot-title">{hovered.item.title}</div>
            <div>
              Took {inWords(hovered.took)}, finished {formatShortDate(fromNumber(hovered.day))}
            </div>
          </div>
        )}
      </div>
      <p className="legend">
        <span className="key-dot" /> Work item, by days taken <span className="key-line typical" /> Typical <span className="key-line typical most" /> 85%
      </p>
      {note}
      <details>
        <summary>Show the figures</summary>
        <div className="scroll-box">
          <table>
            <thead>
              <tr>
                <th>Work item</th>
                <th>Finished</th>
                <th className="number">{MEASURES[measure].name}</th>
              </tr>
            </thead>
            <tbody>
              {finished.toReversed().map(({ item, day, took }) => (
                <tr key={item.id}>
                  <td>
                    <Link href={withItem(item.key)}>{item.key}</Link> {item.title}
                  </td>
                  <td>{formatShortDate(fromNumber(day))}</td>
                  <td className="number">{inWords(took)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </figure>
  );
}
