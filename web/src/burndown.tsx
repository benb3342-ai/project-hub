// The sprint burndown: work remaining each day, against a steady pace.

import { useEffect, useState } from "react";
import { type Burndown, api, messageOf } from "./api";
import { useProject } from "./project";
import { Problem, formatDate, formatShortDate } from "./ui";

const WIDTH = 720;
const HEIGHT = 280;
const LEFT = 40;
const RIGHT = 90;
const TOP = 16;
const BOTTOM = 28;

interface Point {
  day: string;
  /** Unknown for days that haven't happened yet. */
  remaining: number | null;
  ideal: number;
}

function daysBetween(first: string, last: string): string[] {
  const days = [];
  for (const day = new Date(first); days.length < 400; day.setUTCDate(day.getUTCDate() + 1)) {
    const text = day.toISOString().slice(0, 10);
    if (text > last) break;
    days.push(text);
  }
  return days;
}

/** Uses points if any were given, and otherwise counts work items. */
export function pointsFor(data: Burndown): { unit: string; points: Point[] } {
  const recorded = data.days;
  const firstDay = recorded[0];
  const lastDay = recorded.at(-1);
  if (!firstDay || !lastDay || !data.start_date || !data.end_date) return { unit: "", points: [] };

  const usePoints = recorded.some((day) => day.total_points > 0);
  const total = (day: typeof firstDay) => (usePoints ? day.total_points : day.total_items);
  const left = (day: typeof firstDay) => total(day) - (usePoints ? day.done_points : day.done_items);

  // A sprint can be started early, or run past its end date.
  const lastKnown = data.status === "active" ? data.today : lastDay.day;
  const start = firstDay.day < data.start_date ? firstDay.day : data.start_date;
  const end = lastKnown > data.end_date ? lastKnown : data.end_date;
  const plannedDays = Math.max(1, daysBetween(data.start_date, data.end_date).length - 1);

  let remaining: number | null = null;
  const points = daysBetween(start, end).map((day) => {
    // Days with no changes keep the figure from the day before.
    const entry = recorded.find((candidate) => candidate.day === day);
    if (entry) remaining = left(entry);
    const elapsed = daysBetween(data.start_date!, day).length - 1;
    const ideal = total(firstDay) * (1 - Math.min(1, Math.max(0, elapsed / plannedDays)));
    return { day, remaining: day <= lastKnown ? remaining : null, ideal };
  });
  return { unit: usePoints ? "points" : "items", points };
}

const round = (value: number) => Math.round(value * 10) / 10;

export function BurndownChart({ sprintId }: { sprintId: number }) {
  // `items` changes whenever the project reloads, which keeps the chart up to date.
  const { items } = useProject();
  const [data, setData] = useState<Burndown | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [hovered, setHovered] = useState<number | null>(null);

  useEffect(() => {
    let current = true;
    api<Burndown>("GET", `/sprints/${sprintId}/burndown`).then(
      (loaded) => current && setData(loaded),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [sprintId, items]);

  if (!data) return <Problem message={problem} />;
  const { unit, points } = pointsFor(data);
  const known = points.filter((point) => point.remaining !== null);
  const latest = known.at(-1);
  if (!latest) return <p className="muted">There is nothing to chart for this sprint.</p>;

  const highest = Math.max(1, ...points.map((point) => Math.max(point.remaining ?? 0, point.ideal)));
  const step = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000].find((size) => highest / size <= 5) ?? Math.ceil(highest / 5);
  const top = Math.ceil(highest / step) * step;
  const x = (index: number) => LEFT + (index * (WIDTH - LEFT - RIGHT)) / Math.max(1, points.length - 1);
  const y = (value: number) => TOP + (1 - value / top) * (HEIGHT - TOP - BOTTOM);
  const line = (values: [number, number][]) => values.map(([index, value]) => `${x(index)},${y(value)}`).join(" ");
  const actual = points.flatMap((point, index): [number, number][] => (point.remaining === null ? [] : [[index, point.remaining]]));
  const [lastIndex, lastValue] = actual.at(-1)!;
  const dateEvery = Math.ceil(points.length / 7);
  const shown = hovered === null ? null : points[hovered];

  return (
    <figure className="burndown">
      <figcaption>
        <strong>
          {round(latest.remaining!)} {unit} left
        </strong>{" "}
        <span className="muted">as of {formatDate(latest.day)}</span>
      </figcaption>
      <div className="chart">
        <svg
          viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
          role="img"
          aria-label={`Burndown chart. ${round(latest.remaining!)} ${unit} left as of ${formatDate(latest.day)}. The daily figures are in the table below.`}
          onPointerMove={(event) => {
            const box = event.currentTarget.getBoundingClientRect();
            const position = ((event.clientX - box.left) / box.width) * WIDTH;
            const index = Math.round(((position - LEFT) / (WIDTH - LEFT - RIGHT)) * (points.length - 1));
            setHovered(Math.min(points.length - 1, Math.max(0, index)));
          }}
          onPointerLeave={() => setHovered(null)}
        >
          {Array.from({ length: Math.round(top / step) + 1 }, (_, index) => index * step).map((value) => (
            <g key={value}>
              <line className="grid" x1={LEFT} x2={WIDTH - RIGHT} y1={y(value)} y2={y(value)} />
              <text x={LEFT - 8} y={y(value) + 4} textAnchor="end">
                {value}
              </text>
            </g>
          ))}
          {points.map(
            (point, index) =>
              index % dateEvery === 0 && (
                <text key={point.day} x={x(index)} y={HEIGHT - 8} textAnchor="middle">
                  {formatShortDate(point.day)}
                </text>
              ),
          )}
          <polyline className="ideal" points={line(points.map((point, index) => [index, point.ideal]))} />
          <polyline className="actual" points={line(actual)} />
          <circle className="actual-end" cx={x(lastIndex)} cy={y(lastValue)} r="4" />
          {hovered !== null && <line className="crosshair" x1={x(hovered)} x2={x(hovered)} y1={TOP} y2={HEIGHT - BOTTOM} />}
        </svg>
        {shown && hovered !== null && (
          <div className="tooltip" style={{ left: `${(x(hovered) / WIDTH) * 100}%` }}>
            <strong>{formatDate(shown.day)}</strong>
            {shown.remaining !== null && <div>Remaining: {round(shown.remaining)}</div>}
            <div>Steady pace: {round(shown.ideal)}</div>
          </div>
        )}
      </div>
      <p className="legend">
        <span className="key-line actual" /> Remaining {unit} <span className="key-line ideal" /> Steady pace
      </p>
      <details>
        <summary>Show the daily figures</summary>
        <table>
          <thead>
            <tr>
              <th>Day</th>
              <th>Remaining {unit}</th>
              <th>Steady pace</th>
            </tr>
          </thead>
          <tbody>
            {known.map((point) => (
              <tr key={point.day}>
                <td>{formatDate(point.day)}</td>
                <td>{round(point.remaining!)}</td>
                <td>{round(point.ideal)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  );
}
