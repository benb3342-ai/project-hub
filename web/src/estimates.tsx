// Basis of estimate: what a piece of work takes, who is needed, and what it costs.

import { type ReactNode, useCallback, useEffect, useState } from "react";
import { type Named, api, messageOf } from "./api";
import { BudgetView } from "./budget";
import { EstimateChanges } from "./estimate-changes";
import { AddingUp, type Cost, OtherCosts } from "./estimate-costs";
import { EarnedValueView } from "./earned-value";
import { EstimateDocument } from "./estimate-document";
import { useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { ConfirmButton, Dialog, Field, Form, Problem, formatDate, textFrom, useMoney } from "./ui";

interface Summary extends Named {
  approved_at: string | null;
  hours: number;
}

export type RateKind = "hour" | "day" | "overtime";

/** What a rate is for, to follow the amount. */
export const perUnit = (kind: RateKind) => ({ hour: "an hour", day: "a day", overtime: "an hour of overtime" })[kind];

export interface Line {
  id: number;
  phase: string;
  task: string;
  basis: string;
  quantity: number;
  /** The likely hours, which the cost is based on. */
  hours_each: number;
  best_hours: number | null;
  worst_hours: number | null;
  hours: number;
  skill_id: number | null;
  skill_name: string | null;
  rate_type: RateKind;
  rate: number | null;
  cost: number | null;
  item_id: number | null;
  item_key: string | null;
  hours_spent: number | null;
}

interface Total {
  name: string;
  hours: number;
  cost: number;
}

export interface Estimate extends Named {
  assumptions: string;
  approved_at: string | null;
  approved_by_name: string | null;
  /** The day whose rates it uses. Empty for the day each task was added. */
  rates_on: string | null;
  lines: Line[];
  costs: Cost[];
  /** Percentages, and what they come to. Margin is added after contingency. */
  contingency: number;
  margin: number;
  contingency_cost: number;
  margin_cost: number;
  labour_cost: number;
  other_cost: number;
  /** What the whole estimate comes to if everything goes well, or badly. Left out if no task says. */
  range?: { best_hours: number; worst_hours: number; best_cost: number; worst_cost: number };
  by_skill: Total[];
  by_phase: Total[];
  hours: number;
  days: number;
  /** The total, with everything added. */
  cost: number;
  average_day: number;
  lines_without_rate: number;
  hours_spent: number;
}

interface LibraryTask {
  id: number;
  task: string;
  basis: string;
  hours_each: number;
  best_hours: number | null;
  worst_hours: number | null;
  skill_id: number | null;
  skill_name: string | null;
  created_by: number;
}

/** Best and worst hours, such as "1.5 to 4". A missing one is the same as the likely hours. */
export const rangeOf = ({ best_hours, hours_each, worst_hours }: Line) =>
  best_hours === null && worst_hours === null ? null : `${number.format(best_hours ?? hours_each)} to ${number.format(worst_hours ?? hours_each)}`;

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });

