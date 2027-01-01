// An estimate laid out as a document, to print or save as a PDF for a customer or approver.

import { useEffect, useState } from "react";
import { api, messageOf } from "./api";
import type { Estimate, Line } from "./estimates";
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
};

type Shown = Record<keyof typeof PARTS, boolean>;
const EVERYTHING: Shown = { basis: true, hours: true, costs: true, rates: true, skills: true };
const STORAGE_NAME = "estimate document";

/** Starts with what the person chose last time on this browser. */
function useShown() {
  const [shown, setShown] = useState<Shown>(() => ({ ...EVERYTHING, ...JSON.parse(localStorage.getItem(STORAGE_NAME) ?? "{}") }));
  useEffect(() => localStorage.setItem(STORAGE_NAME, JSON.stringify(shown)), [shown]);
  return [shown, setShown] as const;
}

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });
const sum = (lines: Line[], amount: (line: Line) => number | null) => lines.reduce((total, line) => total + (amount(line) ?? 0), 0);

export function EstimateDocument({ id }: { id: number }) {
  const { project, account } = useProject();
  const money = useMoney();
  const [estimate, setEstimate] = useState<Estimate | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [shown, setShown] = useShown();
  const [preparedFor, setPreparedFor] = useState("");
  const [preparedBy, setPreparedBy] = useState(account.name);

  useEffect(() => void api<Estimate>("GET", `/estimates/${id}`).then(setEstimate, (cause) => setProblem(messageOf(cause))), [id]);

  // Browsers suggest the page's title as the name of the PDF.
  const name = estimate?.name;
  useEffect(() => {
    if (!name) return;
    const before = document.title;
    document.title = `${name} estimate`;
    return () => void (document.title = before);
  }, [name]);

  if (!estimate) return <Problem message={problem} />;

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
            {(Object.keys(PARTS) as (keyof Shown)[]).map((part) => (
              <label key={part}>
                <input type="checkbox" checked={shown[part]} onChange={(event) => setShown({ ...shown, [part]: event.target.checked })} /> {PARTS[part]}
              </label>
            ))}
          </div>
        </fieldset>
        {revealsRates && <p className="muted">With both hours and costs showing, a reader can still work out your rates.</p>}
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
        </dl>
        {estimate.lines_without_rate > 0 && (
          <p>
            <strong>
              The total leaves out {estimate.lines_without_rate} {estimate.lines_without_rate === 1 ? "task that hasn't" : "tasks that haven't"} been priced.
            </strong>
          </p>
        )}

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
                  {shown.hours && <td className="number">{number.format(line.hours_each)}</td>}
                  {shown.hours && <td className="number">{number.format(line.hours)}</td>}
                  {shown.rates && <td className="number">{line.rate !== null && `${money(line.rate)} ${line.rate_type === "day" ? "a day" : "an hour"}`}</td>}
                  {(shown.costs || hasPhases) && <td className="number">{line.cost === null ? "Not priced" : shown.costs && money(line.cost)}</td>}
                </tr>
              ))}
            </tbody>
          ))}
          <tbody>
            <tr className="total">
              <th colSpan={shown.hours ? 4 : 2}>Total</th>
              {shown.hours && <td className="number">{number.format(estimate.hours)}</td>}
              {shown.rates && <td />}
              {(shown.costs || hasPhases) && <td className="number">{money(estimate.cost)}</td>}
            </tr>
          </tbody>
        </table>

        {shown.skills && (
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
