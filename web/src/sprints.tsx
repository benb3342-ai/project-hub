import { useState } from "react";
import { type Project, type Sprint, api } from "./api";
import { BurndownChart } from "./burndown";
import { CapacityScreen } from "./capacity";
import { ForecastScreen } from "./forecast-screen";
import { PokerScreen } from "./poker";
import { useProject } from "./project";
import { RetrospectiveScreen } from "./retrospective";
import { Link, navigate } from "./router";
import { SprintReport } from "./sprint-report";
import { AutomaticSprints } from "./sprint-routines";
import { ConfirmButton, Dialog, Field, Form, formatDate, formatShortDate, textFrom } from "./ui";
import { PlanningHint, VelocityScreen } from "./velocity";

export function sprintDates(sprint: Sprint): string {
  if (!sprint.start_date || !sprint.end_date) return "No dates yet";
  return `${formatShortDate(sprint.start_date)} to ${formatDate(sprint.end_date)}`;
}

/** A sprint's name, with its team's when there are several. */
export function sprintName(sprint: Sprint, project: Project): string {
  const team = project.teams.length > 1 && project.teams.find((other) => other.id === sprint.team_id);
  return team ? `${sprint.name} (${team.name})` : sprint.name;
}

export const STATUS_NAMES = { active: "Running", planned: "Planned", completed: "Completed" };

/** The screens about sprints, by what the address calls them. */
const SCREENS = [
  { name: "", title: "Each sprint" },
  { name: "capacity", title: "Capacity" },
  { name: "retrospective", title: "Retrospective" },
  { name: "poker", title: "Planning poker" },
  { name: "velocity", title: "Velocity" },
  { name: "forecast", title: "Forecast" },
];
/** Viewers may be from outside the team, so they don't see who is away, or what was said or guessed. */
const TEAM_ONLY = ["capacity", "retrospective", "poker"];

/** `sprintId` is the sprint that the address names, if any. */
export function Sprints({ screen, sprintId }: { screen: string; sprintId: number | null }) {
  const { project, canEdit } = useProject();
  const screens = SCREENS.filter(({ name }) => canEdit || !TEAM_ONLY.includes(name));
  const shown = screens.find(({ name }) => name === screen)?.name ?? "";
  return (
    <div className="page">
      <nav className="tabs sprint-screens" aria-label="Sprints">
        {screens.map(({ name, title }) => (
          <Link key={name} href={`/p/${project.key}/sprints${name && `/${name}`}`} aria-current={name === shown ? "page" : undefined}>
            {title}
          </Link>
        ))}
      </nav>
      {shown === "" && <EachSprint />}
      {shown === "capacity" && <CapacityScreen sprintId={sprintId} />}
      {shown === "retrospective" && <RetrospectiveScreen sprintId={sprintId} />}
      {shown === "poker" && <PokerScreen />}
      {shown === "velocity" && <VelocityScreen />}
      {shown === "forecast" && <ForecastScreen />}
    </div>
  );
}

/** Chooses which sprint a screen is about, and puts it in the address so that it can be shared. */
export function SprintChoice({ sprints, chosen, screen }: { sprints: Sprint[]; chosen: Sprint; screen: string }) {
  const { project } = useProject();
  return (
    <label>
      Sprint{" "}
      <select value={chosen.id} onChange={(event) => navigate(`/p/${project.key}/sprints/${screen}/${event.target.value}`)}>
        {sprints.map((option) => (
          <option key={option.id} value={option.id}>
            {sprintName(option, project)}, {STATUS_NAMES[option.status].toLowerCase()}
          </option>
        ))}
      </select>
    </label>
  );
}

