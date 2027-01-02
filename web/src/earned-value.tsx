// Earned value: what an estimate's work has cost, against what it was planned to cost by now.

import { useEffect, useState } from "react";
import { type Baseline, type Named, api, messageOf } from "./api";
import { isNamed, marksUpTo, useWidth } from "./chart";
import { useProject } from "./project";
import { Link, withItem } from "./router";
import { Problem, formatDate, formatShortDate, useMoney } from "./ui";

/** Money is in hundredths. Figures that would divide by nothing are empty. */
interface Figures {
  budget: number;
  planned: number;
  earned: number;
  actual: number;
  schedule_variance: number;
  cost_variance: number;
  schedule_index: number | null;
  cost_index: number | null;
  at_end: number | null;
  to_go: number | null;
  variance_at_end: number | null;
  index_needed: number | null;
}

interface Point {
  day: string;
  planned: number;
  /** Empty for days that haven't happened yet. */
  earned: number | null;
  actual: number | null;
}

interface EarnedValue extends Named {
  day: string;
  figures: Figures;
  lines: {
    id: number;
    task: string;
    item_key: string | null;
    start_date: string | null;
    due_date: string | null;
    budget: number;
    /** From 0 to 1. */
    done: number;
    planned: number | null;
    earned: number;
    actual: number;
  }[];
  points: Point[];
  without_dates: number;
  without_price: number;
  baselines: Baseline[];
}

const METHODS = {
  hours: "The hours recorded, out of what it is likely to take",
  half: "Half when it starts, the rest when it finishes",
  finished: "Nothing until it finishes",
};

const LINES = [
  { name: "planned", title: "Planned value" },
  { name: "earned", title: "Earned value" },
  { name: "actual", title: "Actual cost" },
] as const;

const index = (value: number | null) => (value === null ? "–" : value.toFixed(2));

