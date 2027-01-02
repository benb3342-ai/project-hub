// What-if plans: try other dates on the timeline, then use them or throw them away.

import { useState } from "react";
import { type WhatIf, type WhatIfPlan, api } from "./api";
import { slipWords } from "./baselines";
import { useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { ConfirmButton, Form, Popover, formatDate, formatTime, textFrom, today } from "./ui";

/** Opens a what-if plan, or starts a new one. */
export function WhatIfMenu({ plans, chosen }: { plans: WhatIfPlan[]; chosen: WhatIf | null }) {
  const { project, canEdit } = useProject();
  if (!canEdit) return null;
  const open = (id: number) => navigate(`/p/${project.key}/timeline/what-if/${id}`);
  return (
    <Popover label={chosen ? `What if: ${chosen.name}` : "What if"} isActive={chosen !== null}>
      {(close) => (
        <div className="baseline-menu">
          {plans.length === 0 ? (
            <p className="muted">Try moving work around without touching the real plan. Use it if you like it, or throw it away.</p>
          ) : (
            <ul className="menu">
              {plans.map((plan) => (
                <li key={plan.id} aria-current={plan.id === chosen?.id}>
                  <button
                    className="quiet"
                    title={`Started by ${plan.created_by_name}, ${formatTime(plan.created_at)}`}
                    onClick={() => {
                      close();
                      open(plan.id);
                    }}
                  >
                    {plan.name}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <Form
            className="inline-form"
            submit="Start a new one"
            onSubmit={async (data) => {
              const { id } = await api<{ id: number }>("POST", `/projects/${project.id}/what-if-plans`, { name: textFrom(data, "name") });
              close();
              open(id);
            }}
          >
            <input name="name" required maxLength={100} aria-label="Name for the new plan" placeholder="Name, such as Start a week later" />
          </Form>
        </div>
      )}
    </Popover>
  );
}

/** Says that this isn't the real plan, and what to do with it. `end` is when this one's unfinished work ends. */
export function WhatIfNotice({ plan, plans, end }: { plan: WhatIf; plans: WhatIfPlan[]; end: string | null }) {
  const { project, account, isAdmin, refresh } = useProject();
  const author = plans.find((option) => option.id === plan.id)?.created_by;
  const back = `/p/${project.key}/timeline`;
  const moved = plan.changes.length;
  return (
    <div className="notice what-if" role="status">
      <span>
        You are trying out <strong>{plan.name}</strong>. Nothing here changes the real plan, which is the thin line below each bar.{" "}
        {end && plan.real_end && (
          <>
            {end === plan.real_end ? `It still ends on ${formatDate(end)}.` : `It would end on ${formatDate(end)} instead of ${formatDate(plan.real_end)}.`}
          </>
        )}
      </span>
      <span className="space" />
      <Link className="button" href={back}>
        Back to the real plan
      </Link>
      {moved > 0 && (
        <ConfirmButton
          isSafe
          label="Use this plan"
          question={`Give ${moved === 1 ? "this work item its" : `these ${moved} work items their`} new dates in the real plan? People who follow them are told. This what-if plan is then finished with.`}
          onConfirm={async () => {
            await api("POST", `/what-if-plans/${plan.id}/apply`);
            navigate(back);
            await refresh();
          }}
        />
      )}
      {(isAdmin || author === account.id) && (
        <ConfirmButton
          label="Throw it away"
          question={`Delete ${plan.name}? The real plan stays as it is.`}
          onConfirm={async () => {
            await api("DELETE", `/what-if-plans/${plan.id}`);
            navigate(back);
          }}
        />
      )}
    </div>
  );
}

/** What is different from the real plan, with a way to put each thing back. */
export function WhatIfChanges({ plan }: { plan: WhatIf }) {
  const { items, attempt } = useProject();
  const changes = plan.changes.flatMap((change) => {
    const item = items.find((option) => option.id === change.item_id);
    return item ? [{ ...change, item }] : [];
  });
  return (
    <section className="comparison" aria-label="What this plan changes">
      <h2>What this plan changes</h2>
      {changes.length === 0 ? (
        <p className="muted">Nothing yet. Drag bars on the timeline to try other dates.</p>
      ) : (
        <div className="table-scroll">
          <table className="lines">
            <thead>
              <tr>
                <th>What</th>
                <th>Now ends</th>
                <th>Would end</th>
                <th>Change</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {changes.map(({ item, due_date, slip }) => {
                const ends = item.due_date ?? item.start_date;
                return (
                  <tr key={item.id}>
                    <td className="task">
                      <Link href={withItem(item.key)}>
                        {item.key} {item.title}
                      </Link>
                    </td>
                    <td>{ends ? formatDate(ends) : "No dates"}</td>
                    <td>{formatDate(due_date)}</td>
                    <td>{slip === 0 ? "Only the start moves" : slipWords(slip)}</td>
                    <td>
                      <button
                        className="quiet"
                        aria-label={`Put back ${item.title}`}
                        onClick={() => attempt(() => api("DELETE", `/what-if-plans/${plan.id}/items/${item.id}`))}
                      >
                        Put back
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

/** Moves work so that nobody is double-booked, as a what-if plan to look over first. */
export function LevelButton() {
  const { project, attempt } = useProject();
  const [isLevel, setLevel] = useState(false);
  return (
    <div className="toolbar">
      <button
        onClick={() =>
          attempt(async () => {
            const { plan_id, changed } = await api<{ plan_id: number | null; changed: number }>("POST", `/projects/${project.id}/level`, { from: today() });
            setLevel(changed === 0);
            if (plan_id) navigate(`/p/${project.key}/timeline/what-if/${plan_id}`);
          })
        }
      >
        Level the workload
      </button>
      <span className="muted" role="status">
        {isLevel
          ? "Nobody is double-booked, so nothing needs to move."
          : "Finds later dates for work, so that nobody has too much in a day. You see the result as a what-if plan before anything changes."}
      </span>
    </div>
  );
}
