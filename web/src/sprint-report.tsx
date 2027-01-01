// What a sprint planned, and what became of it: finished, added late, carried over or taken out.

import { useEffect, useState } from "react";
import { type Sprint, type SprintWork, api, messageOf } from "./api";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { Problem } from "./ui";

interface Report {
  /** False for a sprint that was completed before Project Hub kept reports. */
  is_recorded: boolean;
  work: SprintWork[];
}

const count = (number: number, word: string) => `${Math.round(number * 10) / 10} ${word}${number === 1 ? "" : "s"}`;

/** The total of some points, or null if nobody gave any. */
function pointsIn(points: (number | null)[]): number | null {
  const given = points.filter((value) => value !== null);
  return given.length > 0 ? given.reduce((sum, value) => sum + value, 0) : null;
}

export function SprintReport({ sprint }: { sprint: Sprint }) {
  // `items` changes whenever the project reloads, which keeps the report up to date.
  const { items } = useProject();
  const [report, setReport] = useState<Report | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    api<Report>("GET", `/sprints/${sprint.id}/report`).then(
      (loaded) => current && setReport(loaded),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [sprint.id, items]);

  if (!report) return <Problem message={problem} />;
  const { work } = report;
  const having = (outcome: SprintWork["outcome"]) => work.filter((entry) => entry.outcome === outcome);
  const isRunning = sprint.status === "active";
  const groups = [
    { name: "Finished", entries: having("done") },
    { name: isRunning ? "Still to finish" : "Carried over", entries: having("unfinished") },
    { name: "Cancelled", entries: having("cancelled") },
    { name: "Taken out", entries: having("removed") },
  ];
  const planned = work.filter((entry) => entry.is_planned);
  const late = work.filter((entry) => !entry.is_planned);
  const totals = [
    { name: "Planned at the start", items: planned.length, points: pointsIn(planned.map((entry) => entry.planned_points)) },
    { name: "Added late", items: late.length, points: pointsIn(late.map((entry) => entry.points)) },
    ...groups
      .filter(({ name, entries }) => entries.length > 0 || !["Cancelled", "Taken out"].includes(name))
      .map(({ name, entries }) => ({ name, items: entries.length, points: pointsIn(entries.map((entry) => entry.points)) })),
  ];

  return (
    <section className="sprint-report" aria-label="Sprint report">
      <h2>Sprint report</h2>
      {!report.is_recorded ? (
        <p className="muted">This sprint was completed before Project Hub kept sprint reports, so there is only its burndown.</p>
      ) : work.length === 0 ? (
        <p className="muted">This sprint {isRunning ? "holds" : "held"} no work.</p>
      ) : (
        <>
          <dl className="totals">
            {totals.map((total) => (
              <div key={total.name}>
                <dt>{total.name}</dt>
                <dd>
                  <strong>{total.items}</strong> {total.items === 1 ? "item" : "items"}
                </dd>
                {total.points !== null && <dd className="muted">{count(total.points, "point")}</dd>}
              </div>
            ))}
          </dl>
          {groups
            .filter(({ entries }) => entries.length > 0)
            .map(({ name, entries }) => (
              <div key={name}>
                <h3>
                  {name} ({entries.length})
                </h3>
                <ul className="rows" aria-label={name}>
                  {entries.map((entry, index) => (
                    <Entry key={entry.id ?? `gone ${index}`} entry={entry} />
                  ))}
                </ul>
              </div>
            ))}
        </>
      )}
    </section>
  );
}

function Entry({ entry }: { entry: SprintWork }) {
  const details = (
    <>
      {!entry.is_planned && <span className="late">Added late</span>}
      {entry.points !== null && (
        <span className="muted">
          {count(entry.points, "point")}
          {entry.is_planned && entry.planned_points !== entry.points && ` (was ${entry.planned_points ?? "not estimated"})`}
        </span>
      )}
    </>
  );
  if (entry.id === null) {
    return (
      <li className="row">
        <span className="title muted">Work that has since been deleted or moved to another project</span>
        {details}
      </li>
    );
  }
  return (
    <li>
      <Link className="row" href={withItem(entry.key)}>
        <ItemIcon item={entry} />
        <span className="key">{entry.key}</span>
        <span className="title">{entry.title}</span>
        {details}
      </Link>
    </li>
  );
}
