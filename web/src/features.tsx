// Ranks features by Weighted Shortest Job First: what gains most from being done soon, for the least work.

import { type Item, type ItemChanges, api } from "./api";
import { QuickAdd } from "./backlog";
import { startChanges, startsIn } from "./choices";
import type { FeaturePlan, FeatureScores } from "./planning";
import { useProject } from "./project";
import { Link, withItem } from "./router";

const SCORES: [keyof FeatureScores, string][] = [
  ["business_value", "Business value"],
  ["time_criticality", "Time criticality"],
  ["risk_reduction", "Risk reduction or opportunity"],
  ["job_size", "Job size"],
];

const SCALE = [1, 2, 3, 5, 8, 13, 20];

export function FeatureRanking({ features }: { features: FeaturePlan[] }) {
  const { project, items, canEdit, attempt, stateOf } = useProject();
  const byId = new Map(items.map((item) => [item.id, item]));
  const open = features.flatMap((feature) => {
    const item = byId.get(feature.id);
    return item && !["done", "cancelled"].includes(stateOf(item)?.category ?? "") ? [{ ...feature, item }] : [];
  });
  const save = (item: Item, changes: ItemChanges) => attempt(() => api("PATCH", `/items/${item.id}`, changes));

  return (
    <div className="page">
      <p className="muted">
        The first three scores add up to the cost of waiting. Dividing that by the job size gives the rank (Weighted Shortest Job First), so
        valuable, urgent, small features come first. Score features against each other: in each column, give the smallest a 1.
      </p>
      {open.length > 0 && (
        <div className="table-scroll">
          <table className="lines ranking">
            <thead>
              <tr>
                <th>Feature</th>
                {SCORES.map(([name, title]) => (
                  <th key={name}>{title}</th>
                ))}
                <th className="number">Rank score</th>
                <th>Planning Interval</th>
              </tr>
            </thead>
            <tbody>
              {open.map(({ item, ...feature }) => (
                <tr key={feature.id}>
                  <td className="task">
                    <Link href={withItem(item.key)}>{item.title}</Link> <span className="key">{item.key}</span>
                  </td>
                  {SCORES.map(([name, title]) => (
                    <td key={name}>
                      <select
                        aria-label={`${title} of ${item.title}`}
                        disabled={!canEdit}
                        value={feature[name] ?? ""}
                        onChange={(event) => save(item, { [name]: Number(event.target.value) || null })}
                      >
                        <option value="">–</option>
                        {SCALE.map((score) => (
                          <option key={score}>{score}</option>
                        ))}
                      </select>
                    </td>
                  ))}
                  <td className="number">
                    <strong>{feature.wsjf?.toFixed(1) ?? "–"}</strong>
                  </td>
                  <td>
                    <select
                      aria-label={`Planning Interval for ${item.title}`}
                      disabled={!canEdit}
                      value={feature.interval_id ?? ""}
                      onChange={(event) => save(item, { interval_id: Number(event.target.value) || null })}
                    >
                      <option value="">Not planned</option>
                      {project.intervals.map((interval) => (
                        <option key={interval.id} value={interval.id}>
                          {interval.name}
                        </option>
                      ))}
                    </select>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {open.length === 0 && <p className="muted">There are no open features yet.</p>}
      {canEdit && (
        <QuickAdd
          section="features"
          starts={startsIn(project).filter((option) => option.type === "feature")}
          onAdd={(title, start) => attempt(() => api("POST", `/projects/${project.id}/items`, { title, ...startChanges(start) }))}
        />
      )}
    </div>
  );
}
