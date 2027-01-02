// Goals: what the work is for. Each has numbers to watch, and work from any project that should get it there.

import { useCallback, useEffect, useState } from "react";
import { type Account, type Category, type FullItem, type Goal, type LinkedProgress, type GoalMeasure, type Named, type ProjectSummary, api, messageOf } from "./api";
import { FindWork } from "./find-work";
import { Link, navigate } from "./router";
import { TypeIcon, type TypeLook } from "./type-icons";
import { ConfirmButton, Dialog, Field, Form, Problem, addressOf, count, formatDate, textFrom, today } from "./ui";

interface GoalWork extends TypeLook {
  id: number;
  key: string;
  title: string;
  state_name: string;
  category: Category;
  due_date: string | null;
  project_name: string;
}

interface FullGoal extends Goal {
  items: GoalWork[];
  /** How much more work is linked that the person can't see. */
  hidden: number;
}

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });

/** How far a measure has come from where it started, from 0 to 1. It can go down as well as up. */
export const howFar = ({ start, target, current }: GoalMeasure) => Math.min(1, Math.max(0, (current - start) / (target - start)));

/** A goal is as far along as its measures, or its work if it has none. */
function progressOf({ measures, work }: Goal): number | null {
  if (measures.length > 0) return measures.reduce((sum, measure) => sum + howFar(measure), 0) / measures.length;
  return work.total > 0 ? work.done / work.total : null;
}

const percent = (part: number) => `${Math.round(part * 100)}%`;

/** Says how much linked work is done, such as "3 of 8 done". */
export const workWords = ({ done, total }: LinkedProgress) => (total === 0 ? "No work linked" : `${done} of ${total} done`);

function Standing({ goal }: { goal: Pick<Goal, "status" | "due_date"> }) {
  if (goal.status === "met") return <span className="health on_track">Met</span>;
  if (goal.status === "missed") return <span className="health off_track">Missed</span>;
  if (!goal.due_date) return null;
  return <span className={goal.due_date < today() ? "overdue" : "muted"}>By {formatDate(goal.due_date)}</span>;
}

export function Goals({ selected, projects, account }: { selected: number | null; projects: ProjectSummary[]; account: Account }) {
  if (selected) return <GoalPage key={selected} id={selected} projects={projects} />;
  return <GoalList account={account} />;
}

function GoalList({ account }: { account: Account }) {
  const [found, setFound] = useState<{ goals: Goal[]; can_add: boolean } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isAdding, setAdding] = useState(false);
  useEffect(() => void api<typeof found>("GET", "/goals").then(setFound, (cause) => setProblem(messageOf(cause))), []);
  if (!found) return <Problem message={problem} />;
  const list = (goals: Goal[], label: string) => (
    <ul className="rows" aria-label={label}>
      {goals.map((goal) => {
        const progress = progressOf(goal);
        return (
          <li key={goal.id}>
            <Link className="row progress-row" href={`/goals/${goal.id}`}>
              <strong className="title">{goal.name}</strong>
              <span className="muted">{goal.owner_name}</span>
              <Standing goal={goal} />
              {progress !== null && <progress max={1} value={progress} aria-label={`Progress of ${goal.name}`} />}
              <span className="muted">{progress === null ? "Nothing to measure yet" : percent(progress)}</span>
            </Link>
          </li>
        );
      })}
    </ul>
  );
  const open = found.goals.filter((goal) => goal.status === "open");
  const closed = found.goals.filter((goal) => goal.status !== "open");
  return (
    <div className="page">
      <div className="toolbar">
        <h1>Goals</h1>
        {found.can_add && <button onClick={() => setAdding(true)}>Add goal</button>}
      </div>
      <p className="muted explanation">What you want to achieve, such as fewer support calls or the new office open by June. Everyone with an account can see these.</p>
      {open.length === 0 && <p className="muted">There are no open goals.</p>}
      {list(open, "Open goals")}
      {closed.length > 0 && (
        <section>
          <h2>Finished</h2>
          {list(closed, "Finished goals")}
        </section>
      )}
      {isAdding && <GoalForm goal={null} me={account.id} onClose={() => setAdding(false)} onSaved={async (id) => navigate(`/goals/${id}`)} />}
    </div>
  );
}