export function EarnedValueView({ id }: { id: number }) {
  const { project, items } = useProject();
  const money = useMoney();
  const [method, setMethod] = useState<keyof typeof METHODS>("hours");
  const [baseline, setBaseline] = useState("");
  const [data, setData] = useState<EarnedValue | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  // `items` changes whenever the project reloads, which keeps this up to date.
  useEffect(() => {
    let isCurrent = true;
    api<EarnedValue>("GET", `/estimates/${id}/earned-value?method=${method}${baseline && `&baseline=${baseline}`}`).then(
      (loaded) => isCurrent && setData(loaded),
      (cause) => isCurrent && setProblem(messageOf(cause)),
    );
    return () => void (isCurrent = false);
  }, [id, method, baseline, items]);
  if (!data) return <Problem message={problem} />;

  const { figures } = data;
  const amount = (value: number | null) => (value === null ? "–" : money(value));
  const rows: [string, string, string, string, boolean?][] = [
    ["Budget at completion", "BAC", money(figures.budget), "What everything in the estimate should cost, without contingency or margin."],
    ["Planned value", "PV", money(figures.planned), "The budget for the work that should be done by now."],
    ["Earned value", "EV", money(figures.earned), "The budget for the work that is done."],
    ["Actual cost", "AC", money(figures.actual), "What has been spent, including work that wasn't estimated."],
    ["Schedule variance", "SV", money(figures.schedule_variance), "Earned less planned. Below zero is behind.", figures.schedule_variance < 0],
    ["Cost variance", "CV", money(figures.cost_variance), "Earned less actual. Below zero is over budget.", figures.cost_variance < 0],
    ["Schedule performance index", "SPI", index(figures.schedule_index), "Earned divided by planned. Below 1 is behind.", (figures.schedule_index ?? 1) < 1],
    ["Cost performance index", "CPI", index(figures.cost_index), "Earned divided by actual. Below 1 is over budget.", (figures.cost_index ?? 1) < 1],
    ["Estimate at completion", "EAC", amount(figures.at_end), "What it will all cost if the rest goes as it has so far."],
    ["Estimate to complete", "ETC", amount(figures.to_go), "How much of that is still to be spent."],
    ["Variance at completion", "VAC", amount(figures.variance_at_end), "The budget less the estimate at completion.", (figures.variance_at_end ?? 0) < 0],
    ["To-complete performance index", "TCPI", index(figures.index_needed), "How well the rest must go to finish on budget. Above 1 is harder than planned.", (figures.index_needed ?? 0) > 1],
  ];

  return (
    <div className="page estimate">
      <p>
        <Link href={`/p/${project.key}/estimates/${id}/budget`}>Back to the budget</Link>
      </p>
      <header className="page-header">
        <h2>Earned value for {data.name}</h2>
        <span className="muted">on {formatDate(data.day)}</span>
      </header>
      <Problem message={problem} />
      <div className="toolbar">
        <label>
          Count unfinished work by{" "}
          <select value={method} onChange={(event) => setMethod(event.target.value as keyof typeof METHODS)}>
            {Object.entries(METHODS).map(([value, name]) => (
              <option key={value} value={value}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Planned dates from{" "}
          <select value={baseline} onChange={(event) => setBaseline(event.target.value)}>
            <option value="">The plan as it is now</option>
            {data.baselines.map((saved) => (
              <option key={saved.id} value={saved.id}>
                {saved.name}
              </option>
            ))}
          </select>
        </label>
      </div>
      {data.without_dates > 0 && (
        <p className="notice">Work worth {money(data.without_dates)} has no dates here, so it can't count as early or late. Give it dates on the timeline.</p>
      )}
      {data.without_price > 0 && (
        <p className="notice">
          {data.without_price === 1 ? "1 task has" : `${data.without_price} tasks have`} no rate, so {data.without_price === 1 ? "it isn't" : "they aren't"} counted.
        </p>
      )}
      <ValueChart points={data.points} today={data.day} money={money} />
      <div className="table-scroll">
        <table className="lines">
          <thead>
            <tr>
              <th>Figure</th>
              <th className="number">Value</th>
              <th>What it means</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(([name, short, value, meaning, isBad]) => (
              <tr key={short}>
                <td>
                  {name} <span className="muted">{short}</span>
                </td>
                <td className={`number ${isBad ? "overdue" : ""}`}>{value}</td>
                <td className="muted">{meaning}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {data.lines.length > 0 && (
        <>
          <h3>Task by task</h3>
          <div className="table-scroll">
            <table className="lines">
              <thead>
                <tr>
                  <th>Task</th>
                  <th>Planned for</th>
                  <th className="number">Budget</th>
                  <th className="number">Done</th>
                  <th className="number">Planned</th>
                  <th className="number">Earned</th>
                  <th className="number">Actual</th>
                </tr>
              </thead>
              <tbody>
                {data.lines.map((line) => (
                  <tr key={line.id}>
                    <td className="task">
                      {line.task} {line.item_key && <Link href={withItem(line.item_key)}>{line.item_key}</Link>}
                    </td>
                    <td>{line.start_date ? `${formatShortDate(line.start_date)} to ${formatShortDate(line.due_date!)}` : <span className="muted">No dates</span>}</td>
                    <td className="number">{money(line.budget)}</td>
                    <td className="number">{Math.round(line.done * 100)}%</td>
                    <td className="number">{amount(line.planned)}</td>
                    <td className={`number ${line.planned !== null && line.earned < line.planned ? "overdue" : ""}`}>{money(line.earned)}</td>
                    <td className={`number ${line.actual > line.earned ? "overdue" : ""}`}>{money(line.actual)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
      <p className="muted explanation">
        Each task's budget is spread evenly over the working days it is planned for. Unfinished work never counts as more than 90% done. Costs other than time
        are earned as they are paid, because they have no dates. Cancelled work leaves the plan, but what it cost still counts.
      </p>
    </div>
  );
}

const HEIGHT = 300;
const LEFT = 72;
const RIGHT = 16;
const TOP = 16;
const BOTTOM = 28;

function ValueChart({ points, today, money }: { points: Point[]; today: string; money: (amount: number) => string }) {
  const [box, width] = useWidth();
  const [hovered, setHovered] = useState<number | null>(null);
  if (points.length < 2) return null;

  const time = (day: string) => Date.parse(day);
  const [first, last] = [time(points[0]!.day), time(points.at(-1)!.day)];
  const marks = marksUpTo(Math.max(1, ...points.flatMap((point) => LINES.map(({ name }) => (point[name] ?? 0) / 100))));
  const x = (day: string) => LEFT + ((time(day) - first) * (width - LEFT - RIGHT)) / (last - first);
  const y = (value: number) => TOP + (1 - value / 100 / marks.at(-1)!) * (HEIGHT - TOP - BOTTOM);
  const shown = hovered === null ? null : points[hovered]!;
  // Pounds without the pence, so the marks fit.
  const short = (value: number) => money(value * 100).replace(/\.00$/, "");
  return (
    <figure className="burndown value-chart">
      <div className="chart" ref={box}>
        <svg
          viewBox={`0 0 ${width} ${HEIGHT}`}
          role="img"
          aria-label="Chart of planned value, earned value and actual cost over time. Today's figures are in the table below."
          onPointerMove={(event) => {
            const at = event.clientX - event.currentTarget.getBoundingClientRect().left;
            const distances = points.map((point) => Math.abs(x(point.day) - at));
            setHovered(distances.indexOf(Math.min(...distances)));
          }}
          onPointerLeave={() => setHovered(null)}
        >
          {marks.map((value) => (
            <g key={value}>
              <line className="grid" x1={LEFT} x2={width - RIGHT} y1={y(value * 100)} y2={y(value * 100)} />
              <text x={LEFT - 8} y={y(value * 100) + 4} textAnchor="end">
                {short(value)}
              </text>
            </g>
          ))}
          {points.map(
            (point, place) =>
              isNamed(place, points.length, width - LEFT - RIGHT) && (
                <text key={point.day} x={x(point.day)} y={HEIGHT - 8} textAnchor="middle">
                  {formatShortDate(point.day)}
                </text>
              ),
          )}
          <line className="crosshair today" x1={x(today)} x2={x(today)} y1={TOP} y2={HEIGHT - BOTTOM} />
          {LINES.map(({ name }) => (
            <polyline
              key={name}
              className={`value-${name}`}
              points={points.flatMap((point) => (point[name] === null ? [] : [`${x(point.day)},${y(point[name]!)}`])).join(" ")}
            />
          ))}
          {shown && <line className="crosshair" x1={x(shown.day)} x2={x(shown.day)} y1={TOP} y2={HEIGHT - BOTTOM} />}
        </svg>
        {shown && (
          <div className={x(shown.day) > width / 2 ? "tooltip before" : "tooltip"} style={{ left: x(shown.day) }}>
            <strong>{formatDate(shown.day)}</strong>
            {LINES.map(({ name, title }) => shown[name] !== null && <div key={name}>{`${title}: ${money(shown[name]!)}`}</div>)}
          </div>
        )}
      </div>
      <p className="legend">
        {LINES.map(({ name, title }) => (
          <span key={name}>
            <span className={`key-line value-${name}`} /> {title}{" "}
          </span>
        ))}
      </p>
    </figure>
  );
}