/** `screen` is one of an estimate's other screens, or empty for the estimate itself. */
export function Estimates({ selected, screen }: { selected: string; screen: string }) {
  const { project } = useProject();
  const [estimates, setEstimates] = useState<Summary[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const address = (id: number) => `/p/${project.key}/estimates/${id}`;

  const reload = useCallback(async () => setEstimates(await api("GET", `/projects/${project.id}/estimates`)), [project.id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, selected]);

  if (selected && screen === "versions") return <EstimateChanges key={selected} id={Number(selected)} />;
  if (selected && screen === "budget") return <BudgetView key={selected} id={Number(selected)} />;
  if (selected && screen === "earned-value") return <EarnedValueView key={selected} id={Number(selected)} />;
  if (selected && screen === "print") return <EstimateDocument key={selected} id={Number(selected)} />;
  if (selected) return <EstimateView key={selected} id={Number(selected)} />;
  if (!estimates) return <Problem message={problem} />;
  return (
    <div className="page">
      <div className="toolbar">
        <span className="muted">Work out the hours, skills and cost before you commit to a piece of work.</span>
        <span className="space" />
        {estimates.length > 0 && (
          <a className="button" href={`/api/projects/${project.id}/estimates/export`} download>
            Export all
          </a>
        )}
        <button onClick={() => setCreating(true)}>New estimate</button>
      </div>
      {estimates.length === 0 && <p className="muted">There are no estimates yet.</p>}
      <ul className="rows">
        {estimates.map((estimate) => (
          <li key={estimate.id}>
            <Link className="row" href={address(estimate.id)}>
              <span className="title">{estimate.name}</span>
              <span className="muted">{number.format(estimate.hours)} hours</span>
              <span className="tag">{estimate.approved_at ? "Approved" : "Draft"}</span>
            </Link>
          </li>
        ))}
      </ul>
      {creating && (
        <Dialog title="New estimate" onClose={() => setCreating(false)}>
          <Form
            submit="Create estimate"
            onCancel={() => setCreating(false)}
            onSubmit={async (data) => {
              const estimate = await api<{ id: number }>("POST", `/projects/${project.id}/estimates`, { name: textFrom(data, "name") });
              navigate(address(estimate.id));
            }}
          >
            <Field label="Name">
              <input name="name" required maxLength={200} autoFocus />
            </Field>
          </Form>
        </Dialog>
      )}
    </div>
  );
}

function EstimateView({ id }: { id: number }) {
  const { project, isAdmin, refresh } = useProject();
  const money = useMoney();
  const [estimate, setEstimate] = useState<Estimate | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [dialog, setDialog] = useState<Line | "new line" | "details" | null>(null);

  const reload = useCallback(async () => setEstimate(await api("GET", `/estimates/${id}`)), [id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);
  if (!estimate) return <Problem message={problem} />;

  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    setNotice(null);
    try {
      await action();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await reload().catch(() => {});
  }

  const isDraft = estimate.approved_at === null;
  const { range } = estimate;
  const hasContent = estimate.lines.length > 0 || estimate.costs.length > 0;
  const phases = [...Map.groupBy(estimate.lines, (line) => line.phase)];
  const showSpent = estimate.lines.some((line) => line.item_id !== null);
  const columns = 7 + Number(showSpent);
  const done = async () => {
    await reload();
    setDialog(null);
  };

  return (
    <div className="page estimate">
      <p>
        <Link href={`/p/${project.key}/estimates`}>All estimates</Link>
      </p>
      <header className="page-header">
        <h2>{estimate.name}</h2>
        <span className="tag">{isDraft ? "Draft" : "Approved"}</span>
        <span className="space" />
        {hasContent && (
          <>
            {(!isDraft || showSpent) && (
              <Link className="button" href={`/p/${project.key}/estimates/${id}/budget`}>
                Budget
              </Link>
            )}
            <Link className="button" href={`/p/${project.key}/estimates/${id}/versions`}>
              Versions
            </Link>
            <Link className="button" href={`/p/${project.key}/estimates/${id}/print`}>
              Print or PDF
            </Link>
            <a className="button" href={`/api/estimates/${id}/export`} download>
              Export
            </a>
          </>
        )}
        {isDraft && <button onClick={() => setDialog("details")}>Edit details</button>}
        {isDraft && estimate.lines.length > 0 && (
          <button onClick={() => attempt(() => api("POST", `/estimates/${id}/refresh-rates`))}>{estimate.rates_on ? `Use rates from ${formatDate(estimate.rates_on)}` : "Use current rates"}</button>
        )}
        {isDraft && isAdmin && hasContent && (
          <button className="primary" onClick={() => attempt(() => api("POST", `/estimates/${id}/approve`))}>
            Approve
          </button>
        )}
        {!isDraft && estimate.lines.some((line) => line.item_id === null) && (
          <button
            className="primary"
            onClick={() =>
              attempt(async () => {
                const { created } = await api<{ created: number }>("POST", `/estimates/${id}/create-items`);
                await refresh();
                setNotice(`Created ${created} ${created === 1 ? "task" : "tasks"}. Give them dates on the timeline.`);
              })
            }
          >
            Create work items
          </button>
        )}
        {!isDraft && isAdmin && <button onClick={() => attempt(() => api("POST", `/estimates/${id}/reopen`))}>Reopen</button>}
        {isAdmin && (
          <ConfirmButton
            label="Delete"
            question={`Delete the estimate ${estimate.name}? Work items made from it stay. It goes to the bin for 30 days.`}
            onConfirm={async () => {
              await api("DELETE", `/estimates/${id}`);
              navigate(`/p/${project.key}/estimates`);
            }}
          />
        )}
      </header>
      {!isDraft && (
        <p className="muted">
          Approved by {estimate.approved_by_name} on {formatDate(estimate.approved_at!)}
        </p>
      )}
      <Problem message={problem} />
      {notice && (
        <p className="notice" role="status">
          {notice}
        </p>
      )}

      <dl className="figures">
        <Figure name="Cost">{money(estimate.cost)}</Figure>
        <Figure name="Hours">{number.format(estimate.hours)}</Figure>
        <Figure name="Days">{number.format(estimate.days)}</Figure>
        {range && (
          <Figure name="Best to worst case">
            {money(range.best_cost)} to {money(range.worst_cost)}
            <div className="muted">
              {number.format(range.best_hours)} to {number.format(range.worst_hours)} hours
            </div>
          </Figure>
        )}
        {showSpent && <Figure name="Hours recorded so far">{number.format(estimate.hours_spent)}</Figure>}
      </dl>
      {estimate.lines_without_rate > 0 && (
        <p className="notice">
          The cost leaves out {estimate.lines_without_rate} {estimate.lines_without_rate === 1 ? "task that has" : "tasks that have"} no rate.
        </p>
      )}
      {estimate.assumptions && (
        <>
          <h3>Assumptions</h3>
          <p className="plain-text">{estimate.assumptions}</p>
        </>
      )}

      <div className="table-scroll">
        <table className="lines">
          <thead>
            <tr>
              <th>Task</th>
              <th>Skill</th>
              <th className="number">Quantity</th>
              <th className="number">Hours each</th>
              <th className="number">Hours</th>
              <th className="number">Rate</th>
              <th className="number">Cost</th>
              {showSpent && <th className="number">Recorded</th>}
              <th aria-label="Actions" />
            </tr>
          </thead>
          {phases.map(([phase, lines]) => (
            <tbody key={phase}>
              {(phase || phases.length > 1) && (
                <tr className="phase">
                  <th colSpan={columns + 1}>{phase || "No phase"}</th>
                </tr>
              )}
              {lines.map((line) => (
                <tr key={line.id}>
                  <td className="task">
                    {line.task} {line.item_key && <Link href={withItem(line.item_key)}>{line.item_key}</Link>}
                    {line.basis && <div className="muted">{line.basis}</div>}
                  </td>
                  <td>{line.skill_name ?? <span className="muted">Not chosen</span>}</td>
                  <td className="number">{number.format(line.quantity)}</td>
                  <td className="number">
                    {number.format(line.hours_each)}
                    {rangeOf(line) && <div className="muted">{rangeOf(line)}</div>}
                  </td>
                  <td className="number">{number.format(line.hours)}</td>
                  <td className="number">{line.rate === null ? "None" : `${money(line.rate)} ${perUnit(line.rate_type)}`}</td>
                  <td className="number">{line.cost === null ? "" : money(line.cost)}</td>
                  {showSpent && (
                    <td className={`number ${(line.hours_spent ?? 0) > line.hours ? "overdue" : ""}`}>{number.format(line.hours_spent ?? 0)}</td>
                  )}
                  <td>
                    {isDraft && (
                      <button className="quiet" aria-label={`Edit ${line.task}`} onClick={() => setDialog(line)}>
                        Edit
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          ))}
        </table>
      </div>
      {estimate.lines.length === 0 && <p className="muted">Add the tasks this work involves, with the hours and skill each one needs.</p>}
      {isDraft && (
        <button className="primary" onClick={() => setDialog("new line")}>
          Add task
        </button>
      )}
      <OtherCosts estimate={estimate} money={money} isDraft={isDraft} onChanged={reload} />
      {hasContent && <AddingUp estimate={estimate} money={money} isDraft={isDraft} onChanged={reload} />}

      {estimate.lines.length > 0 && (
        <div className="home-columns totals">
          <Totals title="By skill" totals={estimate.by_skill} money={money} />
          {estimate.by_phase.length > 1 && <Totals title="By phase" totals={estimate.by_phase} money={money} />}
        </div>
      )}
      <p className="muted">
        A day is {number.format(estimate.average_day)} hours, the average of this project's working days. Day rates are charged in proportion, not
        rounded up to whole days.{" "}
        {range && "The best and worst cases add up every task's own, so the real figure is likely to be nearer the middle."}
      </p>

      {dialog === "details" && (
        <Dialog title="Edit details" onClose={() => setDialog(null)}>
          <Form
            submit="Save"
            onCancel={() => setDialog(null)}
            onSubmit={async (data) => {
              await api("PATCH", `/estimates/${id}`, { name: textFrom(data, "name"), assumptions: textFrom(data, "assumptions"), rates_on: textFrom(data, "rates_on") || null });
              await done();
            }}
          >
            <Field label="Name">
              <input name="name" required maxLength={200} defaultValue={estimate.name} />
            </Field>
            <Field label="Assumptions" hint="What has to be true for this estimate to hold.">
              <textarea name="assumptions" rows={5} defaultValue={estimate.assumptions} />
            </Field>
            <Field
              label="Use the rates from (optional)"
              hint="For work that happens later, after rates change. Tasks already here keep their rate until you choose to use the new ones."
            >
              <input name="rates_on" type="date" defaultValue={estimate.rates_on ?? ""} />
            </Field>
          </Form>
        </Dialog>
      )}
      {dialog && dialog !== "details" && (
        <LineForm
          estimate={estimate}
          line={dialog === "new line" ? null : dialog}
          onClose={() => setDialog(null)}
          onSaved={done}
        />
      )}
    </div>
  );
}

function Figure({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function Totals({ title, totals, money }: { title: string; totals: Total[]; money: (amount: number) => string }) {
  return (
    <section>
      <h3>{title}</h3>
      <table>
        <tbody>
          {totals.map((total) => (
            <tr key={total.name}>
              <td>{total.name}</td>
              <td className="number">{number.format(total.hours)} hours</td>
              <td className="number">{money(total.cost)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

function LineForm(props: { estimate: Estimate; line: Line | null; onClose: () => void; onSaved: () => Promise<void> }) {
  const { estimate, line, onClose, onSaved } = props;
  const { account } = useProject();
  const [skills, setSkills] = useState<Named[] | null>(null);
  const [library, setLibrary] = useState<LibraryTask[]>([]);
  const [chosen, setChosen] = useState<LibraryTask | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    Promise.all([api<Named[]>("GET", "/skills"), api<LibraryTask[]>("GET", "/library")]).then(
      ([latestSkills, latestLibrary]) => {
        setSkills(latestSkills);
        setLibrary(latestLibrary);
      },
      (cause) => setProblem(messageOf(cause)),
    );
  }, []);

  async function save(data: FormData) {
    const fields = {
      phase: textFrom(data, "phase"),
      task: textFrom(data, "task"),
      basis: textFrom(data, "basis"),
      quantity: Number(data.get("quantity")),
      hours_each: Number(data.get("hours_each")),
      best_hours: data.get("best_hours") ? Number(data.get("best_hours")) : null,
      worst_hours: data.get("worst_hours") ? Number(data.get("worst_hours")) : null,
      skill_id: Number(data.get("skill_id")) || null,
      rate_type: textFrom(data, "rate_type") || null,
    };
    if (data.has("to_library")) await api("POST", "/library", fields);
    await (line ? api("PATCH", `/estimate-lines/${line.id}`, fields) : api("POST", `/estimates/${estimate.id}/lines`, fields));
    await onSaved();
  }

  const start = line ?? chosen;
  const phases = [...new Set(estimate.lines.map((other) => other.phase).filter(Boolean))];
  return (
    <Dialog title={line ? "Edit task" : "Add task"} onClose={onClose}>
      <Problem message={problem} />
      {skills && (
        <>
          {!line && library.length > 0 && (
            <div className="settings-line library-choice">
              <Field label="Start from the library">
                <select value={chosen?.id ?? ""} onChange={(event) => setChosen(library.find((task) => task.id === Number(event.target.value)) ?? null)}>
                  <option value="">A new task</option>
                  {library.map((task) => (
                    <option key={task.id} value={task.id}>
                      {task.task} ({number.format(task.hours_each)} h{task.skill_name && `, ${task.skill_name}`})
                    </option>
                  ))}
                </select>
              </Field>
              {chosen && (account.is_admin || chosen.created_by === account.id) && (
                <ConfirmButton
                  label="Remove from library"
                  question={`Remove "${chosen.task}" from the library? Estimates that already use it don't change.`}
                  onConfirm={async () => {
                    await api("DELETE", `/library/${chosen.id}`);
                    setLibrary(library.filter((task) => task.id !== chosen.id));
                    setChosen(null);
                  }}
                />
              )}
            </div>
          )}
          <Form key={chosen?.id} submit={line ? "Save" : "Add task"} onSubmit={save} onCancel={onClose}>
            <Field label="Task">
              <input name="task" required maxLength={250} autoFocus defaultValue={start?.task} placeholder="Install a firewall into a rack" />
            </Field>
            <div className="pair">
              <Field label="Quantity">
                <input name="quantity" type="number" min="0" step="any" required defaultValue={line?.quantity ?? 1} />
              </Field>
              <Field label="Hours each">
                <input name="hours_each" type="number" min="0" step="any" required defaultValue={start?.hours_each} />
              </Field>
            </div>
            <div className="pair">
              <Field label="Best case (optional)">
                <input name="best_hours" type="number" min="0" step="any" defaultValue={start?.best_hours ?? ""} placeholder="If all goes well" />
              </Field>
              <Field label="Worst case (optional)">
                <input name="worst_hours" type="number" min="0" step="any" defaultValue={start?.worst_hours ?? ""} placeholder="If it goes badly" />
              </Field>
            </div>
            <p className="muted hint">Hours each is what you think is likely, and sets the cost. The other two give the estimate a range.</p>
            <div className="pair">
              <Field label="Skill">
                <select name="skill_id" defaultValue={start?.skill_id ?? ""}>
                  <option value="">Not chosen</option>
                  {skills.map((skill) => (
                    <option key={skill.id} value={skill.id}>
                      {skill.name}
                    </option>
                  ))}
                </select>
              </Field>
              <Field label="Charged by">
                <select name="rate_type" defaultValue={line?.rate_type ?? ""}>
                  {!line && <option value="">Whichever rate there is</option>}
                  <option value="hour">The hour</option>
                  <option value="day">The day</option>
                  <option value="overtime">The hour, as overtime</option>
                </select>
              </Field>
            </div>
            <Field label="Phase (optional)">
              <input name="phase" maxLength={100} list="phases" defaultValue={line?.phase} />
              <datalist id="phases">
                {phases.map((phase) => (
                  <option key={phase} value={phase} />
                ))}
              </datalist>
            </Field>
            <Field label="Basis (optional)" hint="Why you believe the hours, such as past jobs or a supplier's guide.">
              <textarea name="basis" rows={2} defaultValue={start?.basis} />
            </Field>
            {!chosen && !line && (
              <label className="check">
                <input name="to_library" type="checkbox" /> Save to the library, to reuse in other estimates
              </label>
            )}
          </Form>
          {line && (
            <ConfirmButton
              label="Delete task"
              question={`Delete "${line.task}" from this estimate?`}
              onConfirm={async () => {
                await api("DELETE", `/estimate-lines/${line.id}`);
                await onSaved();
              }}
            />
          )}
        </>
      )}
    </Dialog>
  );
}
