// SAFe planning across teams: choose a Planning Interval, then plan its board, objectives and features.

import { useCallback, useEffect, useState } from "react";
import { type Dependency, type Interval, type Milestone, api, messageOf } from "./api";
import { FeatureRanking } from "./features";
import { Objectives } from "./objectives";
import { PlanningBoard } from "./planning-board";
import { useProject } from "./project";
import { RoamBoard } from "./roam-board";
import { Link } from "./router";
import { ConfirmButton, Dialog, Field, Form, Problem, formatDate, formatShortDate, textFrom, today } from "./ui";

export interface FeatureScores {
  business_value: number | null;
  time_criticality: number | null;
  risk_reduction: number | null;
  job_size: number | null;
}

export interface FeaturePlan extends FeatureScores {
  id: number;
  interval_id: number | null;
  /** Null until all four scores are in. */
  wsjf: number | null;
}

export interface Objective {
  id: number;
  interval_id: number;
  team_id: number;
  description: string;
  is_committed: boolean;
  planned_value: number | null;
  actual_value: number | null;
}

export interface PlanningData {
  /** Highest ranked first. */
  features: FeaturePlan[];
  objectives: Objective[];
  dependencies: Dependency[];
  milestones: Milestone[];
}

const SCREENS = [
  ["board", "Board"],
  ["objectives", "Objectives"],
  ["features", "Features"],
  ["risks", "Risks"],
] as const;

export function Planning({ screen }: { screen: string }) {
  const { project, items, canEdit } = useProject();
  const [data, setData] = useState<PlanningData | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [chosenId, setChosenId] = useState<number | null>(null);
  const [dialog, setDialog] = useState<"new" | "edit" | null>(null);

  // `items` changes whenever the project reloads, which keeps this up to date too.
  const reload = useCallback(async () => setData(await api("GET", `/projects/${project.id}/planning`)), [project.id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, items]);
  if (!data) return <Problem message={problem} />;

  const { intervals } = project;
  // Start on the interval under way, or the next one to come.
  const interval =
    intervals.find((option) => option.id === chosenId) ?? intervals.find((option) => option.end_date >= today()) ?? intervals.at(-1);
  const current = SCREENS.some(([name]) => name === screen) ? screen : "board";

  return (
    <div className="planning-page">
      <div className="toolbar">
        <nav className="tabs" aria-label="Planning">
          {SCREENS.map(([name, title]) => (
            <Link key={name} href={`/p/${project.key}/planning/${name}`} aria-current={current === name ? "page" : undefined}>
              {title}
            </Link>
          ))}
        </nav>
        {interval && current !== "features" && (
          <>
            <label>
              Planning Interval{" "}
              <select value={interval.id} onChange={(event) => setChosenId(Number(event.target.value))}>
                {intervals.map((option) => (
                  <option key={option.id} value={option.id}>
                    {option.name}
                  </option>
                ))}
              </select>
            </label>
            <span className="muted">
              {formatShortDate(interval.start_date)} to {formatDate(interval.end_date)}
            </span>
            {canEdit && (
              <button className="quiet" onClick={() => setDialog("edit")}>
                Edit
              </button>
            )}
          </>
        )}
        <span className="space" />
        {canEdit && <button onClick={() => setDialog("new")}>New Planning Interval</button>}
      </div>
      {current === "features" && <FeatureRanking features={data.features} />}
      {current !== "features" && !interval && (
        <p className="muted">
          There are no Planning Intervals yet. Create one to give every team a matching set of sprints, usually covering 8 to 12 weeks.
        </p>
      )}
      {current === "board" && interval && <PlanningBoard interval={interval} data={data} />}
      {current === "objectives" && interval && <Objectives interval={interval} objectives={data.objectives} />}
      {current === "risks" && interval && <RoamBoard interval={interval} />}
      {dialog === "new" && <NewInterval onClose={() => setDialog(null)} onCreated={setChosenId} />}
      {dialog === "edit" && interval && <EditInterval interval={interval} onClose={() => setDialog(null)} />}
    </div>
  );
}

function NewInterval({ onClose, onCreated }: { onClose: () => void; onCreated: (id: number) => void }) {
  const { project, refresh } = useProject();
  async function create(data: FormData) {
    const { id } = await api<{ id: number }>("POST", `/projects/${project.id}/intervals`, {
      name: textFrom(data, "name"),
      start_date: textFrom(data, "start_date"),
      sprint_count: Number(data.get("sprint_count")),
      sprint_weeks: Number(data.get("sprint_weeks")),
      is_innovation_last: data.has("is_innovation_last"),
    });
    await refresh();
    onCreated(id);
    onClose();
  }
  return (
    <Dialog title="New Planning Interval" onClose={onClose}>
      <Form submit="Create Planning Interval" onSubmit={create} onCancel={onClose}>
        <Field label="Name">
          <input name="name" required maxLength={50} autoFocus defaultValue={`PI ${project.intervals.length + 1}`} />
        </Field>
        <Field label="Starts" hint="Usually a Monday.">
          <input name="start_date" type="date" required />
        </Field>
        <div className="pair">
          <Field label="Sprints">
            <input name="sprint_count" type="number" min="1" max="12" required defaultValue={5} />
          </Field>
          <Field label="Weeks in each">
            <input name="sprint_weeks" type="number" min="1" max="6" required defaultValue={2} />
          </Field>
        </div>
        <label className="check">
          <input name="is_innovation_last" type="checkbox" defaultChecked />
          <span>Keep the last sprint for innovation and planning</span>
        </label>
        <p className="muted">
          {project.teams.length === 1 ? "Your team gets" : `Each of the ${project.teams.length} teams gets`} its own set of sprints.
        </p>
      </Form>
    </Dialog>
  );
}

function EditInterval({ interval, onClose }: { interval: Interval; onClose: () => void }) {
  const { refresh } = useProject();
  return (
    <Dialog title="Edit Planning Interval" onClose={onClose}>
      <Form
        submit="Save"
        onCancel={onClose}
        onSubmit={async (data) => {
          await api("PATCH", `/intervals/${interval.id}`, { name: textFrom(data, "name"), start_date: textFrom(data, "start_date") });
          await refresh();
          onClose();
        }}
      >
        <Field label="Name">
          <input name="name" required maxLength={50} autoFocus defaultValue={interval.name} />
        </Field>
        <Field label="Starts" hint="Every team's sprints move with it. This can't change once one of them has started.">
          <input name="start_date" type="date" required defaultValue={interval.start_date} />
        </Field>
      </Form>
      <ConfirmButton
        label="Delete Planning Interval"
        question={`Delete ${interval.name}, with its sprints and objectives? Its work items will go back to the backlog.`}
        onConfirm={async () => {
          await api("DELETE", `/intervals/${interval.id}`);
          await refresh();
          onClose();
        }}
      />
    </Dialog>
  );
}
