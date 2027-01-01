// An estimate laid out as a document, to print or save as a PDF for a customer or approver.

import { useEffect, useState } from "react";
import { api, messageOf } from "./api";
import { Breakdown, COST_KINDS, quantityOf } from "./estimate-costs";
import { type Estimate, type Line, rangeOf } from "./estimates";
import { useProject } from "./project";
import { Link } from "./router";
import { Problem, formatDate, today, useMoney } from "./ui";

/** What the reader is shown, which depends on who they are. */
const PARTS = {
  basis: "Reasons for the hours",
  hours: "Skills and hours",
  costs: "Cost of each task",
  rates: "Rates",
  skills: "Totals for each skill",
  range: "Best and worst cases",
  extras: "Contingency and margin",
};

type Shown = Record<keyof typeof PARTS, boolean>;
/** A customer shouldn't see the last two by accident, so they start off. */
const FIRST: Shown = { basis: true, hours: true, costs: true, rates: true, skills: true, range: false, extras: false };
const STORAGE_NAME = "estimate document";

/** Starts with what the person chose last time on this browser. */
function useShown() {
  const [shown, setShown] = useState<Shown>(() => ({ ...FIRST, ...JSON.parse(localStorage.getItem(STORAGE_NAME) ?? "{}") }));
  useEffect(() => localStorage.setItem(STORAGE_NAME, JSON.stringify(shown)), [shown]);
  return [shown, setShown] as const;
}

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });
const sum = (lines: Line[], amount: (line: Line) => number | null) => lines.reduce((total, line) => total + (amount(line) ?? 0), 0);

/** Spreads an amount over some prices in proportion, so that they still add up to it exactly. */
function spread(prices: (number | null)[], total: number): (number | null)[] {
  const before = prices.reduce<number>((sum, price) => sum + (price ?? 0), 0);
  let [running, given] = [0, 0];
  return prices.map((price) => {
    if (price === null || before === 0) return price;
    running += price;
    const share = Math.round((running / before) * total) - given;
    given += share;
    return share;
  });
}

/** The estimate with contingency and margin inside each price, rather than on lines of their own. */
function withExtrasInside(estimate: Estimate): Estimate {
  const prices = spread([...estimate.lines, ...estimate.costs].map((entry) => entry.cost), estimate.cost);
  const before = estimate.labour_cost + estimate.other_cost;
  const raise = (rate: number) => (before === 0 ? rate : Math.round((rate * estimate.cost) / before));
  const lines = estimate.lines.map((line, index) => ({ ...line, cost: prices[index] ?? null, rate: line.rate === null ? null : raise(line.rate) }));
  const costs = estimate.costs.map((cost, index) => ({ ...cost, cost: prices[lines.length + index] ?? 0, unit_cost: raise(cost.unit_cost) }));
  const labour_cost = sum(lines, (line) => line.cost);
  return {
    ...estimate,
    lines,
    costs,
    labour_cost,
    other_cost: estimate.cost - labour_cost,
    contingency: 0,
    margin: 0,
    by_skill: estimate.by_skill.map((total) => ({
      ...total,
      cost: sum(lines.filter((line) => (line.skill_name ?? "No skill chosen") === total.name), (line) => line.cost),
    })),
  };
}

