// The cumulative flow chart: how much work was in each column, day by day. A band that widens is where work piles up.

import { type CSSProperties, useEffect, useState } from "react";
import { type Flow, type State, api, messageOf } from "./api";
import { isNamed, marksUpTo, useWidth } from "./chart";
import { fromNumber } from "./days";
import { useProject } from "./project";
import { Problem, formatDate, formatShortDate } from "./ui";

const HEIGHT = 280;
const LEFT = 40;
/** Room for the columns' names, where the chart is wide enough to have them. */
const RIGHT = 110;
const WIDE = 560;
const TOP = 16;
const BOTTOM = 28;
/** The least height that a name fits beside. */
const LINE = 14;

interface Band {
  state: State;
  counts: number[];
  /** Where the top of the band is each day, counting from 0. */
  tops: number[];
  /** How dark it is, from 0 to 1. */
  shade: number;
}

/** Finished work is at the bottom, and the first column at the top. */
function bandsFor(flow: Flow, states: State[]): Band[] {
  const shown = states.filter((state) => flow.columns[state.id]).toReversed();
  let below: number[] = [];
  return shown.map((state, index) => {
    const counts = flow.columns[state.id]!;
    below = counts.map((count, day) => count + (below[day] ?? 0));
    return { state, counts, tops: below, shade: shown.length > 1 ? 1 - index / (shown.length - 1) : 1 };
  });
}

/** Says which column of work in progress has grown most, if any has. */
function growthIn(bands: Band[], firstDay: number) {
  const grown = bands
    .filter((band) => band.state.category === "in_progress")
    .map(({ state, counts }) => ({ name: state.name, from: counts[0]!, to: counts.at(-1)! }))
    .filter(({ from, to }) => to > from)
    .sort((a, b) => b.to - b.from - (a.to - a.from))[0];
  return grown ? `${grown.name} has grown from ${grown.from} to ${grown.to} since ${formatShortDate(fromNumber(firstDay))}` : "";
}

const shadeOf = ({ shade }: Band) => ({ "--shade": `${Math.round(shade * 100)}%` }) as CSSProperties;

export function FlowChart({ days, teamId }: { days: number; teamId: number | undefined }) {
  // `items` changes whenever the project reloads, which keeps the chart up to date.
  const { project, items } = useProject();
  const [flow, setFlow] = useState<Flow | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [hovered, setHovered] = useState<number | null>(null);
  const [box, width] = useWidth();

  useEffect(() => {
    let current = true;
    api<Flow>("GET", `/projects/${project.id}/flow?days=${days}${teamId ? `&team_id=${teamId}` : ""}`).then(
      (loaded) => current && setFlow(loaded),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [project.id, days, teamId, items]);

  if (!flow) return <Problem message={problem} />;
  const bands = bandsFor(flow, project.states);
  const length = bands[0]?.counts.length ?? 0;
  const highest = Math.max(0, ...(bands.at(-1)?.tops ?? []));
  if (highest === 0) return <p className="muted">There has been no work to chart in this time.</p>;

  const right = width > WIDE ? RIGHT : 12;
  const marks = marksUpTo(highest);
  const top = marks.at(-1)!;
  const x = (index: number) => LEFT + (index * (width - LEFT - right)) / (length - 1);
  const y = (value: number) => TOP + (1 - value / top) * (HEIGHT - TOP - BOTTOM);
  const line = (values: number[]) => values.map((value, index) => `${x(index)},${y(value)}`);
  const dayAt = (index: number) => fromNumber(flow.first_day + index);
  const inProgress = bands.filter((band) => band.state.category === "in_progress").reduce((sum, band) => sum + band.counts.at(-1)!, 0);
  // Some moments after a change of period, this can point past the end.
  const pointed = hovered !== null && hovered < length ? hovered : null;
  const downwards = bands.toReversed();

  return (
    <figure className="burndown">
      <figcaption>
        <strong>{inProgress} in progress</strong> <span className="muted">{growthIn(bands, flow.first_day)}</span>
      </figcaption>
      <div className="chart" ref={box}>
        <svg
          viewBox={`0 0 ${width} ${HEIGHT}`}
          role="img"
          aria-label={`Cumulative flow chart. ${inProgress} in progress. The daily figures are in the table below.`}
          onPointerMove={(event) => {
            const { left } = event.currentTarget.getBoundingClientRect();
            const index = Math.round(((event.clientX - left - LEFT) / (width - LEFT - right)) * (length - 1));
            setHovered(Math.min(length - 1, Math.max(0, index)));
          }}
          onPointerLeave={() => setHovered(null)}
        >
          {marks.map((value) => (
            <g key={value}>
              <line className="grid" x1={LEFT} x2={width - right} y1={y(value)} y2={y(value)} />
              <text x={LEFT - 8} y={y(value) + 4} textAnchor="end">
                {value}
              </text>
            </g>
          ))}
          {Array.from(
            { length },
            (_, index) =>
              isNamed(index, length, width - LEFT - right) && (
                <text key={index} x={x(index)} y={HEIGHT - 8} textAnchor="middle">
                  {formatShortDate(dayAt(index))}
                </text>
              ),
          )}
          {bands.map((band, index) => {
            const below = bands[index - 1]?.tops ?? band.tops.map(() => 0);
            const [height, middle] = [y(below.at(-1)!) - y(band.tops.at(-1)!), (y(below.at(-1)!) + y(band.tops.at(-1)!)) / 2];
            return (
              <g key={band.state.id}>
                <polygon className="flow-band" style={shadeOf(band)} points={[...line(band.tops), ...line(below).reverse()].join(" ")} />
                {right === RIGHT && height >= LINE && (
                  <text x={width - right + 8} y={middle + 4}>
                    {band.state.name.length > 16 ? `${band.state.name.slice(0, 15)}…` : band.state.name}
                  </text>
                )}
              </g>
            );
          })}
          {pointed !== null && <line className="crosshair" x1={x(pointed)} x2={x(pointed)} y1={TOP} y2={HEIGHT - BOTTOM} />}
        </svg>
        {pointed !== null && (
          <div className={x(pointed) > width / 2 ? "tooltip before" : "tooltip"} style={{ left: x(pointed) }}>
            <strong>{formatDate(dayAt(pointed))}</strong>
            {downwards.map((band) => (
              <div key={band.state.id}>
                {band.state.name}: {band.counts[pointed]}
              </div>
            ))}
          </div>
        )}
      </div>
      <ul className="legend flow-legend">
        {downwards.map((band) => (
          <li key={band.state.id}>
            <span className="key-block flow-key" style={shadeOf(band)} /> {band.state.name}
          </li>
        ))}
      </ul>
      <details>
        <summary>Show the daily figures</summary>
        <div className="scroll-box">
          <table>
            <thead>
              <tr>
                <th>Day</th>
                {downwards.map((band) => (
                  <th key={band.state.id} className="number">
                    {band.state.name}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {Array.from({ length }, (_, index) => length - 1 - index).map((index) => (
                <tr key={index}>
                  <td>{formatDate(dayAt(index))}</td>
                  {downwards.map((band) => (
                    <td key={band.state.id} className="number">
                      {band.counts[index]}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </figure>
  );
}
