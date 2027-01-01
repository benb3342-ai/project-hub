// Baselines: save the dates a plan has now, and see what has slipped against them later.

import { useEffect, useState } from "react";
import { type Baseline, type Comparison, api, messageOf } from "./api";
import { useProject } from "./project";
import { Link, withItem } from "./router";
import { ConfirmButton, Form, Popover, count, formatDate, formatShortDate, formatTime, localDay, textFrom } from "./ui";

/** How far something has moved, such as "3 working days later". */
export function slipWords(slip: number | null): string {
  if (slip === null) return "";
  if (slip === 0) return "On plan";
  return `${count(Math.abs(slip), "working day")} ${slip > 0 ? "later" : "earlier"}`;
}

/** Loads how the plan compares with a baseline, and again whenever the project reloads. */
export function useComparison(baselineId: number | null, onProblem: (message: string) => void): Comparison | null {
  const { items } = useProject();
  const [comparison, setComparison] = useState<Comparison | null>(null);
  useEffect(() => {
    if (baselineId === null) return;
    let isCurrent = true;
    api<Comparison>("GET", `/baselines/${baselineId}`).then(
      (loaded) => isCurrent && setComparison(loaded),
      (cause) => isCurrent && onProblem(messageOf(cause)),
    );
    return () => void (isCurrent = false);
  }, [baselineId, items, onProblem]);
  return comparison?.id === baselineId ? comparison : null;
}

/** Chooses a baseline to compare with, saves a new one, or deletes one. */
export function BaselineMenu(props: { baselines: Baseline[]; chosen: Baseline | undefined; onChoose: (id: number | null) => void; onChanged: () => Promise<void> }) {
  const { project, account, canEdit, isAdmin } = useProject();
  const { baselines, chosen } = props;
  if (!canEdit && baselines.length === 0) return null;
  return (
    <Popover label={chosen ? `Compared with ${chosen.name}` : "Baselines"} isActive={chosen !== undefined}>
      {(close) => {
        const choose = (id: number | null) => {
          props.onChoose(id);
          close();
        };
        return (
          <div className="baseline-menu">
            {baselines.length === 0 ? (
              <p className="muted">Save the plan you have agreed. Later, you can see what has moved since.</p>
            ) : (
              <ul className="menu">
                {chosen && (
                  <li>
                    <button className="quiet" onClick={() => choose(null)}>
                      Stop comparing
                    </button>
                  </li>
                )}
                {baselines.map((baseline) => (
                  <li key={baseline.id} aria-current={baseline.id === chosen?.id}>
                    <button className="quiet" title={`Saved by ${baseline.created_by_name}, ${formatTime(baseline.created_at)}`} onClick={() => choose(baseline.id)}>
                      {baseline.name} <span className="muted">{formatShortDate(localDay(new Date(baseline.created_at)))}</span>
                    </button>
                    {canEdit && (isAdmin || baseline.created_by === account.id) && (
                      <ConfirmButton
                        label="Delete"
                        question={`Delete the baseline ${baseline.name}? The plan itself doesn't change. This can't be undone.`}
                        onConfirm={async () => {
                          await api("DELETE", `/baselines/${baseline.id}`);
                          if (baseline.id === chosen?.id) props.onChoose(null);
                          await props.onChanged();
                        }}
                      />
                    )}
                  </li>
                ))}
              </ul>
            )}
            {canEdit && (
              <Form
                className="inline-form"
                submit="Save the plan as it is now"
                clearAfter
                onSubmit={async (data) => {
                  const { id } = await api<{ id: number }>("POST", `/projects/${project.id}/baselines`, { name: textFrom(data, "name") });
                  await props.onChanged();
                  choose(id);
                }}
              >
                <input name="name" required maxLength={100} aria-label="Name for the new baseline" placeholder="Name, such as Agreed plan" />
              </Form>
            )}
          </div>
        );
      }}
    </Popover>
  );
}

/** What has changed since the baseline, in words and a list. */
export function ComparisonSummary({ baseline, comparison }: { baseline: Baseline; comparison: Comparison }) {
  const { items, milestones, added, end } = comparison;
  const moved = [
    ...milestones.filter((saved) => saved.slip !== 0).map((saved) => ({ ...saved, key: null, title: saved.name, before: saved.date, now: saved.date_now, isGone: saved.milestone_id === null })),
    ...items
      .filter((saved) => saved.slip !== 0 || saved.start_date !== saved.start_now)
      .map((saved) => ({ ...saved, before: saved.due_date, now: saved.due_now, isGone: saved.item_id === null })),
  ].sort((a, b) => (b.slip ?? 0) - (a.slip ?? 0));
  const later = moved.filter((entry) => (entry.slip ?? 0) > 0).length;
  const earlier = moved.filter((entry) => (entry.slip ?? 0) < 0).length;

  return (
    <section className="comparison" aria-label={`Compared with ${baseline.name}`}>
      <h2>Compared with {baseline.name}</h2>
      <dl className="totals">
        {end.date && end.date_now && (
          <div>
            <dt>The plan ends</dt>
            <dd>
              <strong>{formatDate(end.date_now)}</strong> <span className={(end.slip ?? 0) > 0 ? "overdue" : "muted"}>{slipWords(end.slip)}</span>
            </dd>
          </div>
        )}
        {(
          [
            ["Later", later],
            ["Earlier", earlier],
            ["Added since", added.length],
          ] as const
        ).map(([name, number]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>
              <strong>{number}</strong>
            </dd>
          </div>
        ))}
      </dl>
      {moved.length === 0 && <p className="muted">Nothing in the baseline has moved.</p>}
      {(moved.length > 0 || added.length > 0) && (
        <div className="table-scroll">
          <table className="lines">
            <thead>
              <tr>
                <th>What</th>
                <th>Planned to end</th>
                <th>Now</th>
                <th>Change</th>
              </tr>
            </thead>
            <tbody>
              {moved.map((entry, index) => (
                <tr key={index}>
                  <td className="task">
                    {entry.key ? (
                      <Link href={withItem(entry.key)}>
                        {entry.key} {entry.title}
                      </Link>
                    ) : (
                      <>
                        {"milestone_id" in entry && <span className="diamond" />} {entry.title}
                      </>
                    )}
                  </td>
                  <td>{formatDate(entry.before)}</td>
                  <td>{entry.now ? formatDate(entry.now) : entry.isGone ? "No longer in this project" : "No dates now"}</td>
                  <td className={(entry.slip ?? 0) > 0 ? "overdue" : ""}>{entry.slip === 0 ? "Only the start has moved" : slipWords(entry.slip)}</td>
                </tr>
              ))}
              {added.map((item) => (
                <tr key={item.item_id}>
                  <td className="task">
                    <Link href={withItem(item.key)}>
                      {item.key} {item.title}
                    </Link>
                  </td>
                  <td className="muted">Not in the baseline</td>
                  <td />
                  <td>Added since</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