export function EstimateDocument({ id }: { id: number }) {
  const { project, account } = useProject();
  const money = useMoney();
  const [loaded, setLoaded] = useState<Estimate | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [shown, setShown] = useShown();
  const [preparedFor, setPreparedFor] = useState("");
  const [preparedBy, setPreparedBy] = useState(account.name);

  useEffect(() => void api<Estimate>("GET", `/estimates/${id}`).then(setLoaded, (cause) => setProblem(messageOf(cause))), [id]);

  // Browsers suggest the page's title as the name of the PDF.
  const name = loaded?.name;
  useEffect(() => {
    if (!name) return;
    const before = document.title;
    document.title = `${name} estimate`;
    return () => void (document.title = before);
  }, [name]);

  if (!loaded) return <Problem message={problem} />;
  const hasExtras = loaded.contingency > 0 || loaded.margin > 0;
  const estimate = hasExtras && !shown.extras ? withExtrasInside(loaded) : loaded;
  const { range } = estimate;
  // What each part of the document offers, apart from the parts that this estimate doesn't have.
  const parts = (Object.keys(PARTS) as (keyof Shown)[]).filter((part) => (part === "range" ? range : part === "extras" ? hasExtras : true));
  const hasBreakdown = estimate.costs.length > 0 || (hasExtras && shown.extras);

  const phases = [...Map.groupBy(estimate.lines, (line) => line.phase)];
  const hasPhases = phases.length > 1 || phases.some(([phase]) => phase);
  const isApproved = estimate.approved_at !== null;
  const hasDayRates = estimate.lines.some((line) => line.rate_type === "day" && line.rate !== null);
  const revealsRates = !shown.rates && shown.hours && (shown.costs || shown.skills);

  return (
    <div className="page">
      <div className="document-choices">
        <p>
          <Link href={`/p/${project.key}/estimates/${id}`}>Back to the estimate</Link>
        </p>
        <div className="pair">
          <label className="field">
            <span>Prepared for (optional)</span>
            <input value={preparedFor} maxLength={200} onChange={(event) => setPreparedFor(event.target.value)} />
          </label>
          <label className="field">
            <span>Prepared by</span>
            <input value={preparedBy} maxLength={200} onChange={(event) => setPreparedBy(event.target.value)} />
          </label>
        </div>
        <fieldset>
          <legend>Show</legend>
          <div className="checks">
            {parts.map((part) => (
              <label key={part}>
                <input type="checkbox" checked={shown[part]} onChange={(event) => setShown({ ...shown, [part]: event.target.checked })} /> {PARTS[part]}
              </label>
            ))}
          </div>
        </fieldset>
        {revealsRates && <p className="muted">With both hours and costs showing, a reader can still work out your rates.</p>}
        {hasExtras && !shown.extras && (
          <p className="muted">
            The prices below are raised to include contingency and margin, so the reader can't see them. Tick “{PARTS.extras}” to show them separately.
          </p>
        )}
        <div className="buttons">
          <button className="primary" onClick={() => window.print()}>
            Print or save as PDF
          </button>
          <span className="muted">To get a PDF, choose “Save as PDF” as the printer.</span>
        </div>
      </div>

      <article className="document" aria-label="Estimate document">
        <header>
          <div className="muted">{project.name}</div>
          <h1>{estimate.name}</h1>
          <p>
            {isApproved ? `Approved by ${estimate.approved_by_name} on ${formatDate(estimate.approved_at!)}` : <strong>Draft, not yet approved</strong>}
          </p>
          <dl className="document-details">
            {preparedFor.trim() && <Detail name="Prepared for" value={preparedFor} />}
            {preparedBy.trim() && <Detail name="Prepared by" value={preparedBy} />}
            <Detail name="Date" value={formatDate(today())} />
          </dl>
        </header>

        <dl className="figures">
          <div>
            <dt>Total cost</dt>
            <dd>{money(estimate.cost)}</dd>
          </div>
          {shown.hours && (
            <div>
              <dt>Hours</dt>
              <dd>{number.format(estimate.hours)}</dd>
            </div>
          )}
          {shown.hours && (
            <div>
              <dt>Days</dt>
              <dd>{number.format(estimate.days)}</dd>
            </div>
          )}
          {range && shown.range && (
            <div>
              <dt>Best to worst case</dt>
              <dd>
                {money(range.best_cost)} to {money(range.worst_cost)}
                {shown.hours && (
                  <div className="muted">
                    {number.format(range.best_hours)} to {number.format(range.worst_hours)} hours
                  </div>
                )}
              </dd>
            </div>
          )}
        </dl>
        {estimate.lines_without_rate > 0 && (
          <p>
            <strong>
              The total leaves out {estimate.lines_without_rate} {estimate.lines_without_rate === 1 ? "task that hasn't" : "tasks that haven't"} been priced.
            </strong>
          </p>
        )}

        {estimate.lines.length > 0 && (
          <table className="lines">
            <thead>
              <tr>
                <th>Task</th>
                {shown.hours && <th>Skill</th>}
                <th className="number">Quantity</th>
                {shown.hours && <th className="number">Hours each</th>}
                {shown.hours && <th className="number">Hours</th>}
                {shown.rates && <th className="number">Rate</th>}
                {(shown.costs || hasPhases) && <th className="number">Cost</th>}
              </tr>
            </thead>
            {phases.map(([phase, lines]) => (
              <tbody key={phase}>
                {hasPhases && (
                  <tr className="phase">
                    <th colSpan={shown.hours ? 4 : 2}>{phase || "Other tasks"}</th>
                    {shown.hours && <td className="number">{number.format(sum(lines, (line) => line.hours))}</td>}
                    {shown.rates && <td />}
                    <td className="number">{money(sum(lines, (line) => line.cost))}</td>
                  </tr>
                )}
                {lines.map((line) => (
                  <tr key={line.id}>
                    <td className="task">
                      {line.task}
                      {shown.basis && line.basis && <div className="muted">{line.basis}</div>}
                    </td>
                    {shown.hours && <td>{line.skill_name}</td>}
                    <td className="number">{number.format(line.quantity)}</td>
                    {shown.hours && (
                      <td className="number">
                        {number.format(line.hours_each)}
                        {shown.range && rangeOf(line) && <div className="muted">{rangeOf(line)}</div>}
                      </td>
                    )}
                    {shown.hours && <td className="number">{number.format(line.hours)}</td>}
                    {shown.rates && <td className="number">{line.rate !== null && `${money(line.rate)} ${line.rate_type === "day" ? "a day" : "an hour"}`}</td>}
                    {(shown.costs || hasPhases) && <td className="number">{line.cost === null ? "Not priced" : shown.costs && money(line.cost)}</td>}
                  </tr>
                ))}
              </tbody>
            ))}
            <tbody>
              <tr className="total">
                <th colSpan={shown.hours ? 4 : 2}>{hasBreakdown ? "Total for these tasks" : "Total"}</th>
                {shown.hours && <td className="number">{number.format(estimate.hours)}</td>}
                {shown.rates && <td />}
                {(shown.costs || hasPhases) && <td className="number">{money(estimate.labour_cost)}</td>}
              </tr>
            </tbody>
          </table>
        )}
        {estimate.costs.length > 0 && (
          <section>
            <h2>Other costs</h2>
            <table className="lines">
              <thead>
                <tr>
                  <th>Cost</th>
                  <th>Kind</th>
                  <th className="number">Quantity</th>
                  {shown.rates && <th className="number">Each</th>}
                  {shown.costs && <th className="number">Cost</th>}
                </tr>
              </thead>
              <tbody>
                {estimate.costs.map((cost) => (
                  <tr key={cost.id}>
                    <td className="task">
                      {cost.name}
                      {shown.basis && cost.basis && <div className="muted">{cost.basis}</div>}
                    </td>
                    <td>{COST_KINDS[cost.kind]}</td>
                    <td className="number">{quantityOf(cost)}</td>
                    {shown.rates && <td className="number">{money(cost.unit_cost)}</td>}
                    {shown.costs && <td className="number">{money(cost.cost)}</td>}
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        )}
        {hasBreakdown && (
          <section>
            <h2>How it adds up</h2>
            <Breakdown estimate={estimate} money={money} />
          </section>
        )}

        {shown.skills && estimate.by_skill.length > 0 && (
          <section>
            <h2>By skill</h2>
            <table>
              <tbody>
                {estimate.by_skill.map((total) => (
                  <tr key={total.name}>
                    <td>{total.name}</td>
                    {shown.hours && <td className="number">{number.format(total.hours)} hours</td>}
                    <td className="number">{money(total.cost)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        )}
        {estimate.assumptions && (
          <section>
            <h2>Assumptions</h2>
            <p className="plain-text">{estimate.assumptions}</p>
          </section>
        )}
        {(shown.hours || (shown.rates && hasDayRates)) && (
          <p className="muted">
            A day is {number.format(estimate.average_day)} hours.{shown.rates && hasDayRates && " Day rates are charged in proportion, not rounded up to whole days."}
          </p>
        )}
      </article>
    </div>
  );
}

function Detail({ name, value }: { name: string; value: string }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>{value}</dd>
    </div>
  );
}