function GoalPage({ id, projects }: { id: number; projects: ProjectSummary[] }) {
  const [goal, setGoal] = useState<FullGoal | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isEditing, setEditing] = useState(false);
  const reload = useCallback(async () => setGoal(await api<FullGoal>("GET", `/goals/${id}`)), [id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);
  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
      await reload();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }
  if (!goal) return <Problem message={problem} />;
  const canChange = (key: string) => goal.is_mine || projects.some((project) => key.startsWith(`${project.key}-`) && project.role !== "viewer");
  return (
    <div className="page">
      <p>
        <Link href="/goals">All goals</Link>
      </p>
      <div className="page-header">
        <h1>{goal.name}</h1>
        <span className="muted">{goal.owner_name}</span>
        <Standing goal={goal} />
        {goal.is_mine && <button onClick={() => setEditing(true)}>Edit</button>}
      </div>
      <Problem message={problem} />
      {goal.description && <p className="as-typed">{goal.description}</p>}

      {goal.measures.length > 0 && (
        <section>
          <h2>Measures</h2>
          <ul className="measures">
            {goal.measures.map((measure) => (
              <li key={measure.id}>
                <strong>{measure.name}</strong>
                <progress max={1} value={howFar(measure)} aria-label={`Progress of ${measure.name}`} />
                <span>
                  {number.format(measure.current)} {measure.unit}
                  <span className="muted">
                    {" "}
                    from {number.format(measure.start)}, aiming for {number.format(measure.target)}
                  </span>
                </span>
                {goal.is_mine && goal.status === "open" && (
                  <Form
                    key={measure.current}
                    className="inline-form"
                    submit="Update"
                    onSubmit={async (data) => {
                      await api("PUT", `/goal-measures/${measure.id}`, { current: Number(data.get("current")) });
                      await reload();
                    }}
                  >
                    <input name="current" type="number" step="any" required aria-label={`${measure.name} now`} defaultValue={measure.current} />
                  </Form>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      <section>
        <h2>Work</h2>
        <p>
          {goal.work.total > 0 && <progress max={goal.work.total} value={goal.work.done} aria-label="Progress of the work" />} {workWords(goal.work)}
          {goal.hidden > 0 && <span className="muted">, including {count(goal.hidden, "linked work item")} that you can't open</span>}
        </p>
        <ul className="rows" aria-label="Work for this goal">
          {goal.items.map((item) => (
            <li key={item.id} className="row">
              <TypeIcon {...item} />
              <Link className="key" href={addressOf(item.key)}>
                {item.key}
              </Link>
              <span className="title">{item.title}</span>
              <span className="muted">{item.project_name}</span>
              <span className="tag">{item.state_name}</span>
              {canChange(item.key) && (
                <button className="quiet" aria-label={`Unlink ${item.key}`} onClick={() => attempt(() => api("DELETE", `/goals/${id}/items/${item.id}`))}>
                  ✕
                </button>
              )}
            </li>
          ))}
        </ul>
        {goal.status === "open" && projects.some((project) => project.role !== "viewer") && (
          <FindWork
            label="Link work to this goal"
            placeholder="Link work: type its number or words from its title"
            projects={projects}
            leaveOut={goal.items.map((item) => item.id)}
            onChoose={(item) => void attempt(() => api("PUT", `/goals/${id}/items/${item.id}`))}
          />
        )}
        <p className="muted explanation">Linking an epic or other parent counts everything inside it. Work from several projects can count towards one goal.</p>
      </section>
      {isEditing && (
        <GoalForm
          goal={goal}
          me={goal.owner_id}
          onClose={() => setEditing(false)}
          onSaved={async () => {
            await reload();
            setEditing(false);
          }}
        />
      )}
    </div>
  );
}

const NO_MEASURE = { name: "", start: "", target: "", unit: "" };

function GoalForm({ goal, me, onClose, onSaved }: { goal: Goal | null; me: number; onClose: () => void; onSaved: (id: number) => Promise<void> }) {
  const [people, setPeople] = useState<Named[] | null>(null);
  const [measures, setMeasures] = useState(() => (goal?.measures ?? []).map((measure) => ({ ...measure, start: String(measure.start), target: String(measure.target) })));
  useEffect(() => void api<(Named & { is_active?: boolean })[]>("GET", "/users").then((found) => setPeople(found.filter((person) => person.is_active !== false || person.id === me)), () => setPeople([])), [me]);
  const change = (index: number, field: keyof typeof NO_MEASURE, value: string) => setMeasures(measures.map((measure, place) => (place === index ? { ...measure, [field]: value } : measure)));
  if (!people) return null;
  return (
    <Dialog title={goal ? "Edit goal" : "Add goal"} className="wide-dialog" onClose={onClose}>
      <Form
        submit={goal ? "Save" : "Add goal"}
        onCancel={onClose}
        onSubmit={async (data) => {
          const fields = {
            name: textFrom(data, "name"),
            description: textFrom(data, "description"),
            owner_id: Number(data.get("owner_id")),
            due_date: textFrom(data, "due_date") || null,
            status: goal ? textFrom(data, "status") : "open",
            measures: measures.map((measure) => ({ ...measure, start: Number(measure.start), target: Number(measure.target) })),
          };
          const saved = goal ? await api("PUT", `/goals/${goal.id}`, fields).then(() => goal) : await api<{ id: number }>("POST", "/goals", fields);
          await onSaved(saved.id);
        }}
      >
        <Field label="What you want to achieve">
          <input name="name" required maxLength={200} autoFocus defaultValue={goal?.name} placeholder="Halve the number of support calls" />
        </Field>
        <Field label="More about it">
          <textarea name="description" rows={3} maxLength={5000} defaultValue={goal?.description} />
        </Field>
        <div className="properties">
          <Field label="Owner">
            <select name="owner_id" defaultValue={me}>
              {people.map((person) => (
                <option key={person.id} value={person.id}>
                  {person.name}
                </option>
              ))}
            </select>
          </Field>
          <Field label="By">
            <input name="due_date" type="date" defaultValue={goal?.due_date ?? ""} />
          </Field>
          {goal && (
            <Field label="Standing">
              <select name="status" defaultValue={goal.status}>
                <option value="open">Open</option>
                <option value="met">Met</option>
                <option value="missed">Missed</option>
              </select>
            </Field>
          )}
        </div>
        <fieldset className="measure-choices">
          <legend>Measures</legend>
          <p className="muted">Numbers that show whether you are getting there. They can go up or down.</p>
          {measures.map((measure, index) => (
            <div key={measure.id ?? `new ${index}`} className="measure-choice">
              <input aria-label={`Measure ${index + 1}`} required maxLength={100} placeholder="Calls a week" value={measure.name} onChange={(event) => change(index, "name", event.target.value)} />
              <input aria-label="Starts at" type="number" step="any" required placeholder="From" value={measure.start} onChange={(event) => change(index, "start", event.target.value)} />
              <input aria-label="Aiming for" type="number" step="any" required placeholder="To" value={measure.target} onChange={(event) => change(index, "target", event.target.value)} />
              <input aria-label="Unit" maxLength={20} placeholder="Unit" value={measure.unit} onChange={(event) => change(index, "unit", event.target.value)} />
              <button type="button" className="quiet" aria-label={`Remove measure ${index + 1}`} onClick={() => setMeasures(measures.toSpliced(index, 1))}>
                ✕
              </button>
            </div>
          ))}
          {measures.length < 10 && (
            <button type="button" onClick={() => setMeasures([...measures, { ...NO_MEASURE } as (typeof measures)[number]])}>
              Add a measure
            </button>
          )}
        </fieldset>
      </Form>
      {goal && (
        <ConfirmButton
          label="Delete goal"
          question={`Delete “${goal.name}” and its measures? The work linked to it stays. This can't be undone.`}
          onConfirm={async () => {
            await api("DELETE", `/goals/${goal.id}`);
            navigate("/goals");
          }}
        />
      )}
    </Dialog>
  );
}

/** What a work item is for, in its panel. */
export function ItemGoals({ item, canEdit, attempt }: { item: FullItem; canEdit: boolean; attempt: (action: () => Promise<unknown>) => Promise<void> }) {
  const [goals, setGoals] = useState<Goal[]>([]);
  useEffect(() => {
    if (canEdit) void api<{ goals: Goal[] }>("GET", "/goals").then((found) => setGoals(found.goals), () => {});
  }, [canEdit]);
  const others = goals.filter((goal) => goal.status === "open" && !item.goals.some((linked) => linked.id === goal.id));
  if (item.goals.length === 0 && others.length === 0) return null;
  return (
    <>
      <h3>Goals</h3>
      <ul className="files">
        {item.goals.map((goal) => (
          <li key={goal.id}>
            <Link href={`/goals/${goal.id}`}>{goal.name}</Link>
            {canEdit && (
              <button className="quiet" aria-label={`Unlink from ${goal.name}`} onClick={() => attempt(() => api("DELETE", `/goals/${goal.id}/items/${item.id}`))}>
                ✕
              </button>
            )}
          </li>
        ))}
      </ul>
      {canEdit && others.length > 0 && (
        <select aria-label="Link to a goal" value="" onChange={(event) => attempt(() => api("PUT", `/goals/${event.target.value}/items/${item.id}`))}>
          <option value="">Choose a goal this is for</option>
          {others.map((goal) => (
            <option key={goal.id} value={goal.id}>
              {goal.name}
            </option>
          ))}
        </select>
      )}
    </>
  );
}