function EachSprint() {
  const { project, canEdit, attempt } = useProject();
  const [dialog, setDialog] = useState<"new" | "edit" | "complete" | null>(null);
  const order = { active: 0, planned: 1, completed: 2 };
  const sprints = project.sprints.toSorted((a, b) => order[a.status] - order[b.status] || b.id - a.id);
  const [chosenId, setChosenId] = useState<number | null>(null);
  const sprint = sprints.find((option) => option.id === chosenId) ?? sprints[0];

  return (
    <>
      <div className="toolbar">
        {sprint && (
          <label>
            Sprint{" "}
            <select value={sprint.id} onChange={(event) => setChosenId(Number(event.target.value))}>
              {sprints.map((option) => (
                <option key={option.id} value={option.id}>
                  {sprintName(option, project)}, {STATUS_NAMES[option.status].toLowerCase()}
                </option>
              ))}
            </select>
          </label>
        )}
        <span className="space" />
        <AutomaticSprints />
        {canEdit && <button onClick={() => setDialog("new")}>New sprint</button>}
      </div>
      {!sprint && <p className="muted">There are no sprints yet. Create one, then drag work into it from the backlog.</p>}
      {sprint && (
        <section>
          <h2>{sprint.name}</h2>
          <p className="muted">
            {STATUS_NAMES[sprint.status]} · {sprintDates(sprint)}
            {project.teams.length > 1 && ` · ${project.teams.find((team) => team.id === sprint.team_id)?.name}`}
          </p>
          {sprint.goal && <p>{sprint.goal}</p>}
          {canEdit && sprint.status !== "completed" && (
            <div className="buttons">
              {sprint.status === "planned" ? (
                <button className="primary" onClick={() => attempt(() => api("POST", `/sprints/${sprint.id}/start`))}>
                  Start sprint
                </button>
              ) : (
                <button className="primary" onClick={() => setDialog("complete")}>
                  Complete sprint
                </button>
              )}
              <button onClick={() => setDialog("edit")}>Edit</button>
              <Link className="button" href={`/p/${project.key}/sprints/capacity/${sprint.id}`}>
                Capacity
              </Link>
              {sprint.status === "planned" && (
                <ConfirmButton
                  label="Delete sprint"
                  question={`Delete ${sprint.name}? Its work items will go back to the backlog.`}
                  onConfirm={() => attempt(() => api("DELETE", `/sprints/${sprint.id}`))}
                />
              )}
            </div>
          )}
          {canEdit && sprint.status === "completed" && (
            <Link className="button" href={`/p/${project.key}/sprints/retrospective/${sprint.id}`}>
              Retrospective
            </Link>
          )}
          {sprint.status === "planned" ? (
            <>
              <PlanningHint sprintId={sprint.id} teamId={sprint.team_id} />
              <p className="muted">The burndown chart and report appear once the sprint starts.</p>
            </>
          ) : (
            <>
              <BurndownChart sprintId={sprint.id} />
              <SprintReport key={sprint.id} sprint={sprint} />
            </>
          )}
        </section>
      )}
      {dialog === "new" && <SprintForm onClose={() => setDialog(null)} />}
      {dialog === "edit" && sprint && <SprintForm sprint={sprint} onClose={() => setDialog(null)} />}
      {dialog === "complete" && sprint && <CompleteSprint sprint={sprint} onClose={() => setDialog(null)} />}
    </>
  );
}

/** Creates a sprint, or edits the one given. */
export function SprintForm({ sprint, onClose }: { sprint?: Sprint; onClose: () => void }) {
  const { project, refresh } = useProject();
  async function save(data: FormData) {
    const fields = {
      name: textFrom(data, "name"),
      goal: textFrom(data, "goal"),
      start_date: textFrom(data, "start_date"),
      end_date: textFrom(data, "end_date"),
      ...(data.has("capacity") && { capacity: data.get("capacity") ? Number(data.get("capacity")) : null }),
    };
    if (sprint) await api("PATCH", `/sprints/${sprint.id}`, fields);
    else await api("POST", `/projects/${project.id}/sprints`, { ...fields, team_id: Number(data.get("team_id") ?? project.teams[0]?.id) });
    await refresh();
    onClose();
  }
  return (
    <Dialog title={sprint ? "Edit sprint" : "New sprint"} onClose={onClose}>
      <Form submit={sprint ? "Save" : "Create sprint"} onSubmit={save} onCancel={onClose}>
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus defaultValue={sprint?.name ?? `Sprint ${project.sprints.length + 1}`} />
        </Field>
        <Field label="Goal (optional)">
          <textarea name="goal" rows={2} defaultValue={sprint?.goal} />
        </Field>
        <div className="pair">
          <Field label="Starts">
            <input name="start_date" type="date" defaultValue={sprint?.start_date ?? ""} />
          </Field>
          <Field label="Ends">
            <input name="end_date" type="date" defaultValue={sprint?.end_date ?? ""} />
          </Field>
        </div>
        {sprint && project.is_safe_on && (
          <Field label="Capacity in points (optional)" hint="How much this team expects to manage in the sprint.">
            <input name="capacity" type="number" min="0" step="any" defaultValue={sprint.capacity ?? ""} />
          </Field>
        )}
        {!sprint && project.teams.length > 1 && (
          <Field label="Team">
            <select name="team_id">
              {project.teams.map((team) => (
                <option key={team.id} value={team.id}>
                  {team.name}
                </option>
              ))}
            </select>
          </Field>
        )}
      </Form>
    </Dialog>
  );
}

export function CompleteSprint({ sprint, onClose }: { sprint: Sprint; onClose: () => void }) {
  const { project, items, stateOf, refresh } = useProject();
  const unfinished = items.filter(
    (item) => item.sprint_id === sprint.id && !["done", "cancelled"].includes(stateOf(item)?.category ?? ""),
  ).length;
  const next = project.sprints.filter((other) => other.status === "planned" && other.team_id === sprint.team_id);
  async function complete(data: FormData) {
    await api("POST", `/sprints/${sprint.id}/complete`, { move_to: Number(data.get("move_to")) || null });
    await refresh();
    onClose();
  }
  return (
    <Dialog title={`Complete ${sprint.name}`} onClose={onClose}>
      <Form submit="Complete sprint" onSubmit={complete} onCancel={onClose}>
        {unfinished === 0 ? (
          <p>All the work in this sprint is finished.</p>
        ) : (
          <Field label={`Move ${unfinished} unfinished ${unfinished === 1 ? "item" : "items"} to`}>
            <select name="move_to">
              {next.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.name}
                </option>
              ))}
              <option value="">The backlog</option>
            </select>
          </Field>
        )}
      </Form>
    </Dialog>
  );
}
