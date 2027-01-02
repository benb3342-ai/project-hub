// Budget against actual: what an estimate's work has cost so far, and what it is likely to cost in the end.

import { type ReactNode, useCallback, useEffect, useState } from "react";
import { type Named, api, messageOf } from "./api";
import { moneyChange } from "./estimate-changes";
import { useProject } from "./project";
import { Link, withItem } from "./router";
import { ConfirmButton, Dialog, Field, Form, Problem, formatDate, textFrom, today, useMoney } from "./ui";

/** Money is in hundredths. Empty costs are for hours that have no rate. */
interface Work {
  id: number;
  task: string;
  item_key: string | null;
  state_name: string | null;
  is_finished: boolean | 0 | 1;
  cost: number | null;
  hours_spent: number;
  spent_cost: number | null;
  forecast_hours: number;
  forecast_cost: number | null;
}

interface BudgetLine extends Work {
  phase: string;
  hours: number;
  /** What someone now thinks it will take in all, if they have said. */
  hours_expected: number | null;
}

interface BudgetCost extends Named {
  phase: string;
  cost: number;
  spent_cost: number;
  forecast_cost: number;
  is_settled: boolean;
}

interface Payment extends Named {
  cost_id: number | null;
  day: string;
  amount: number;
  created_by: number;
  created_by_name: string;
}

interface Budget extends Named {
  approved_at: string | null;
  lines: BudgetLine[];
  extra_work: Work[];
  costs: BudgetCost[];
  spending: Payment[];
  totals: {
    planned_cost: number;
    contingency_cost: number;
    /** The planned cost and the contingency. */
    budget: number;
    spent_cost: number;
    forecast_cost: number;
    hours: number;
    hours_spent: number;
    forecast_hours: number;
    unpriced_hours: number;
  };
}

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });

export function BudgetView({ id }: { id: number }) {
  const { project, account, isAdmin, items } = useProject();
  const money = useMoney();
  const [budget, setBudget] = useState<Budget | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isPaying, setPaying] = useState(false);

  const reload = useCallback(async () => setBudget(await api("GET", `/estimates/${id}/budget`)), [id]);
  // The project's work is loaded again every few seconds, so time that others record shows up here too.
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, items]);
  if (!budget) return <Problem message={problem} />;

  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await reload().catch(() => {});
  }

  const { totals } = budget;
  const unplanned = budget.spending.filter((payment) => payment.cost_id === null);
  const price = (amount: number | null) => (amount === null ? "No rate" : money(amount));
  const left = totals.budget - totals.forecast_cost;

  /** How a forecast differs from its budget. Going over stands out. */
  const difference = (planned: number | null, forecast: number | null) => {
    const change = (forecast ?? 0) - (planned ?? 0);
    return <td className={`number ${change > 0 ? "overdue" : ""}`}>{change === 0 ? <span className="muted">None</span> : moneyChange(change, money)}</td>;
  };
  const workName = (work: Work) => (
    <td className="task">
      {work.task} {work.item_key && <Link href={withItem(work.item_key)}>{work.item_key}</Link>}
      <div className="muted">{work.state_name ?? "No work item yet"}</div>
    </td>
  );

  return (
    <div className="page estimate budget">
      <p>
        <Link href={`/p/${project.key}/estimates/${id}`}>Back to the estimate</Link>
      </p>
      <header className="page-header">
        <h2>Budget for {budget.name}</h2>
        <span className="tag">{budget.approved_at ? "Approved" : "Draft"}</span>
        <span className="space" />
        <Link className="button" href={`/p/${project.key}/estimates/${id}/earned-value`}>
          Earned value
        </Link>
        <button className="primary" onClick={() => setPaying(true)}>
          Record a payment
        </button>
      </header>
      <Problem message={problem} />

      <dl className="figures">
        <Figure name="Budget" note={totals.contingency_cost > 0 && `with ${money(totals.contingency_cost)} of contingency`}>
          {money(totals.budget)}
        </Figure>
        <Figure name="Spent so far" note={totals.budget > 0 && `${Math.round((totals.spent_cost / totals.budget) * 100)}% of the budget`}>
          {money(totals.spent_cost)}
        </Figure>
        <Figure
          name="Likely final cost"
          isLate={left < 0}
          note={left < 0 ? `${money(-left)} over budget` : left === 0 ? "On budget" : `${money(left)} under budget`}
        >
          {money(totals.forecast_cost)}
        </Figure>
        <Figure name="Hours recorded" note={`of ${number.format(totals.hours)}, likely to be ${number.format(totals.forecast_hours)}`}>
          {number.format(totals.hours_spent)}
        </Figure>
      </dl>
      {totals.unpriced_hours > 0 && (
        <p className="notice">The cost leaves out {number.format(totals.unpriced_hours)} recorded hours on work that has no rate.</p>
      )}

      {budget.lines.length > 0 && (
        <div className="table-scroll">
          <table className="lines">
            <thead>
              <tr>
                <th>Task</th>
                <th className="number">Hours planned</th>
                <th className="number">Recorded</th>
                <th className="number">Likely in all</th>
                <th className="number">Budget</th>
                <th className="number">Spent</th>
                <th className="number">Likely cost</th>
                <th className="number">Difference</th>
              </tr>
            </thead>
            {[...Map.groupBy(budget.lines, (line) => line.phase)].map(([phase, lines], _, phases) => (
              <tbody key={phase}>
                {(phase || phases.length > 1) && (
                  <tr className="phase">
                    <th colSpan={8}>{phase || "No phase"}</th>
                  </tr>
                )}
                {lines.map((line) => (
                  <tr key={line.id}>
                    {workName(line)}
                    <td className="number">{number.format(line.hours)}</td>
                    <td className="number">{number.format(line.hours_spent)}</td>
                    <td className="number">
                      {line.is_finished ? (
                        number.format(line.forecast_hours)
                      ) : (
                        <ExpectedHours
                          key={`${line.hours_expected} ${line.forecast_hours}`}
                          line={line}
                          onSave={(hours) => attempt(() => api("PUT", `/estimate-lines/${line.id}/expected`, { hours }))}
                        />
                      )}
                    </td>
                    <td className="number">{price(line.cost)}</td>
                    <td className="number">{price(line.spent_cost)}</td>
                    <td className="number">{price(line.forecast_cost)}</td>
                    {difference(line.cost, line.forecast_cost)}
                  </tr>
                ))}
              </tbody>
            ))}
          </table>
        </div>
      )}
      {budget.extra_work.length > 0 && (
        <section aria-label="Work that wasn't estimated">
          <h3>Work that wasn't estimated</h3>
          <p className="muted">Work added inside the estimate's epic since. It is priced at the rate its skill had on the day.</p>
          <div className="table-scroll">
            <table className="lines">
              <thead>
                <tr>
                  <th>Work</th>
                  <th className="number">Recorded</th>
                  <th className="number">Likely in all</th>
                  <th className="number">Spent</th>
                  <th className="number">Likely cost</th>
                </tr>
              </thead>
              <tbody>
                {budget.extra_work.map((work) => (
                  <tr key={work.id}>
                    {workName(work)}
                    <td className="number">{number.format(work.hours_spent)}</td>
                    <td className="number">{number.format(work.forecast_hours)}</td>
                    <td className="number">{price(work.spent_cost)}</td>
                    <td className="number">{price(work.forecast_cost)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}

      {budget.costs.length + unplanned.length > 0 && (
        <section aria-label="Other costs">
          <h3>Other costs</h3>
          <div className="table-scroll">
            <table className="lines">
              <thead>
                <tr>
                  <th>Cost</th>
                  <th className="number">Budget</th>
                  <th className="number">Paid</th>
                  <th>Nothing more to pay</th>
                  <th className="number">Likely cost</th>
                  <th className="number">Difference</th>
                </tr>
              </thead>
              <tbody>
                {budget.costs.map((cost) => (
                  <tr key={cost.id}>
                    <td className="task">{cost.name}</td>
                    <td className="number">{money(cost.cost)}</td>
                    <td className="number">{money(cost.spent_cost)}</td>
                    <td>
                      <input
                        type="checkbox"
                        aria-label={`Nothing more to pay for ${cost.name}`}
                        // Shows the tick straight away, and starts afresh if the server has something else.
                        key={String(cost.is_settled)}
                        defaultChecked={cost.is_settled}
                        onChange={(event) => {
                          const is_settled = event.target.checked;
                          void attempt(() => api("PUT", `/estimate-costs/${cost.id}/settled`, { is_settled }));
                        }}
                      />
                    </td>
                    <td className="number">{money(cost.forecast_cost)}</td>
                    {difference(cost.cost, cost.forecast_cost)}
                  </tr>
                ))}
                {unplanned.length > 0 && (
                  <tr>
                    <td className="task">Payments that weren't planned</td>
                    <td className="number">{money(0)}</td>
                    <td className="number">{money(unplanned.reduce((sum, payment) => sum + payment.amount, 0))}</td>
                    <td />
                    <td className="number">{money(unplanned.reduce((sum, payment) => sum + payment.amount, 0))}</td>
                    {difference(0, unplanned.reduce((sum, payment) => sum + payment.amount, 0))}
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </section>
      )}
      {budget.spending.length > 0 && (
        <section aria-label="Payments">
          <h3>Payments</h3>
          <ul className="rows">
            {budget.spending.map((payment) => (
              <li key={payment.id} className="row">
                <span className="muted">{formatDate(payment.day)}</span>
                <span className="title">{payment.name}</span>
                <span className="tag">{budget.costs.find((cost) => cost.id === payment.cost_id)?.name ?? "Not planned"}</span>
                <span className="muted">{payment.created_by_name}</span>
                <span>{money(payment.amount)}</span>
                {(isAdmin || payment.created_by === account.id) && (
                  <ConfirmButton
                    label="Delete payment"
                    question={`Delete the payment of ${money(payment.amount)} for ${payment.name}? This can't be undone.`}
                    onConfirm={() => attempt(() => api("DELETE", `/spending/${payment.id}`))}
                  />
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
      <p className="muted explanation">
        Time counts at the estimate's own rates, unless the skill has new rates that started since, or its own rate for overtime. A task's likely hours are what was planned, or what has been recorded if that is more, until you type
        your own figure. Finished work counts what it really took. The budget leaves out any margin, because you don't spend it.
      </p>

      {isPaying && (
        <Dialog title="Record a payment" onClose={() => setPaying(false)}>
          <Form
            submit="Record payment"
            onCancel={() => setPaying(false)}
            onSubmit={async (data) => {
              await api("POST", `/estimates/${id}/spending`, {
                cost_id: Number(data.get("cost_id")) || null,
                name: textFrom(data, "name"),
                day: textFrom(data, "day"),
                amount: Math.round(Number(data.get("amount")) * 100),
              });
              await reload();
              setPaying(false);
            }}
          >
            <Field label="What it was for">
              <input name="name" required maxLength={250} autoFocus placeholder="Invoice 1042, firewalls" />
            </Field>
            <div className="pair">
              <Field label="Amount" hint="Use a minus sign for a refund.">
                <input name="amount" type="number" step="0.01" required />
              </Field>
              <Field label="Day it was paid">
                <input name="day" type="date" required defaultValue={today()} />
              </Field>
            </div>
            <Field label="Which cost in the estimate">
              <select name="cost_id">
                <option value="">None, it wasn't planned</option>
                {budget.costs.map((cost) => (
                  <option key={cost.id} value={cost.id}>
                    {cost.name}
                  </option>
                ))}
              </select>
            </Field>
          </Form>
        </Dialog>
      )}
    </div>
  );
}

function Figure(props: { name: string; note?: string | false; isLate?: boolean; children: ReactNode }) {
  return (
    <div>
      <dt>{props.name}</dt>
      <dd>
        {props.children}
        {props.note && <div className={props.isLate ? "overdue" : "muted"}>{props.note}</div>}
      </dd>
    </div>
  );
}

/** How long a task will take in all. Saves when someone moves on from it, and emptying it goes back to the plan. */
function ExpectedHours({ line, onSave }: { line: BudgetLine; onSave: (hours: number | null) => void }) {
  return (
    <input
      className="short-number"
      type="number"
      min="0"
      step="any"
      aria-label={`Hours ${line.task} is likely to take in all`}
      defaultValue={line.hours_expected ?? ""}
      placeholder={number.format(line.forecast_hours)}
      onBlur={(event) => {
        // A half-typed number reads as empty, which mustn't wipe what was there.
        if (event.target.validity.badInput) return;
        const hours = event.target.value === "" ? null : Number(event.target.value);
        if (hours !== line.hours_expected) onSave(hours);
      }}
    />
  );
}
